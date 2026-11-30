use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use shared::{ApiError, ErrorCode};
use thiserror::Error;

use crate::config::ConfigError;
use crate::index::IndexError;
use crate::tls::TlsError;
use crate::users::UsersError;

const MSG_INVALID_CREDENTIALS: &str = "Invalid username or password";
const MSG_UNAUTHORIZED: &str = "Authentication required";
const MSG_TOKEN_EXPIRED: &str = "Token expired";
const MSG_NOT_FOUND: &str = "Not found";
const MSG_RATE_LIMITED: &str = "Too many requests";
const MSG_INTERNAL: &str = "Internal server error";

#[derive(Debug, Error)]
pub enum AppError {
    #[error("invalid credentials")]
    InvalidCredentials,
    #[error("unauthorized")]
    Unauthorized,
    #[error("token expired")]
    TokenExpired,
    #[error("forbidden")]
    Forbidden,
    #[error("conflict: {0}")]
    Conflict(String),
    #[error("request body too large")]
    PayloadTooLarge,
    #[error("unsupported attachment type")]
    UnsupportedAttachmentType,
    #[error("attachment limit reached")]
    AttachmentLimitReached,
    #[error("not found")]
    NotFound,
    #[error("bad request: {0}")]
    BadRequest(String),
    #[error("rate limited, retry in {retry_after_secs}s")]
    RateLimited { retry_after_secs: u64 },
    #[error("internal error: {0}")]
    Internal(String),
}

impl AppError {
    pub fn bad_request(message: impl Into<String>) -> Self {
        AppError::BadRequest(message.into())
    }

    pub fn internal(message: impl Into<String>) -> Self {
        AppError::Internal(message.into())
    }

    fn parts(&self) -> (StatusCode, ErrorCode, String) {
        match self {
            AppError::InvalidCredentials => (
                StatusCode::UNAUTHORIZED,
                ErrorCode::InvalidCredentials,
                MSG_INVALID_CREDENTIALS.to_owned(),
            ),
            AppError::Unauthorized => (
                StatusCode::UNAUTHORIZED,
                ErrorCode::Unauthorized,
                MSG_UNAUTHORIZED.to_owned(),
            ),
            AppError::TokenExpired => (
                StatusCode::UNAUTHORIZED,
                ErrorCode::TokenExpired,
                MSG_TOKEN_EXPIRED.to_owned(),
            ),
            AppError::Forbidden => (
                StatusCode::FORBIDDEN,
                ErrorCode::Forbidden,
                "Forbidden".to_owned(),
            ),
            AppError::Conflict(message) => {
                (StatusCode::CONFLICT, ErrorCode::Conflict, message.clone())
            }
            AppError::PayloadTooLarge => (
                StatusCode::PAYLOAD_TOO_LARGE,
                ErrorCode::PayloadTooLarge,
                "Request body too large".to_owned(),
            ),
            AppError::UnsupportedAttachmentType => (
                StatusCode::BAD_REQUEST,
                ErrorCode::UnsupportedAttachmentType,
                "Unsupported attachment type".to_owned(),
            ),
            AppError::AttachmentLimitReached => (
                StatusCode::BAD_REQUEST,
                ErrorCode::AttachmentLimitReached,
                "Attachment limit reached".to_owned(),
            ),
            AppError::NotFound => (
                StatusCode::NOT_FOUND,
                ErrorCode::NotFound,
                MSG_NOT_FOUND.to_owned(),
            ),
            AppError::BadRequest(message) => (
                StatusCode::BAD_REQUEST,
                ErrorCode::BadRequest,
                message.clone(),
            ),
            AppError::RateLimited { .. } => (
                StatusCode::TOO_MANY_REQUESTS,
                ErrorCode::RateLimited,
                MSG_RATE_LIMITED.to_owned(),
            ),
            AppError::Internal(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                ErrorCode::Internal,
                MSG_INTERNAL.to_owned(),
            ),
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        if let AppError::Internal(detail) = &self {
            tracing::error!(%detail, "internal error");
        }
        let (status, code, message) = self.parts();
        let mut response = (status, Json(ApiError { code, message })).into_response();
        let headers = response.headers_mut();
        if status == StatusCode::UNAUTHORIZED {
            headers.insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        }
        if let AppError::RateLimited { retry_after_secs } = self {
            headers.insert(header::RETRY_AFTER, HeaderValue::from(retry_after_secs));
        }
        response
    }
}

impl From<JsonRejection> for AppError {
    fn from(error: JsonRejection) -> Self {
        if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
            return AppError::PayloadTooLarge;
        }
        AppError::bad_request("Malformed or invalid JSON body")
    }
}

impl From<QueryRejection> for AppError {
    fn from(_: QueryRejection) -> Self {
        AppError::bad_request("Malformed or invalid query string")
    }
}

impl From<PathRejection> for AppError {
    fn from(_: PathRejection) -> Self {
        AppError::NotFound
    }
}

#[derive(Debug, Error)]
pub enum StartupError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Tls(#[from] TlsError),
    #[error(transparent)]
    Users(#[from] UsersError),
    #[error(transparent)]
    Index(#[from] IndexError),
    #[error("cannot listen on {address}: {source}")]
    Bind {
        address: String,
        source: std::io::Error,
    },
    #[error("server failed: {0}")]
    Serve(std::io::Error),
    #[error("startup task failed: {0}")]
    Task(String),
    #[error("cannot build token keys: {0}")]
    Token(#[from] jsonwebtoken::errors::Error),
}
