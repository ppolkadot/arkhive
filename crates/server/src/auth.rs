use axum::extract::FromRequestParts;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use chrono::{DateTime, Duration, Utc};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use serde::{Deserialize, Serialize};
use shared::{Role, SessionInfo};
use uuid::Uuid;

use crate::AppState;
use crate::error::AppError;
use crate::users::{GUEST_DISPLAY_NAME, GUEST_USERNAME};

pub const ISSUER: &str = "arkhive";
pub const AUDIENCE: &str = "arkhive-client";

#[derive(Debug, Serialize, Deserialize)]
pub struct Claims {
    pub sub: String,
    pub role: Role,
    pub iat: i64,
    pub exp: i64,
    pub iss: String,
    pub aud: String,
    pub jti: String,
    #[serde(default)]
    pub epoch: u64,
}

pub struct IssuedToken {
    pub token: String,
    pub expires_at: DateTime<Utc>,
}

pub struct TokenService {
    encoding: EncodingKey,
    decoding: DecodingKey,
    validation: Validation,
    ttl: Duration,
}

impl TokenService {
    pub fn new(
        secret: &[u8],
        ttl_minutes: u32,
    ) -> Result<TokenService, jsonwebtoken::errors::Error> {
        let mut validation = Validation::new(Algorithm::HS256);
        validation.validate_exp = false;
        validation.set_issuer(&[ISSUER]);
        validation.set_audience(&[AUDIENCE]);
        validation.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
        Ok(TokenService {
            encoding: EncodingKey::from_secret(secret)?,
            decoding: DecodingKey::from_secret(secret)?,
            validation,
            ttl: Duration::minutes(i64::from(ttl_minutes)),
        })
    }

    pub fn issue(&self, subject: &str, role: Role, epoch: u64) -> Result<IssuedToken, AppError> {
        let issued_at = Utc::now();
        let expires_at = issued_at + self.ttl;
        let claims = Claims {
            sub: subject.to_owned(),
            epoch,
            role,
            iat: issued_at.timestamp(),
            exp: expires_at.timestamp(),
            iss: ISSUER.to_owned(),
            aud: AUDIENCE.to_owned(),
            jti: Uuid::new_v4().to_string(),
        };
        let token = encode(&Header::new(Algorithm::HS256), &claims, &self.encoding)
            .map_err(|error| AppError::internal(format!("token signing failed: {error}")))?;
        let expires_at = DateTime::from_timestamp(claims.exp, 0)
            .ok_or_else(|| AppError::internal("token expiry out of range"))?;
        Ok(IssuedToken { token, expires_at })
    }

    pub fn verify(&self, token: &str) -> Result<Claims, AppError> {
        let claims = decode::<Claims>(token, &self.decoding, &self.validation)
            .map_err(|_| AppError::Unauthorized)?
            .claims;
        if claims.exp <= Utc::now().timestamp() {
            return Err(AppError::TokenExpired);
        }
        Ok(claims)
    }
}

#[derive(Debug, Clone)]
pub struct AuthUser {
    pub username: String,
    pub display_name: String,
    pub role: Role,
    pub expires_at: DateTime<Utc>,
    pub admin: bool,
    pub managed_by_env: bool,
    pub session_epoch: u64,
}

impl AuthUser {
    pub fn require_staff(&self) -> Result<(), AppError> {
        if self.role == Role::Staff {
            Ok(())
        } else {
            Err(AppError::Forbidden)
        }
    }

    pub fn require_admin(&self) -> Result<(), AppError> {
        if self.admin {
            Ok(())
        } else {
            Err(AppError::Forbidden)
        }
    }

    pub fn require_profile(&self) -> Result<(), AppError> {
        if self.username == GUEST_USERNAME || self.managed_by_env {
            Err(AppError::Forbidden)
        } else {
            Ok(())
        }
    }

    pub fn session_info(&self, default_password: bool) -> SessionInfo {
        SessionInfo {
            username: self.username.clone(),
            display_name: self.display_name.clone(),
            role: self.role,
            admin: self.admin,
            managed_by_env: self.managed_by_env,
            default_password: self.admin && default_password,
            expires_at: self.expires_at,
        }
    }
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = bearer_token(parts).ok_or(AppError::Unauthorized)?;
        let claims = state.tokens.verify(token)?;
        let expires_at = DateTime::from_timestamp(claims.exp, 0).ok_or(AppError::Unauthorized)?;

        if claims.sub == GUEST_USERNAME {
            if !state.allow_guest {
                return Err(AppError::Unauthorized);
            }
            return Ok(AuthUser {
                username: GUEST_USERNAME.to_owned(),
                display_name: GUEST_DISPLAY_NAME.to_owned(),
                role: Role::Guest,
                admin: false,
                managed_by_env: false,
                session_epoch: 0,
                expires_at,
            });
        }
        let user = state.users.get(&claims.sub).ok_or(AppError::Unauthorized)?;
        if user.disabled || user.session_epoch != claims.epoch {
            return Err(AppError::Unauthorized);
        }
        Ok(AuthUser {
            username: user.username.clone(),
            display_name: user.display_name.clone(),
            role: user.role,
            admin: user.admin,
            managed_by_env: user.managed_by_env,
            session_epoch: user.session_epoch,
            expires_at,
        })
    }
}

pub(crate) struct StaffUser(pub AuthUser);

impl FromRequestParts<AppState> for StaffUser {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        let user = AuthUser::from_request_parts(parts, state).await?;
        user.require_staff()?;
        Ok(Self(user))
    }
}

fn bearer_token(parts: &Parts) -> Option<&str> {
    let value = parts.headers.get(AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    let token = token.trim();
    (scheme.eq_ignore_ascii_case("bearer") && !token.is_empty()).then_some(token)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &[u8] = &[9u8; 32];

    fn claims(sub: &str, exp_offset: i64) -> Claims {
        let now = Utc::now().timestamp();
        Claims {
            sub: sub.to_owned(),
            epoch: 0,
            role: Role::Staff,
            iat: now,
            exp: now + exp_offset,
            iss: ISSUER.to_owned(),
            aud: AUDIENCE.to_owned(),
            jti: Uuid::new_v4().to_string(),
        }
    }

    fn sign(claims: &Claims, secret: &[u8]) -> String {
        encode(
            &Header::new(Algorithm::HS256),
            claims,
            &EncodingKey::from_secret(secret).unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn issued_token_verifies() {
        let service = TokenService::new(SECRET, 60).unwrap();
        let issued = service.issue("ada", Role::Staff, 0).unwrap();
        let claims = service.verify(&issued.token).unwrap();
        assert_eq!(claims.sub, "ada");
        assert_eq!(claims.role, Role::Staff);
        assert_eq!(claims.iss, ISSUER);
        assert_eq!(claims.aud, AUDIENCE);
        assert_eq!(claims.exp - claims.iat, 3600);
        assert_eq!(issued.expires_at.timestamp(), claims.exp);
    }

    #[test]
    fn every_token_has_a_unique_id() {
        let service = TokenService::new(SECRET, 5).unwrap();
        let first = service.issue("ada", Role::Staff, 0).unwrap();
        let second = service.issue("ada", Role::Staff, 0).unwrap();
        let first = service.verify(&first.token).unwrap();
        let second = service.verify(&second.token).unwrap();
        assert_ne!(first.jti, second.jti);
    }

    #[test]
    fn expired_token_is_reported_as_expired() {
        let service = TokenService::new(SECRET, 60).unwrap();
        let token = sign(&claims("ada", -10), SECRET);
        assert!(matches!(
            service.verify(&token),
            Err(AppError::TokenExpired)
        ));
    }

    #[test]
    fn wrong_secret_is_unauthorized() {
        let service = TokenService::new(SECRET, 60).unwrap();
        let token = sign(&claims("ada", 600), &[1u8; 32]);
        assert!(matches!(
            service.verify(&token),
            Err(AppError::Unauthorized)
        ));
    }

    #[test]
    fn wrong_issuer_or_audience_is_unauthorized() {
        let service = TokenService::new(SECRET, 60).unwrap();
        let mut bad_issuer = claims("ada", 600);
        bad_issuer.iss = "someone-else".to_owned();
        let mut bad_audience = claims("ada", 600);
        bad_audience.aud = "other".to_owned();
        let mut expired_bad_audience = claims("ada", -10);
        expired_bad_audience.aud = "other".to_owned();
        for forged in [bad_issuer, bad_audience, expired_bad_audience] {
            let token = sign(&forged, SECRET);
            assert!(matches!(
                service.verify(&token),
                Err(AppError::Unauthorized)
            ));
        }
    }

    #[test]
    fn other_algorithms_are_rejected() {
        let service = TokenService::new(SECRET, 60).unwrap();
        let token = encode(
            &Header::new(Algorithm::HS512),
            &claims("ada", 600),
            &EncodingKey::from_secret(SECRET).unwrap(),
        )
        .unwrap();
        assert!(matches!(
            service.verify(&token),
            Err(AppError::Unauthorized)
        ));
    }

    #[test]
    fn unsigned_and_garbage_tokens_are_rejected() {
        let service = TokenService::new(SECRET, 60).unwrap();
        for token in ["", "abc", "a.b.c", "eyJhbGciOiJub25lIn0.e30."] {
            assert!(matches!(service.verify(token), Err(AppError::Unauthorized)));
        }
    }
}
