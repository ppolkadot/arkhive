pub mod api;

use std::fmt;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Guest,
    Staff,
}

impl Role {
    pub fn can_read(self, access: AccessLevel) -> bool {
        match self {
            Role::Guest => access == AccessLevel::Public,
            Role::Staff => true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AccessLevel {
    Public,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentMeta {
    pub id: String,
    pub title: String,
    pub department: String,
    pub tags: Vec<String>,
    pub access: AccessLevel,
    pub updated: NaiveDate,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentListItem {
    #[serde(flatten)]
    pub meta: DocumentMeta,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snippet: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Document {
    pub meta: DocumentMeta,
    pub body: String,
    #[serde(default)]
    pub revision: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentDraft {
    pub title: String,
    pub department: String,
    pub tags: Vec<String>,
    pub access: AccessLevel,
    pub body: String,
}

#[derive(Serialize, Deserialize)]
pub struct DocumentUpdate {
    #[serde(flatten)]
    pub draft: DocumentDraft,
    pub revision: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchHit {
    pub meta: DocumentMeta,
    pub score: f32,
    pub snippet: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchResponse {
    pub query: String,
    pub total: usize,
    pub hits: Vec<SearchHit>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

impl fmt::Debug for LoginRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoginRequest")
            .field("username", &self.username)
            .field("password", &"<redacted>")
            .finish()
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct LoginResponse {
    pub token: String,
    pub role: Role,
    pub display_name: String,
    pub expires_at: DateTime<Utc>,
}

impl fmt::Debug for LoginResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoginResponse")
            .field("token", &"<redacted>")
            .field("role", &self.role)
            .field("display_name", &self.display_name)
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionInfo {
    pub username: String,
    pub display_name: String,
    pub role: Role,
    #[serde(default)]
    pub admin: bool,
    #[serde(default)]
    pub managed_by_env: bool,
    #[serde(default)]
    pub default_password: bool,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserSummary {
    pub username: String,
    pub display_name: String,
    pub role: Role,
    pub admin: bool,
    pub disabled: bool,
    pub managed_by_env: bool,
}

#[derive(Serialize, Deserialize)]
pub struct CreateUser {
    pub username: String,
    pub display_name: String,
    pub role: Role,
    #[serde(default)]
    pub admin: bool,
    pub password: zeroize::Zeroizing<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateUser {
    pub display_name: Option<String>,
    pub role: Option<Role>,
    pub admin: Option<bool>,
    pub disabled: Option<bool>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateProfile {
    pub display_name: String,
}

#[derive(Serialize, Deserialize)]
pub struct ResetPassword {
    pub password: zeroize::Zeroizing<String>,
}

#[derive(Serialize, Deserialize)]
pub struct ChangePassword {
    pub current: zeroize::Zeroizing<String>,
    pub new: zeroize::Zeroizing<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthResponse {
    pub status: String,
    pub version: String,
    #[serde(default = "guest_allowed_by_default")]
    pub allow_guest: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    Forbidden,
    Conflict,
    InvalidCredentials,
    Unauthorized,
    TokenExpired,
    NotFound,
    BadRequest,
    RateLimited,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiError {
    pub code: ErrorCode,
    pub message: String,
}

fn guest_allowed_by_default() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_access_matrix() {
        assert!(Role::Guest.can_read(AccessLevel::Public));
        assert!(!Role::Guest.can_read(AccessLevel::Internal));
        assert!(Role::Staff.can_read(AccessLevel::Public));
        assert!(Role::Staff.can_read(AccessLevel::Internal));
    }

    #[test]
    fn role_wire_format_is_lowercase() {
        for (role, wire) in [(Role::Guest, "\"guest\""), (Role::Staff, "\"staff\"")] {
            assert_eq!(serde_json::to_string(&role).unwrap(), wire);
            assert_eq!(serde_json::from_str::<Role>(wire).unwrap(), role);
        }
    }

    #[test]
    fn access_level_wire_format_is_lowercase() {
        for (level, wire) in [
            (AccessLevel::Public, "\"public\""),
            (AccessLevel::Internal, "\"internal\""),
        ] {
            assert_eq!(serde_json::to_string(&level).unwrap(), wire);
            assert_eq!(serde_json::from_str::<AccessLevel>(wire).unwrap(), level);
        }
    }

    #[test]
    fn error_code_wire_format_is_snake_case() {
        let cases = [
            (ErrorCode::InvalidCredentials, "\"invalid_credentials\""),
            (ErrorCode::Unauthorized, "\"unauthorized\""),
            (ErrorCode::TokenExpired, "\"token_expired\""),
            (ErrorCode::NotFound, "\"not_found\""),
            (ErrorCode::BadRequest, "\"bad_request\""),
            (ErrorCode::RateLimited, "\"rate_limited\""),
            (ErrorCode::Internal, "\"internal\""),
        ];
        for (code, wire) in cases {
            assert_eq!(serde_json::to_string(&code).unwrap(), wire);
            assert_eq!(serde_json::from_str::<ErrorCode>(wire).unwrap(), code);
        }
    }

    #[test]
    fn unknown_enum_values_are_rejected() {
        assert!(serde_json::from_str::<Role>("\"Staff\"").is_err());
        assert!(serde_json::from_str::<ErrorCode>("\"NotFound\"").is_err());
    }

    #[test]
    fn document_round_trip() {
        let document = Document {
            revision: String::new(),
            meta: DocumentMeta {
                id: "onboarding".into(),
                title: "Onboarding".into(),
                department: "People".into(),
                tags: vec!["hr".into(), "intro".into()],
                access: AccessLevel::Internal,
                updated: NaiveDate::from_ymd_opt(2026, 3, 14).unwrap(),
            },
            body: "Welcome".into(),
        };
        let json = serde_json::to_string(&document).unwrap();
        assert!(json.contains("\"access\":\"internal\""));
        assert!(json.contains("\"updated\":\"2026-03-14\""));
        assert_eq!(serde_json::from_str::<Document>(&json).unwrap(), document);
    }

    #[test]
    fn login_request_debug_hides_password() {
        let request = LoginRequest {
            username: "ada".into(),
            password: "hunter2".into(),
        };
        let shown = format!("{request:?}");
        assert!(shown.contains("ada"));
        assert!(!shown.contains("hunter2"));
    }

    #[test]
    fn login_response_debug_hides_token() {
        let response = LoginResponse {
            token: "secret-token".into(),
            role: Role::Staff,
            display_name: "Ada".into(),
            expires_at: DateTime::UNIX_EPOCH,
        };
        let shown = format!("{response:?}");
        assert!(shown.contains("Ada"));
        assert!(!shown.contains("secret-token"));
    }
}
