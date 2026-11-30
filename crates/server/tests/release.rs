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

async fn upload(
    server: &TestServer,
    path: &str,
    token: Option<&str>,
    parts: &[(&str, &[u8])],
) -> Response {
    let boundary = "arkhive-test-file-boundary";
    let mut body = Vec::new();
    for (name, bytes) in parts {
        body.extend_from_slice(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\n\r\n")
                .as_bytes(),
        );
        body.extend_from_slice(bytes);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    let mut request = server
        .client
        .post(server.url(path))
        .header(
            "content-type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(body);
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    request.send().await.unwrap()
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
async fn role_matrix() {
    let server = common::start_with_accounts(
        vec![
            common::record(VISITOR_USER, VISITOR_PASSWORD, Role::Guest, false),
            common::record(EDITOR_USER, EDITOR_PASSWORD, Role::Staff, false),
            common::record(ADMIN_USER, ADMIN_PASSWORD, Role::Staff, true),
            common::record("target", "target-password", Role::Guest, false),
        ],
        "",
    )
    .await;
    let guest = server.guest_token().await;
    let visitor = server.login_token(VISITOR_USER, VISITOR_PASSWORD).await;
    let editor = server.login_token(EDITOR_USER, EDITOR_PASSWORD).await;
    let operator = server.login_token(ADMIN_USER, ADMIN_PASSWORD).await;
    let roles = [
        ("anonymous", None),
        ("guest", Some(guest.as_str())),
        ("visitor", Some(visitor.as_str())),
        ("editor", Some(editor.as_str())),
        ("operator", Some(operator.as_str())),
    ];
    let document = "/documents/password-policy";
    let files = "/documents/vpn-guide/files";
    let files_dir = server.dir.path().join("documents/files/vpn-guide");
    fs::create_dir_all(&files_dir).unwrap();
    for name in [
        "matrix.txt",
        "anonymous.txt",
        "guest.txt",
        "visitor.txt",
        "editor.txt",
        "operator.txt",
    ] {
        fs::write(files_dir.join(name), "Guide").unwrap();
    }
    let rows = [
        (
            Method::GET,
            "/departments",
            Value::Null,
            [401, 200, 200, 200, 200],
        ),
        (
            Method::POST,
            "/admin/reload",
            Value::Null,
            [401, 403, 403, 204, 204],
        ),
        (
            Method::GET,
            "/users",
            Value::Null,
            [401, 403, 403, 403, 200],
        ),
        (
            Method::POST,
            "/users",
            json!({"username":"new-user","display_name":"New User","role":"guest","password":"initial-password"}),
            [401, 403, 403, 403, 201],
        ),
        (
            Method::PATCH,
            "/users/target",
            json!({"display_name":"Updated User"}),
            [401, 403, 403, 403, 200],
        ),
        (
            Method::POST,
            "/users/target/password",
            json!({"password":"reset-password"}),
            [401, 403, 403, 403, 204],
        ),
        (
            Method::PATCH,
            "/me",
            json!({"display_name":"New Name"}),
            [401, 403, 200, 200, 200],
        ),
        (
            Method::PUT,
            "/me/password",
            json!({"current":"unused","new":"short"}),
            [401, 403, 400, 400, 400],
        ),
        (
            Method::POST,
            "/documents",
            draft("Matrix document", "First version"),
            [401, 403, 403, 201, 201],
        ),
        (
            Method::PUT,
            document,
            draft("Matrix update", "Second version"),
            [401, 403, 403, 200, 200],
        ),
        (Method::GET, files, Value::Null, [401, 200, 200, 200, 200]),
        (Method::POST, files, Value::Null, [401, 403, 403, 201, 201]),
        (
            Method::GET,
            "/documents/vpn-guide/files/matrix.txt",
            Value::Null,
            [401, 200, 200, 200, 200],
        ),
        (
            Method::DELETE,
            files,
            Value::Null,
            [401, 403, 403, 204, 204],
        ),
    ];
    for (method, path, body, statuses) in rows {
        for ((role, token), status) in roles.into_iter().zip(statuses) {
            let mut body = body.clone();
            if method == Method::POST && path == "/documents" {
                body["title"] = json!(format!("Matrix document {role}"));
            }
            if method == Method::PUT && path == document {
                let current: Document = json(server.get(path, Some(&editor)).await).await;
                body["revision"] = json!(current.revision);
            }
            let response = match (&method, path) {
                (&Method::POST, path) if path == files => {
                    upload(&server, path, token, &[("matrix.txt", b"Guide")]).await
                }
                (&Method::DELETE, path) if path == files => {
                    request(
                        &server,
                        Method::DELETE,
                        &format!("{path}/{role}.txt"),
                        token,
                        &body,
                    )
                    .await
                }
                _ => request(&server, method.clone(), path, token, &body).await,
            };
            assert_eq!(response.status().as_u16(), status, "{role} {method} {path}");
        }
    }
}

#[tokio::test]
async fn bundled_password_flag_is_admin_only_and_clears_after_reset() {
    let bundled = "Arkhive@Staff2026";
    let server = common::start_with_accounts(
        vec![
            common::record(STAFF_USER, bundled, Role::Staff, false),
            common::record(ADMIN_USER, ADMIN_PASSWORD, Role::Staff, true),
        ],
        "",
    )
    .await;
    let staff = server.login_token(STAFF_USER, bundled).await;
    let operator = server.login_token(ADMIN_USER, ADMIN_PASSWORD).await;
    let info: SessionInfo = json(server.get("/auth/me", Some(&staff)).await).await;
    assert!(!info.default_password);
    assert_eq!(
        request(
            &server,
            Method::PATCH,
            "/users/staff",
            Some(&operator),
            &json!({"admin":true})
        )
        .await
        .status(),
        200
    );
    let info: SessionInfo = json(server.get("/auth/me", Some(&staff)).await).await;
    assert!(info.default_password);
    assert_eq!(
        request(
            &server,
            Method::POST,
            "/users/staff/password",
            Some(&operator),
            &json!({"password":"rotated-staff-password"})
        )
        .await
        .status(),
        204
    );
    let staff = server
        .login_token(STAFF_USER, "rotated-staff-password")
        .await;
    let info: SessionInfo = json(server.get("/auth/me", Some(&staff)).await).await;
    assert!(!info.default_password);
}

#[tokio::test]
async fn environment_admin_manages_file_accounts() {
    let accounts = format!("{ADMIN_USER}:{ADMIN_PASSWORD}:admin:Operator");
    let server = common::start_with_accounts(vec![], &accounts).await;
    let operator = server.login_token(ADMIN_USER, ADMIN_PASSWORD).await;
    for (method, path, body, status) in [
        (
            Method::POST,
            "/users",
            json!({"username":"receiver","display_name":"Receiver","role":"guest","password":"receiver-password"}),
            201,
        ),
        (
            Method::PATCH,
            "/users/receiver",
            json!({"display_name":"Receiving Clerk"}),
            200,
        ),
        (
            Method::POST,
            "/users/receiver/password",
            json!({"password":"updated-receiver-password"}),
            204,
        ),
        (
            Method::PATCH,
            "/users/operator",
            json!({"display_name":"Changed"}),
            403,
        ),
    ] {
        assert_eq!(
            request(&server, method, path, Some(&operator), &body)
                .await
                .status(),
            status
        );
    }
    let receiver = server
        .login_token("receiver", "updated-receiver-password")
        .await;
    let info: SessionInfo = json(server.get("/auth/me", Some(&receiver)).await).await;
    assert_eq!(info.display_name, "Receiving Clerk");
    assert_eq!(
        request(
            &server,
            Method::PATCH,
            "/users/receiver",
            Some(&operator),
            &json!({"disabled":true})
        )
        .await
        .status(),
        200
    );
    assert_eq!(
        server
            .login("receiver", "updated-receiver-password")
            .await
            .status(),
        401
    );
    assert_eq!(server.get("/auth/me", Some(&receiver)).await.status(), 401);
}

#[tokio::test]
async fn oversized_account_patches_leave_display_name_unchanged() {
    let server = start_release(true).await;
    let editor = server.login_token(EDITOR_USER, EDITOR_PASSWORD).await;
    let operator = server.login_token(ADMIN_USER, ADMIN_PASSWORD).await;
    let body = json!({"display_name":"x".repeat(17 * 1024)});
    for (path, token) in [("/users/editor", &operator), ("/me", &editor)] {
        assert_eq!(
            request(&server, Method::PATCH, path, Some(token), &body)
                .await
                .status(),
            413
        );
    }
    let info: SessionInfo = json(server.get("/auth/me", Some(&editor)).await).await;
    assert_eq!(info.display_name, EDITOR_USER);
    let records = server::users::read_records(&server.dir.path().join("users.json")).unwrap();
    assert_eq!(
        records
            .iter()
            .find(|record| record.username == EDITOR_USER)
            .unwrap()
            .display_name,
        EDITOR_USER
    );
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

#[tokio::test]
async fn review_dates_distinguish_missing_null_and_invalid() {
    let server = start_release(true).await;
    let staff = server.staff_token().await;
    let mut body = draft("Review schedule", "First version");
    body["review_due"] = json!("2028-02-29");
    let response = request(&server, Method::POST, "/documents", Some(&staff), &body).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let document: Document = json(response).await;
    assert_eq!(
        serde_json::to_value(&document.meta).unwrap()["review_due"],
        "2028-02-29"
    );

    let path = "/documents/review-schedule";
    let update = edit(&document, "Updated version");
    let response = request(&server, Method::PUT, path, Some(&staff), &update).await;
    assert_eq!(response.status(), StatusCode::OK);
    let document: Document = json(response).await;
    assert_eq!(
        serde_json::to_value(&document.meta).unwrap()["review_due"],
        "2028-02-29"
    );

    let mut update = edit(&document, "Clear review date");
    for invalid in ["2028-2-29", "02028-02-29", "2027-02-29"] {
        update["review_due"] = json!(invalid);
        assert_eq!(
            request(&server, Method::PUT, path, Some(&staff), &update)
                .await
                .status(),
            StatusCode::BAD_REQUEST
        );
    }
    update["review_due"] = Value::Null;
    let response = request(&server, Method::PUT, path, Some(&staff), &update).await;
    assert_eq!(response.status(), StatusCode::OK);
    let document: Document = json(response).await;
    assert!(
        serde_json::to_value(&document.meta)
            .unwrap()
            .get("review_due")
            .is_none()
    );
    let saved = fs::read_to_string(server.dir.path().join("documents/review-schedule.md")).unwrap();
    assert!(!saved.contains("review_due"));
}

#[tokio::test]
async fn attachment_upload_validates_types_parts_and_limits() {
    let server = start_release(true).await;
    let staff = server.staff_token().await;
    let path = "/documents/password-policy/files";
    let tests = [
        (
            "Checklist.TXT",
            b"Operating instructions".as_slice(),
            "checklist.txt",
        ),
        ("Records.CSV", b"key,value\r\n1,2", "records.csv"),
        ("Diagram.PNG", b"\x89PNG\r\n\x1a\nbody", "diagram.png"),
        ("Room.JPG", b"\xff\xd8\xffbody", "room.jpg"),
        ("Shelf.JPEG", b"\xff\xd8\xffbody", "shelf.jpeg"),
        ("Relação.PDF", b"%PDF-1.7\nbody", "relacao.pdf"),
    ];
    for (input, bytes, name) in tests {
        let response = upload(&server, path, Some(&staff), &[(input, bytes)]).await;
        assert_eq!(response.status(), 201, "{input}");
        let wire: Value = json(response).await;
        assert_eq!(wire, json!({"name":name,"size":bytes.len()}));
    }
    for (name, bytes) in [
        ("mismatch.pdf", b"plain text".as_slice()),
        ("office.docx", b"PK\x03\x04"),
        ("disguised.txt", b"PK\x03\x04"),
        ("unknown.bin", b"plain text"),
        ("nul.txt", b"null\0"),
        ("encoding.csv", b"\xff"),
    ] {
        let response = upload(&server, path, Some(&staff), &[(name, bytes)]).await;
        assert_eq!(response.status(), 400, "{name}");
        let error: ApiError = json(response).await;
        assert_eq!(
            serde_json::to_value(error.code).unwrap(),
            "unsupported_attachment_type"
        );
    }
    for parts in [
        &[][..],
        &[("first.txt", b"first".as_slice()), ("extra.txt", b"extra")][..],
    ] {
        assert_eq!(
            upload(&server, path, Some(&staff), parts).await.status(),
            400
        );
    }
    let oversized = vec![b'x'; 10 * 1024 * 1024 + 1];
    let response = upload(
        &server,
        path,
        Some(&staff),
        &[("oversized.txt", &oversized)],
    )
    .await;
    assert_eq!(response.status(), 413);
    let error: ApiError = json(response).await;
    assert_eq!(
        serde_json::to_value(error.code).unwrap(),
        "payload_too_large"
    );
    let oversized_body = vec![b'x'; 11 * 1024 * 1024];
    assert_eq!(
        upload(
            &server,
            path,
            Some(&staff),
            &[("oversized-body.txt", &oversized_body)]
        )
        .await
        .status(),
        413
    );
    let list: Vec<Value> = json(server.get(path, Some(&staff)).await).await;
    assert_eq!(list.len(), 6);
    assert_eq!(
        fs::read_dir(server.dir.path().join("documents/files/password-policy"))
            .unwrap()
            .count(),
        6
    );
    let exact_limit = &oversized[..oversized.len() - 1];
    assert_eq!(
        upload(&server, path, Some(&staff), &[("exact.txt", exact_limit)])
            .await
            .status(),
        201
    );
    for suffix in 2..=4 {
        let response = upload(
            &server,
            path,
            Some(&staff),
            &[("CHECKLIST.txt", b"Another")],
        )
        .await;
        assert_eq!(response.status(), 201);
        assert_eq!(
            json::<Value>(response).await["name"],
            format!("checklist-{suffix}.txt")
        );
    }
    let response = upload(&server, path, Some(&staff), &[("limit.txt", b"Extra")]).await;
    assert_eq!(response.status(), 400);
    let error: ApiError = json(response).await;
    assert_eq!(
        serde_json::to_value(error.code).unwrap(),
        "attachment_limit_reached"
    );
    for path in [
        "/documents/missing/files",
        "/documents/bad%2Fid/files",
        "/documents/%2E%2E/files",
    ] {
        assert_eq!(
            upload(&server, path, Some(&staff), &[("file.txt", b"file")])
                .await
                .status(),
            404
        );
    }
}

#[tokio::test]
async fn attachment_read_requires_parent_access_and_an_exact_name() {
    let server = start_release(true).await;
    let staff = server.staff_token().await;
    let guest = server.guest_token().await;
    for id in ["password-policy", "salary-bands"] {
        let path = format!("/documents/{id}/files");
        assert_eq!(
            upload(
                &server,
                &path,
                Some(&staff),
                &[("checklist.txt", b"Check labels")]
            )
            .await
            .status(),
            201
        );
    }

    let file = "/documents/password-policy/files/checklist.txt";
    let response = server.get(file, Some(&guest)).await;
    assert_eq!(response.status(), 200);
    let headers = response.headers();
    assert_eq!(
        headers["content-disposition"],
        "attachment; filename=\"checklist.txt\""
    );
    assert_eq!(headers["content-type"], "application/octet-stream");
    assert_eq!(headers["content-length"], "12");
    assert_eq!(headers["cache-control"], "no-store");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert_eq!(response.bytes().await.unwrap(), b"Check labels".as_slice());
    assert_eq!(server.get(file, None).await.status(), 401);

    let missing = server
        .get("/documents/missing/files/checklist.txt", Some(&guest))
        .await;
    assert_eq!(missing.status(), 404);
    let body = missing.bytes().await.unwrap();
    for path in [
        "/documents/salary-bands/files/checklist.txt",
        "/documents/password-policy/files/absent.txt",
        "/documents/password-policy/files/CHECKLIST.TXT",
        "/documents/password-policy/files/%2E%2E%2Fchecklist.txt",
        "/documents/password-policy/files/checklist.txt%3Astream",
    ] {
        let response = server.get(path, Some(&guest)).await;
        assert_eq!(response.status(), 404, "{path}");
        assert_eq!(response.bytes().await.unwrap(), body);
    }
    let missing_list = server.get("/documents/missing/files", Some(&guest)).await;
    assert_eq!(missing_list.status(), 404);
    let hidden_list = server
        .get("/documents/salary-bands/files", Some(&guest))
        .await;
    assert_eq!(hidden_list.status(), 404);
    assert_eq!(
        hidden_list.bytes().await.unwrap(),
        missing_list.bytes().await.unwrap()
    );

    assert_eq!(
        request(&server, Method::DELETE, file, Some(&staff), &Value::Null)
            .await
            .status(),
        204
    );
    let list: Vec<Value> = json(
        server
            .get("/documents/password-policy/files", Some(&guest))
            .await,
    )
    .await;
    assert!(list.is_empty());
    assert_eq!(
        request(&server, Method::DELETE, file, Some(&staff), &Value::Null)
            .await
            .status(),
        404
    );
    assert_eq!(
        request(
            &server,
            Method::DELETE,
            "/documents/missing/files/checklist.txt",
            Some(&staff),
            &Value::Null
        )
        .await
        .status(),
        404
    );
}
