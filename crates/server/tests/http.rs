mod common;

use common::{json, start};
use reqwest::header::{CACHE_CONTROL, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS};
use shared::{ApiError, ErrorCode};

#[tokio::test]
async fn health_needs_no_authentication() {
    let server = start().await;
    let response = server.get("/health", None).await;
    assert_eq!(response.status(), 200);
    let body: serde_json::Value = json(response).await;
    assert_eq!(body["status"], "ok");
    assert_eq!(body["version"], env!("CARGO_PKG_VERSION"));
}

#[tokio::test]
async fn responses_carry_hardening_headers() {
    let server = start().await;
    let token = server.staff_token().await;
    let responses = [
        server.get("/health", None).await,
        server.get("/auth/me", None).await,
        server.get("/documents", Some(&token)).await,
        server.get("/nothing-here", None).await,
        server.login("nobody", "x").await,
    ];
    for response in responses {
        assert_eq!(response.headers()[CACHE_CONTROL], "no-store");
        assert_eq!(response.headers()[X_CONTENT_TYPE_OPTIONS], "nosniff");
    }
}

#[tokio::test]
async fn unknown_routes_return_json_404() {
    let server = start().await;
    for url in [
        format!("{}/nope", server.base),
        server.url("/nope"),
        server.url("/documents/a/b"),
    ] {
        let response = server.client.get(&url).send().await.unwrap();
        assert_eq!(response.status(), 404, "{url}");
        assert!(
            response.headers()[CONTENT_TYPE]
                .to_str()
                .unwrap()
                .starts_with("application/json")
        );
        let error: ApiError = json(response).await;
        assert_eq!(error.code, ErrorCode::NotFound);
    }
}

#[tokio::test]
async fn malformed_json_gets_an_api_error() {
    let server = start().await;
    let cases = [
        ("application/json", "{not json"),
        ("application/json", r#"{"username":"a"}"#),
        ("application/json", r#"{"username":1,"password":2}"#),
        ("text/plain", r#"{"username":"a","password":"b"}"#),
    ];
    for (content_type, body) in cases {
        let response = server
            .client
            .post(server.url("/auth/login"))
            .header(CONTENT_TYPE, content_type)
            .body(body)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 400, "{body}");
        let error: ApiError = json(response).await;
        assert_eq!(error.code, ErrorCode::BadRequest, "{body}");
    }
}

#[tokio::test]
async fn oversized_bodies_are_refused() {
    let server = start().await;
    let padding = "x".repeat(20 * 1024);
    let response = server
        .post_json(
            "/auth/login",
            &serde_json::json!({ "username": "staff", "password": padding }),
        )
        .await;
    assert_eq!(response.status(), 413);
}
