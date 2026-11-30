mod common;

use std::fs;

use common::{
    ADMIN_PASSWORD, ADMIN_USER, EDITOR_PASSWORD, EDITOR_USER, STAFF_USER, TOKEN_SECRET, TestServer,
    VISITOR_PASSWORD, VISITOR_USER, forge_token, json, start_release,
};
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use shared::api::MAX_DOCUMENT_REQUEST_BYTES;
use shared::{
    ApiError, Document, DocumentListItem, ErrorCode, HealthResponse, LoginResponse, Role,
    SearchResponse, SessionInfo, UserSummary,
};

async fn request(
    server: &TestServer,
    method: Method,
    path: &str,
    token: Option<&str>,
    body: &Value,
) -> Response {
    let mut req = server.client.request(method, server.url(path));
    if let Some(token) = token {
        req = req.bearer_auth(token);
    }
    if !body.is_null() {
        req = req.json(body);
    }
    req.send().await.unwrap()
}

fn draft(title: &str, body: &str) -> Value {
    json!({"title":title, "department":"Operations", "tags":["handbook"], "access":"internal", "body":body})
}

fn edit(document: &Document, body: &str) -> Value {
    let mut value = draft(&document.meta.title, body);
    value["revision"] = json!(document.revision);
    value
}

async fn create(server: &TestServer, token: &str, title: &str, body: &str) -> Document {
    let response = request(
        server,
        Method::POST,
        "/documents",
        Some(token),
        &draft(title, body),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    json(response).await
}

#[tokio::test]
async fn new_endpoints_enforce_role_and_account_permissions() {
    let server = start_release(true).await;
    let guest = server.guest_token().await;
    let staff = server.login_token(EDITOR_USER, EDITOR_PASSWORD).await;
    let admin = server.login_token(ADMIN_USER, ADMIN_PASSWORD).await;
    for (token, statuses, suffix, current) in [
        (None, [401; 10], "anonymous", ""),
        (
            Some(guest.as_str()),
            [200, 403, 403, 403, 403, 403, 403, 403, 403, 403],
            "guest",
            "",
        ),
        (
            Some(staff.as_str()),
            [200, 204, 403, 403, 403, 403, 200, 200, 201, 200],
            "staff",
            EDITOR_PASSWORD,
        ),
        (
            Some(admin.as_str()),
            [200, 204, 200, 201, 200, 204, 200, 200, 201, 200],
            "admin",
            ADMIN_PASSWORD,
        ),
    ] {
        let title = format!("Document {suffix}");
        let path = format!("/documents/document-{suffix}");
        let account = "/users/new-user";
        let endpoints = [
            (Method::GET, "/departments", Value::Null),
            (Method::POST, "/admin/reload", Value::Null),
            (Method::GET, "/users", Value::Null),
            (
                Method::POST,
                "/users",
                json!({"username":"new-user","display_name":"New User","role":"guest","password":"initial-password"}),
            ),
            (
                Method::PATCH,
                account,
                json!({"display_name":"Updated User"}),
            ),
            (
                Method::POST,
                "/users/new-user/password",
                json!({"password":"reset-password"}),
            ),
            (Method::PATCH, "/me", json!({"display_name":"New Name"})),
        ];
        for ((method, url, body), status) in endpoints.into_iter().zip(statuses) {
            let response = request(&server, method.clone(), url, token, &body).await;
            assert_eq!(
                response.status().as_u16(),
                status,
                "{suffix} {method} {url}"
            );
        }
        let changed = request(
            &server,
            Method::PUT,
            "/me/password",
            token,
            &json!({"current":current,"new":"updated-password"}),
        )
        .await;
        assert_eq!(changed.status().as_u16(), statuses[7], "{suffix} password");
        let renewed = if changed.status().is_success() {
            Some(json::<LoginResponse>(changed).await.token)
        } else {
            None
        };
        let token = renewed.as_deref().or(token);
        let created = request(
            &server,
            Method::POST,
            "/documents",
            token,
            &draft(&title, "First version"),
        )
        .await;
        assert_eq!(created.status().as_u16(), statuses[8], "{suffix} create");
        let body = if created.status().is_success() {
            edit(&json(created).await, "Second version")
        } else {
            json!({"title":title,"department":"Operations","tags":[],"access":"internal","body":"Second version","revision":"outdated"})
        };
        let updated = request(&server, Method::PUT, &path, token, &body).await;
        assert_eq!(updated.status().as_u16(), statuses[9], "{suffix} edit");
    }
}

#[tokio::test]
async fn guests_see_only_public_departments_and_list_snippets_are_bounded() {
    let server = start_release(true).await;
    let guest = server.guest_token().await;
    let staff = server.staff_token().await;
    let departments: Vec<String> = json(server.get("/departments", Some(&guest)).await).await;
    let all: Vec<String> = json(server.get("/departments", Some(&staff)).await).await;
    let internal = all
        .iter()
        .find(|department| !departments.contains(department))
        .unwrap();
    for path in ["/documents", "/search"] {
        let response = server
            .client
            .get(server.url(path))
            .query(&[
                ("department", internal.as_str()),
                ("q", common::SECRET_WORD),
            ])
            .bearer_auth(&guest)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        if path == "/search" {
            assert_eq!(json::<SearchResponse>(response).await.total, 0);
        } else {
            assert!(json::<Vec<DocumentListItem>>(response).await.is_empty());
        }
    }
    let doc = create(
        &server,
        &staff,
        "Document with preview",
        &"long text ".repeat(150),
    )
    .await;
    let response = server
        .client
        .get(server.url("/documents"))
        .query(&[("department", "Operations")])
        .bearer_auth(&staff)
        .send()
        .await
        .unwrap();
    let items: Vec<DocumentListItem> = json(response).await;
    assert!(
        items
            .iter()
            .all(|item| item.meta.department == "Operations")
    );
    let preview = items
        .into_iter()
        .find(|item| item.meta.id == doc.meta.id)
        .unwrap()
        .snippet
        .unwrap();
    assert!(preview.starts_with("long text"));
    assert!(preview.chars().count() <= 160);
}

#[tokio::test]
async fn guest_switch_blocks_new_and_existing_synthetic_sessions() {
    let server = start_release(false).await;
    let status: HealthResponse = json(server.get("/health", None).await).await;
    assert!(!status.allow_guest);
    let response = server.post_json("/auth/guest", &json!({})).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let error: ApiError = json(response).await;
    assert_eq!(error.code, ErrorCode::Forbidden);
    let token = forge_token(&TOKEN_SECRET, "guest", Role::Guest, 60);
    assert_eq!(
        server.get("/departments", Some(&token)).await.status(),
        StatusCode::UNAUTHORIZED
    );
    let named = server.login_token(VISITOR_USER, VISITOR_PASSWORD).await;
    assert_eq!(
        server.get("/departments", Some(&named)).await.status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn last_admin_and_env_accounts_are_protected() {
    let server = start_release(true).await;
    let admin = server.login_token(ADMIN_USER, ADMIN_PASSWORD).await;
    let path = format!("/users/{ADMIN_USER}");
    for body in [
        json!({"disabled":true}),
        json!({"role":"guest"}),
        json!({"admin":false}),
    ] {
        let response = request(&server, Method::PATCH, &path, Some(&admin), &body).await;
        assert_eq!(response.status(), StatusCode::CONFLICT);
    }
    for (method, path, body) in [
        (
            Method::PATCH,
            format!("/users/{STAFF_USER}"),
            json!({"display_name":"Rejected"}),
        ),
        (
            Method::POST,
            format!("/users/{STAFF_USER}/password"),
            json!({"password":"replacement-password"}),
        ),
    ] {
        assert_eq!(
            request(&server, method, &path, Some(&admin), &body)
                .await
                .status(),
            StatusCode::FORBIDDEN
        );
    }
    let staff = server.staff_token().await;
    for (method, path, body) in [
        (Method::PATCH, "/me", json!({"display_name":"Rejected"})),
        (
            Method::PUT,
            "/me/password",
            json!({"current":"irrelevant","new":"replacement-password"}),
        ),
    ] {
        assert_eq!(
            request(&server, method, path, Some(&staff), &body)
                .await
                .status(),
            StatusCode::FORBIDDEN
        );
    }
    let users: Vec<UserSummary> = json(server.get("/users", Some(&admin)).await).await;
    assert!(
        users
            .iter()
            .any(|user| user.admin && !user.disabled && user.username == ADMIN_USER)
    );
    assert!(
        users
            .iter()
            .any(|user| user.managed_by_env && user.username == STAFF_USER)
    );
}

#[tokio::test]
async fn change_reset_and_disable_revoke_old_tokens_and_persist() {
    let server = start_release(true).await;
    let admin = server.login_token(ADMIN_USER, ADMIN_PASSWORD).await;
    let before = server.login_token(EDITOR_USER, EDITOR_PASSWORD).await;
    let response = request(
        &server,
        Method::PUT,
        "/me/password",
        Some(&before),
        &json!({
            "current":EDITOR_PASSWORD, "new":"changed-password"
        }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let changed = json::<LoginResponse>(response).await.token;
    assert_eq!(
        server.get("/auth/me", Some(&before)).await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        server.get("/auth/me", Some(&changed)).await.status(),
        StatusCode::OK
    );
    assert_eq!(
        server.login(EDITOR_USER, EDITOR_PASSWORD).await.status(),
        StatusCode::UNAUTHORIZED
    );

    let path = format!("/users/{EDITOR_USER}");
    assert_eq!(
        request(
            &server,
            Method::POST,
            &format!("{path}/password"),
            Some(&admin),
            &json!({"password":"resetted-password"})
        )
        .await
        .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        server.get("/auth/me", Some(&changed)).await.status(),
        StatusCode::UNAUTHORIZED
    );
    let reset = server.login_token(EDITOR_USER, "resetted-password").await;
    assert_eq!(
        request(
            &server,
            Method::PATCH,
            &path,
            Some(&admin),
            &json!({"disabled":true})
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        server.get("/auth/me", Some(&reset)).await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        server
            .login(EDITOR_USER, "resetted-password")
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        request(
            &server,
            Method::PATCH,
            &path,
            Some(&admin),
            &json!({"disabled":false,"display_name":"Enabled Editor"})
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        server.get("/auth/me", Some(&reset)).await.status(),
        StatusCode::UNAUTHORIZED
    );
    let new = server.login_token(EDITOR_USER, "resetted-password").await;
    let info: SessionInfo = json(server.get("/auth/me", Some(&new)).await).await;
    assert_eq!(info.display_name, "Enabled Editor");
    let records = server::users::read_records(&server.dir.path().join("users.json")).unwrap();
    assert_eq!(records.len(), 2);
    let record = records
        .iter()
        .find(|record| record.username == EDITOR_USER)
        .unwrap();
    assert_eq!(record.session_epoch, 3);
    assert!(!record.disabled);
    assert!(record.password_hash.starts_with("$argon2id$"));
}

#[tokio::test]
async fn document_revision_slug_and_route_limits() {
    let server = start_release(true).await;
    let staff = server.staff_token().await;
    let doc = create(
        &server,
        &staff,
        "Higieniza\u{e7}\u{e3}o 2026",
        &"x".repeat(20_000),
    )
    .await;
    assert_eq!(doc.meta.id, "higienizacao-2026");
    assert_eq!(doc.revision.len(), 64);
    let path = format!("/documents/{}", doc.meta.id);
    let fetched: Document = json(server.get(&path, Some(&staff)).await).await;
    assert_eq!(fetched.revision, doc.revision);
    let collision = request(
        &server,
        Method::POST,
        "/documents",
        Some(&staff),
        &draft("Higienizacao 2026", "other"),
    )
    .await;
    assert_eq!(collision.status(), StatusCode::CONFLICT);

    let documents = server.dir.path().join("documents");
    let legacy = documents.join("another-file.md");
    fs::rename(documents.join("higienizacao-2026.md"), &legacy).unwrap();
    let original = fs::read_to_string(&legacy).unwrap();
    fs::write(&legacy, format!("{original}\nManual edit")).unwrap();
    let stale = edit(&doc, "Stale update");
    assert_eq!(
        request(&server, Method::PUT, &path, Some(&staff), &stale)
            .await
            .status(),
        StatusCode::CONFLICT
    );
    assert!(
        fs::read_to_string(&legacy)
            .unwrap()
            .ends_with("Manual edit")
    );
    assert_eq!(
        request(
            &server,
            Method::POST,
            "/admin/reload",
            Some(&staff),
            &Value::Null
        )
        .await
        .status(),
        StatusCode::NO_CONTENT
    );
    let fetched: Document = json(server.get(&path, Some(&staff)).await).await;
    let body = edit(&fetched, &"z".repeat(MAX_DOCUMENT_REQUEST_BYTES - 1024));
    let updated = request(&server, Method::PUT, &path, Some(&staff), &body).await;
    assert_eq!(updated.status(), StatusCode::OK);
    let updated: Document = json(updated).await;
    assert_ne!(updated.revision, doc.revision);
    assert_eq!(updated.body.len(), MAX_DOCUMENT_REQUEST_BYTES - 1024);
    assert!(legacy.is_file());
    assert!(!documents.join("higienizacao-2026.md").exists());
    let oversized = edit(&updated, &"z".repeat(MAX_DOCUMENT_REQUEST_BYTES));
    assert_eq!(
        request(&server, Method::PUT, &path, Some(&staff), &oversized)
            .await
            .status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
    assert_eq!(
        server.login(STAFF_USER, &"x".repeat(17_000)).await.status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
    assert_eq!(
        create(&server, &staff, "COM3", "reserved name")
            .await
            .meta
            .id,
        "doc-com3"
    );
}

#[tokio::test]
async fn failed_reload_keeps_previous_snapshot_and_reports_filename() {
    let server = start_release(true).await;
    let staff = server.staff_token().await;
    let doc = create(&server, &staff, "Reload check", "Original text").await;
    let broken = server.dir.path().join("documents/broken-file.md");
    fs::write(&broken, "Malformed front matter").unwrap();
    let response = request(
        &server,
        Method::POST,
        "/admin/reload",
        Some(&staff),
        &Value::Null,
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let error: ApiError = json(response).await;
    assert!(error.message.contains("broken-file.md"));
    let path = format!("/documents/{}", doc.meta.id);
    let current: Document = json(server.get(&path, Some(&staff)).await).await;
    assert_eq!(current, doc);
    assert_eq!(
        request(
            &server,
            Method::PUT,
            &path,
            Some(&staff),
            &edit(&doc, "Blocked change")
        )
        .await
        .status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert!(
        fs::read_to_string(server.dir.path().join("documents/reload-check.md"))
            .unwrap()
            .ends_with("Original text")
    );
}

#[tokio::test]
async fn concurrent_writes_with_one_revision_cannot_both_commit() {
    let server = start_release(true).await;
    let staff = server.staff_token().await;
    let doc = create(&server, &staff, "Concurrent change", "Original").await;
    let path = format!("/documents/{}", doc.meta.id);
    let left = edit(&doc, "Left");
    let right = edit(&doc, "Right");
    let (first, second) = tokio::join!(
        request(&server, Method::PUT, &path, Some(&staff), &left),
        request(&server, Method::PUT, &path, Some(&staff), &right)
    );
    let statuses = [first.status(), second.status()];
    assert!(statuses.contains(&StatusCode::OK));
    assert!(statuses.contains(&StatusCode::CONFLICT));
}

#[tokio::test]
async fn admin_cannot_reset_own_password_through_account_route() {
    let server = start_release(true).await;
    let admin = server.login_token(ADMIN_USER, ADMIN_PASSWORD).await;
    let response = request(
        &server,
        Method::POST,
        &format!("/users/{ADMIN_USER}/password"),
        Some(&admin),
        &json!({"password":"replacement-password"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        server.get("/auth/me", Some(&admin)).await.status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn blank_department_filter_lists_everything() {
    let server = start_release(true).await;
    let staff = server.staff_token().await;
    let all: Vec<DocumentListItem> = json(server.get("/documents", Some(&staff)).await).await;
    let blank: Vec<DocumentListItem> =
        json(server.get("/documents?department=", Some(&staff)).await).await;
    assert!(!all.is_empty());
    assert_eq!(all.len(), blank.len());
}
