use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, patch, post, put};
use shared::api::{PASSWORD, PROFILE, USERS};
use shared::{
    ChangePassword, CreateUser, LoginResponse, ResetPassword, Role, SessionInfo, UpdateProfile,
    UpdateUser, UserSummary,
};

use crate::AppState;
use crate::auth::AuthUser;
use crate::error::AppError;
use crate::routes::{ApiJson, ApiPath, login_response};
use crate::users::{GUEST_USERNAME, StoredUser, User, hash_password, normalize_username};

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route(USERS, get(list).post(create))
        .route(&format!("{USERS}/{{username}}"), patch(update))
        .route(
            &format!("{USERS}/{{username}}/password"),
            post(reset_password),
        )
        .route(PROFILE, patch(profile))
        .route(PASSWORD, put(change_password))
}

async fn list(
    actor: AuthUser,
    State(state): State<AppState>,
) -> Result<Json<Vec<UserSummary>>, AppError> {
    actor.require_admin()?;
    Ok(Json(state.users.summaries()))
}

async fn create(
    actor: AuthUser,
    State(state): State<AppState>,
    ApiJson(request): ApiJson<CreateUser>,
) -> Result<(StatusCode, Json<UserSummary>), AppError> {
    actor.require_admin()?;
    let username = normalize_username(&request.username);
    if !(3..=32).contains(&username.len())
        || !request.username.trim().is_ascii()
        || !username
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'-' | b'_' | b'.'))
        || !username.starts_with(|ch: char| ch.is_ascii_alphanumeric())
        || username == GUEST_USERNAME
    {
        return Err(AppError::bad_request(
            "Use a username of 3 to 32 ASCII characters",
        ));
    }
    let name = display_name(request.display_name)?;
    validate_role(request.role, request.admin)?;
    let hash = password_hash(&state, request.password).await?;
    let user = state
        .users
        .change(actor, true, username, "create", move |users, target| {
            if users.contains_key(target) {
                return Err(AppError::Conflict("Username already exists".to_owned()));
            }
            users.insert(
                target.to_owned(),
                StoredUser {
                    user: User {
                        username: target.to_owned(),
                        display_name: name,
                        role: request.role,
                        admin: request.admin,
                        disabled: false,
                        managed_by_env: false,
                        session_epoch: 0,
                    },
                    password_hash: hash,
                },
            );
            Ok(())
        })
        .await?;
    Ok((StatusCode::CREATED, Json(user.summary())))
}

async fn update(
    actor: AuthUser,
    State(state): State<AppState>,
    ApiPath(username): ApiPath<String>,
    ApiJson(request): ApiJson<UpdateUser>,
) -> Result<Json<UserSummary>, AppError> {
    actor.require_admin()?;
    let target = normalize_username(&username);
    let name = request.display_name.map(display_name).transpose()?;
    let user = state
        .users
        .change(actor, true, target, "update", move |users, target| {
            let entry = editable(users.get_mut(target))?;
            let user = &mut entry.user;
            let role = request.role.unwrap_or(user.role);
            let admin = request.admin.unwrap_or(user.admin && role == Role::Staff);
            validate_role(role, admin)?;
            user.role = role;
            user.admin = admin;
            if let Some(name) = name {
                user.display_name = name;
            }
            if let Some(disabled) = request.disabled {
                if disabled && !user.disabled {
                    user.bump_epoch()?;
                }
                user.disabled = disabled;
            }
            Ok(())
        })
        .await?;
    Ok(Json(user.summary()))
}

async fn reset_password(
    actor: AuthUser,
    State(state): State<AppState>,
    ApiPath(username): ApiPath<String>,
    ApiJson(request): ApiJson<ResetPassword>,
) -> Result<StatusCode, AppError> {
    actor.require_admin()?;
    let target = normalize_username(&username);
    if target == actor.username {
        return Err(AppError::bad_request(
            "Use the profile password form to change your own password",
        ));
    }
    let hash = password_hash(&state, request.password).await?;
    state
        .users
        .change(
            actor,
            true,
            target,
            "reset_password",
            move |users, target| {
                let entry = editable(users.get_mut(target))?;
                entry.user.bump_epoch()?;
                entry.password_hash = hash;
                Ok(())
            },
        )
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn profile(
    actor: AuthUser,
    State(state): State<AppState>,
    ApiJson(request): ApiJson<UpdateProfile>,
) -> Result<Json<SessionInfo>, AppError> {
    actor.require_profile()?;
    let name = display_name(request.display_name)?;
    let mut profile = actor.session_info(state.users.default_password());
    let target = actor.username.clone();
    let user = state
        .users
        .change(actor, false, target, "profile", move |users, target| {
            editable(users.get_mut(target))?.user.display_name = name;
            Ok(())
        })
        .await?;
    profile.display_name = user.display_name;
    profile.role = user.role;
    profile.admin = user.admin;
    profile.default_password = user.admin && state.users.default_password();
    Ok(Json(profile))
}

async fn change_password(
    actor: AuthUser,
    State(state): State<AppState>,
    ApiJson(request): ApiJson<ChangePassword>,
) -> Result<Json<LoginResponse>, AppError> {
    actor.require_profile()?;
    if let Err(retry_after_secs) = state.password_limiter.check(actor.username.clone()) {
        return Err(AppError::RateLimited { retry_after_secs });
    }
    validate_password(&request.new)?;
    let target = actor.username.clone();
    let expected_epoch = actor.session_epoch;
    let username = target.clone();
    let users = state.users.clone();
    let hash = state
        .users
        .hash_work(move || {
            let current = users
                .authenticate(&username, &request.current)
                .ok_or(AppError::InvalidCredentials)?;
            if current.session_epoch != expected_epoch {
                return Err(AppError::Unauthorized);
            }
            hash_password(&request.new).map_err(|error| AppError::internal(error.to_string()))
        })
        .await??;
    let user = state
        .users
        .change(
            actor,
            false,
            target,
            "change_password",
            move |users, target| {
                let entry = editable(users.get_mut(target))?;
                entry.user.bump_epoch()?;
                entry.password_hash = hash;
                Ok(())
            },
        )
        .await?;
    login_response(&state, user)
}

fn editable(entry: Option<&mut StoredUser>) -> Result<&mut StoredUser, AppError> {
    let entry = entry.ok_or(AppError::NotFound)?;
    if entry.user.managed_by_env {
        Err(AppError::Forbidden)
    } else {
        Ok(entry)
    }
}

fn display_name(name: String) -> Result<String, AppError> {
    let name = name.trim();
    if !(1..=60).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err(AppError::bad_request(
            "Use a display name of 1 to 60 characters",
        ));
    }
    Ok(name.to_owned())
}

fn validate_role(role: Role, admin: bool) -> Result<(), AppError> {
    if admin && role != Role::Staff {
        return Err(AppError::bad_request(
            "Admin accounts must have the staff role",
        ));
    }
    Ok(())
}

fn validate_password(password: &str) -> Result<(), AppError> {
    if !(10..=128).contains(&password.chars().count()) {
        return Err(AppError::bad_request(
            "Use a password of 10 to 128 characters",
        ));
    }
    Ok(())
}

async fn password_hash(
    state: &AppState,
    password: zeroize::Zeroizing<String>,
) -> Result<String, AppError> {
    validate_password(&password)?;
    state
        .users
        .hash_work(move || hash_password(&password))
        .await?
        .map_err(|error| AppError::internal(error.to_string()))
}
