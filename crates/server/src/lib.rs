mod accounts;
mod atomic;
pub mod auth;
pub mod config;
pub mod documents;
pub mod error;
pub mod index;
pub mod rate_limit;
pub mod routes;
pub mod search;
pub mod tls;
pub mod users;

use std::future::Future;
use std::net::{SocketAddr, TcpListener};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::http::{HeaderValue, Request, StatusCode, header};
use axum_server::Handle;
use axum_server::tls_rustls::RustlsConfig;
use shared::api::API_PREFIX;
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::{DefaultOnResponse, TraceLayer};
use tracing::Level;

use crate::auth::TokenService;
use crate::config::{ConfigError, MIN_TOKEN_SECRET_BYTES, Secrets, ServerConfig};
use crate::documents::DocumentStore;
use crate::error::StartupError;
use crate::index::Index;
use crate::rate_limit::{RateLimiter, WINDOW};
use crate::users::UserStore;

pub const MAX_BODY_BYTES: usize = 16 * 1024;
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
pub const SHUTDOWN_GRACE: Duration = Duration::from_secs(5);

#[derive(Clone)]
pub struct AppState {
    pub users: Arc<UserStore>,
    pub documents: Arc<DocumentStore>,
    pub tokens: Arc<TokenService>,
    pub limiter: Arc<RateLimiter>,
    pub password_limiter: Arc<RateLimiter<String>>,
    pub allow_guest: bool,
}

impl AppState {
    pub fn new(
        users: UserStore,
        documents: DocumentStore,
        tokens: TokenService,
        limiter: RateLimiter,
        allow_guest: bool,
    ) -> AppState {
        AppState {
            users: Arc::new(users),
            documents: Arc::new(documents),
            tokens: Arc::new(tokens),
            password_limiter: Arc::new(limiter.for_accounts()),
            limiter: Arc::new(limiter),
            allow_guest,
        }
    }
}

pub fn build_router(state: AppState) -> Router {
    let api = routes::router(&state);
    Router::new()
        .nest(API_PREFIX, api)
        .fallback(routes::not_found)
        .with_state(state)
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            REQUEST_TIMEOUT,
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(|request: &Request<_>| {
                    tracing::info_span!(
                        "request",
                        method = %request.method(),
                        path = %request.uri().path(),
                    )
                })
                .on_response(DefaultOnResponse::new().level(Level::INFO)),
        )
}

pub struct Server {
    listener: TcpListener,
    tls: Arc<rustls::ServerConfig>,
    state: AppState,
}

impl Server {
    pub fn local_addr(&self) -> Result<SocketAddr, StartupError> {
        self.listener
            .local_addr()
            .map_err(|source| StartupError::Bind {
                address: "listener".to_owned(),
                source,
            })
    }

    pub async fn run(
        self,
        shutdown: impl Future<Output = ()> + Send + 'static,
    ) -> Result<(), StartupError> {
        let address = self.local_addr()?;
        let handle: Handle<SocketAddr> = Handle::new();
        let stopper = handle.clone();
        tokio::spawn(async move {
            shutdown.await;
            tracing::info!("shutting down");
            stopper.graceful_shutdown(Some(SHUTDOWN_GRACE));
        });

        tracing::info!("listening on https://{address}");
        let app = build_router(self.state).into_make_service_with_connect_info::<SocketAddr>();
        axum_server::tls_rustls::from_tcp_rustls(self.listener, RustlsConfig::from_config(self.tls))
            .map_err(StartupError::Serve)?
            .handle(handle)
            .serve(app)
            .await
            .map_err(StartupError::Serve)
    }
}

pub async fn prepare(config: &ServerConfig, secrets: Secrets) -> Result<Server, StartupError> {
    config.validate()?;
    if secrets.token_secret.len() < MIN_TOKEN_SECRET_BYTES {
        return Err(ConfigError::ShortTokenSecret.into());
    }
    let tls = tls::server_config(&config.cert_path, &config.key_path)?;
    let index = Index::load_dir(&config.documents_dir)?;

    let Secrets {
        token_secret,
        env_users,
    } = secrets;
    let users_path = config.users_path.clone();
    let users = tokio::task::spawn_blocking(move || UserStore::load(&users_path, env_users))
        .await
        .map_err(|error| StartupError::Task(error.to_string()))??;
    let tokens = TokenService::new(&token_secret, config.token_ttl_minutes)?;
    drop(token_secret);
    let limiter = RateLimiter::new(config.login_attempts_per_minute, WINDOW);

    tracing::info!(users = users.len(), documents = index.len(), "data loaded");

    let address = format!("{}:{}", config.host, config.port);
    let listener = TcpListener::bind((config.host.as_str(), config.port))
        .and_then(|listener| listener.set_nonblocking(true).map(|()| listener))
        .map_err(|source| StartupError::Bind { address, source })?;

    Ok(Server {
        listener,
        tls,
        state: AppState::new(
            users,
            DocumentStore::new(config.documents_dir.clone(), index),
            tokens,
            limiter,
            config.allow_guest,
        ),
    })
}

pub async fn serve(
    config: &ServerConfig,
    secrets: Secrets,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> Result<(), StartupError> {
    prepare(config, secrets).await?.run(shutdown).await
}
