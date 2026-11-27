mod common;

use common::{
    Options, STAFF_PASSWORD, STAFF_USER, TOKEN_SECRET, VISITOR_PASSWORD, VISITOR_USER, forge_token,
    json, start, start_with,
};
use reqwest::header::{AUTHORIZATION, RETRY_AFTER, WWW_AUTHENTICATE};
use shared::{ApiError, ErrorCode, LoginResponse, Role, SessionInfo};

#[tokio::test]
async fn staff_login_succeeds_and_me_matches() {
    let server = start().await;
    let response = server.login(STAFF_USER, STAFF_PASSWORD).await;
    assert_eq!(response.status(), 200);
    let login: LoginResponse = json(response).await;
    assert_eq!(login.role, Role::Staff);
    assert_eq!(login.display_name, "Staff Tester");
    assert!(!login.token.is_empty());
    assert!(login.expires_at > chrono::Utc::now());

    let me: SessionInfo = json(server.get("/auth/me", Some(&login.token)).await).await;
    assert_eq!(me.username, STAFF_USER);
    assert_eq!(me.display_name, "Staff Tester");
    assert_eq!(me.role, Role::Staff);
    assert_eq!(me.expires_at, login.expires_at);
}

#[tokio::test]
async fn login_ignores_username_case() {
    let server = start().await;
    let response = server.login("StAfF", STAFF_PASSWORD).await;
    assert_eq!(response.status(), 200);
    let login: LoginResponse = json(response).await;
    assert_eq!(login.role, Role::Staff);
}

#[tokio::test]
async fn wrong_password_and_unknown_user_look_identical() {
    let server = start().await;
    let wrong = server.login(STAFF_USER, "not-the-password").await;
    let unknown = server.login("nobody", "not-the-password").await;
    let reserved = server.login("guest", "").await;

    for response in [&wrong, &unknown, &reserved] {
        assert_eq!(response.status(), 401);
        assert_eq!(response.headers()[WWW_AUTHENTICATE], "Bearer");
    }
    let wrong_body = wrong.bytes().await.unwrap();
    let unknown_body = unknown.bytes().await.unwrap();
    let reserved_body = reserved.bytes().await.unwrap();
    assert_eq!(wrong_body, unknown_body);
    assert_eq!(wrong_body, reserved_body);

    let error: ApiError = serde_json::from_slice(&wrong_body).unwrap();
    assert_eq!(error.code, ErrorCode::InvalidCredentials);
}

#[tokio::test]
async fn guest_token_gives_guest_session() {
    let server = start().await;
    let response = server
        .post_json("/auth/guest", &serde_json::json!({}))
        .await;
    assert_eq!(response.status(), 200);
    let login: LoginResponse = json(response).await;
    assert_eq!(login.role, Role::Guest);
    assert_eq!(login.display_name, "Guest");

    let me: SessionInfo = json(server.get("/auth/me", Some(&login.token)).await).await;
    assert_eq!(me.username, "guest");
    assert_eq!(me.display_name, "Guest");
    assert_eq!(me.role, Role::Guest);
}

#[tokio::test]
async fn missing_authorization_is_unauthorized() {
    let server = start().await;
    let response = server.get("/auth/me", None).await;
    assert_eq!(response.status(), 401);
    assert_eq!(response.headers()[WWW_AUTHENTICATE], "Bearer");
    let error: ApiError = json(response).await;
    assert_eq!(error.code, ErrorCode::Unauthorized);
}

#[tokio::test]
async fn malformed_credentials_are_unauthorized() {
    let server = start().await;
    let token = server.staff_token().await;
    let headers = [
        "Bearer".to_owned(),
        "Bearer ".to_owned(),
        "Bearer not.a.jwt".to_owned(),
        "Bearer garbage".to_owned(),
        format!("Basic {token}"),
        token.clone(),
    ];
    for value in headers {
        let response = server
            .client
            .get(server.url("/auth/me"))
            .header(AUTHORIZATION, value.as_str())
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 401, "{value}");
        assert_eq!(response.headers()[WWW_AUTHENTICATE], "Bearer");
        let error: ApiError = json(response).await;
        assert_eq!(error.code, ErrorCode::Unauthorized, "{value}");
    }
}

#[tokio::test]
async fn token_signed_with_other_secret_is_rejected() {
    let server = start().await;
    let forged = forge_token(&[7u8; 32], STAFF_USER, Role::Staff, 600);
    let response = server.get("/auth/me", Some(&forged)).await;
    assert_eq!(response.status(), 401);
    let error: ApiError = json(response).await;
    assert_eq!(error.code, ErrorCode::Unauthorized);
}

#[tokio::test]
async fn role_claim_is_never_trusted() {
    let server = start().await;

    let guest_as_staff = forge_token(&TOKEN_SECRET, "guest", Role::Staff, 600);
    let me: SessionInfo = json(server.get("/auth/me", Some(&guest_as_staff)).await).await;
    assert_eq!(me.role, Role::Guest);
    assert_eq!(
        server
            .get("/documents/incident-runbook", Some(&guest_as_staff))
            .await
            .status(),
        404
    );

    let visitor_as_staff = forge_token(&TOKEN_SECRET, VISITOR_USER, Role::Staff, 600);
    let me: SessionInfo = json(server.get("/auth/me", Some(&visitor_as_staff)).await).await;
    assert_eq!(me.role, Role::Guest);
    assert_eq!(me.display_name, "Visitor Tester");

    let staff_as_guest = forge_token(&TOKEN_SECRET, STAFF_USER, Role::Guest, 600);
    let me: SessionInfo = json(server.get("/auth/me", Some(&staff_as_guest)).await).await;
    assert_eq!(me.role, Role::Staff);
}

#[tokio::test]
async fn guest_role_user_can_log_in_with_password() {
    let server = start().await;
    let token = server.login_token(VISITOR_USER, VISITOR_PASSWORD).await;
    let me: SessionInfo = json(server.get("/auth/me", Some(&token)).await).await;
    assert_eq!(me.role, Role::Guest);
    assert_eq!(me.username, VISITOR_USER);
}

#[tokio::test]
async fn expired_token_reports_token_expired() {
    let server = start().await;
    let expired = forge_token(&TOKEN_SECRET, STAFF_USER, Role::Staff, -30);
    let response = server.get("/auth/me", Some(&expired)).await;
    assert_eq!(response.status(), 401);
    assert_eq!(response.headers()[WWW_AUTHENTICATE], "Bearer");
    let error: ApiError = json(response).await;
    assert_eq!(error.code, ErrorCode::TokenExpired);
}

#[tokio::test]
async fn token_for_user_removed_from_store_is_rejected() {
    let server = start().await;
    let token = server.staff_token().await;
    let without_staff = start_with(Options {
        staff_enabled: false,
        ..Options::default()
    })
    .await;
    let response = without_staff.get("/auth/me", Some(&token)).await;
    assert_eq!(response.status(), 401);
    let error: ApiError = json(response).await;
    assert_eq!(error.code, ErrorCode::Unauthorized);
}

#[tokio::test]
async fn login_attempts_are_rate_limited_per_client() {
    let server = start_with(Options {
        login_attempts: 3,
        ..Options::default()
    })
    .await;

    for _ in 0..3 {
        let response = server.login(STAFF_USER, "wrong").await;
        assert_eq!(response.status(), 401);
    }
    let blocked = server.login(STAFF_USER, STAFF_PASSWORD).await;
    assert_eq!(blocked.status(), 429);
    let retry_after: u64 = blocked.headers()[RETRY_AFTER]
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!((1..=60).contains(&retry_after));
    let error: ApiError = json(blocked).await;
    assert_eq!(error.code, ErrorCode::RateLimited);

    let guest = server
        .post_json("/auth/guest", &serde_json::json!({}))
        .await;
    assert_eq!(guest.status(), 429);

    assert_eq!(server.get("/health", None).await.status(), 200);
}

#[tokio::test]
async fn rate_limit_does_not_apply_to_authenticated_reads() {
    let server = start_with(Options {
        login_attempts: 2,
        ..Options::default()
    })
    .await;
    let token = server.staff_token().await;
    for _ in 0..5 {
        assert_eq!(server.get("/auth/me", Some(&token)).await.status(), 200);
    }
}
