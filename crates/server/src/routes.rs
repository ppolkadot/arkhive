use std::net::SocketAddr;

use axum::Router;
use axum::extract::{ConnectInfo, DefaultBodyLimit, FromRequest, FromRequestParts, Request, State};
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, extract};
use serde::Deserialize;
use shared::api::{
    DEFAULT_SEARCH_LIMIT, DEPARTMENTS, DOCUMENTS, GUEST, HEALTH, LOGIN,
    MAX_ATTACHMENT_REQUEST_BYTES, MAX_DOCUMENT_REQUEST_BYTES, MAX_QUERY_LEN, MAX_SEARCH_LIMIT, ME,
    RELOAD, SEARCH,
};
use shared::{
    Document, DocumentListItem, HealthResponse, LoginRequest, LoginResponse, Role, SearchResponse,
    SessionInfo,
};
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::timeout::TimeoutLayer;

use crate::AppState;
use crate::auth::AuthUser;
use crate::error::AppError;
use crate::search::search_department;
use crate::users::GUEST_DISPLAY_NAME;
use crate::users::GUEST_USERNAME;

#[derive(FromRequest)]
#[from_request(via(extract::Json), rejection(AppError))]
pub(crate) struct ApiJson<T>(pub T);

#[derive(FromRequestParts)]
#[from_request(via(extract::Query), rejection(AppError))]
struct ApiQuery<T>(T);

#[derive(FromRequestParts)]
#[from_request(via(extract::Path), rejection(AppError))]
pub(crate) struct ApiPath<T>(pub T);

#[derive(Deserialize)]
struct SearchParams {
    q: Option<String>,
    limit: Option<usize>,
    department: Option<String>,
}

#[derive(Deserialize)]
struct ListParams {
    department: Option<String>,
}

pub fn router(state: &AppState) -> Router<AppState> {
    let limited = Router::new()
        .route(LOGIN, post(login))
        .route(GUEST, post(guest))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            limit_auth_attempts,
        ));

    Router::new()
        .route(HEALTH, get(health))
        .route(ME, get(me))
        .route(DOCUMENTS, get(list_documents))
        .route(DEPARTMENTS, get(departments))
        .route(RELOAD, post(reload))
        .route(&format!("{DOCUMENTS}/{{id}}"), get(get_document))
        .route(SEARCH, get(search_documents))
        .merge(limited)
        .merge(crate::accounts::router())
        .layer(RequestBodyLimitLayer::new(crate::MAX_BODY_BYTES))
        .merge(
            crate::documents::write_routes()
                .layer(RequestBodyLimitLayer::new(MAX_DOCUMENT_REQUEST_BYTES)),
        )
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            crate::REQUEST_TIMEOUT,
        ))
        .merge(
            crate::documents::file_routes()
                .layer(DefaultBodyLimit::max(MAX_ATTACHMENT_REQUEST_BYTES))
                .layer(RequestBodyLimitLayer::new(MAX_ATTACHMENT_REQUEST_BYTES))
                .layer(TimeoutLayer::with_status_code(
                    StatusCode::REQUEST_TIMEOUT,
                    crate::attachments::TRANSFER_TIMEOUT,
                )),
        )
}

pub async fn not_found() -> AppError {
    AppError::NotFound
}

async fn limit_auth_attempts(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Result<Response, AppError> {
    let address = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|info| info.0.ip())
        .ok_or_else(|| AppError::internal("client address unavailable"))?;
    if let Err(retry_after_secs) = state.limiter.check(address) {
        tracing::warn!(%address, "auth rate limit exceeded");
        return Err(AppError::RateLimited { retry_after_secs });
    }
    Ok(next.run(request).await)
}

async fn health(State(state): State<AppState>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok".to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        allow_guest: state.allow_guest,
    })
}

async fn login(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<LoginRequest>,
) -> Result<Json<LoginResponse>, AppError> {
    let users = state.users.clone();
    let user = state
        .users
        .hash_work(move || {
            let password = zeroize::Zeroizing::new(request.password);
            users.authenticate(&request.username, &password)
        })
        .await?
        .ok_or(AppError::InvalidCredentials)?;
    login_response(&state, user)
}

pub(crate) fn login_response(
    state: &AppState,
    user: crate::users::User,
) -> Result<Json<LoginResponse>, AppError> {
    let issued = state
        .tokens
        .issue(&user.username, user.role, user.session_epoch)?;
    Ok(Json(LoginResponse {
        token: issued.token,
        role: user.role,
        display_name: user.display_name,
        expires_at: issued.expires_at,
    }))
}

async fn guest(State(state): State<AppState>) -> Result<Json<LoginResponse>, AppError> {
    if !state.allow_guest {
        return Err(AppError::Forbidden);
    }
    let issued = state.tokens.issue(GUEST_USERNAME, Role::Guest, 0)?;
    Ok(Json(LoginResponse {
        token: issued.token,
        role: Role::Guest,
        display_name: GUEST_DISPLAY_NAME.to_owned(),
        expires_at: issued.expires_at,
    }))
}

async fn me(user: AuthUser, State(state): State<AppState>) -> Json<SessionInfo> {
    Json(user.session_info(state.users.default_password()))
}

async fn departments(user: AuthUser, State(state): State<AppState>) -> Json<Vec<String>> {
    Json(state.documents.snapshot().departments(user.role))
}

async fn reload(user: AuthUser, State(state): State<AppState>) -> Result<StatusCode, AppError> {
    user.require_staff()?;
    state.documents.reload(state.users, user).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_documents(
    user: AuthUser,
    State(state): State<AppState>,
    ApiQuery(params): ApiQuery<ListParams>,
) -> Json<Vec<DocumentListItem>> {
    Json(
        state.documents.snapshot().list_items(
            user.role,
            params
                .department
                .as_deref()
                .filter(|value| !value.trim().is_empty()),
        ),
    )
}

async fn get_document(
    user: AuthUser,
    State(state): State<AppState>,
    ApiPath(id): ApiPath<String>,
) -> Result<Json<Document>, AppError> {
    let index = state.documents.snapshot();
    let document = index.get(user.role, &id).ok_or(AppError::NotFound)?;
    let role = match user.role {
        Role::Guest => "guest",
        Role::Staff => "staff",
    };
    tracing::info!(target: "access", user = %user.username, role, doc = %crate::documents::document_log_ref(&id), action = "view");
    Ok(Json(document.clone()))
}

async fn search_documents(
    user: AuthUser,
    State(state): State<AppState>,
    ApiQuery(params): ApiQuery<SearchParams>,
) -> Result<Json<SearchResponse>, AppError> {
    let query = params.q.as_deref().unwrap_or_default().trim();
    if query.is_empty() {
        return Err(AppError::bad_request("Query must not be empty"));
    }
    if query.chars().count() > MAX_QUERY_LEN {
        return Err(AppError::bad_request(format!(
            "Query must be at most {MAX_QUERY_LEN} characters"
        )));
    }
    let limit = params
        .limit
        .unwrap_or(DEFAULT_SEARCH_LIMIT)
        .clamp(1, MAX_SEARCH_LIMIT);
    Ok(Json(search_department(
        &state.documents.snapshot(),
        user.role,
        query,
        limit,
        params
            .department
            .as_deref()
            .filter(|value| !value.trim().is_empty()),
    )))
}
