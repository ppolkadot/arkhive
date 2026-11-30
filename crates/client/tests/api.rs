use std::fs;
use std::path::{Path, PathBuf};

use certgen::{generate_ca, issue_server_cert};
use client::i18n::Key;
use client::net::{Api, NetError};
use server::config::{EnvUser, Secrets, ServerConfig};
use shared::{ErrorCode, Role};
use tokio::sync::oneshot;
use zeroize::Zeroizing;

const STAFF: &str = "staff";
const PASSWORD: &str = "fixture-staff-password";

struct Fixture {
    dir: tempfile::TempDir,
    url: String,
    ca: PathBuf,
    _stop: oneshot::Sender<()>,
}

impl Fixture {
    async fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let ca = generate_ca().unwrap();
        let leaf = issue_server_cert(&ca.cert, &ca.key, &[]).unwrap();
        let ca_path = root.join("ca.pem");
        let cert_path = root.join("server.pem");
        let key_path = root.join("server.key");
        let users_path = root.join("users.json");
        let documents_dir = root.join("documents");
        fs::write(&ca_path, ca.cert).unwrap();
        fs::write(&cert_path, leaf.chain).unwrap();
        fs::write(&key_path, leaf.key).unwrap();
        fs::write(&users_path, "[]").unwrap();
        fs::create_dir(&documents_dir).unwrap();
        for (id, title, access, updated) in [
            ("welcome", "Archive Welcome", "public", "2026-09-14"),
            ("runbook", "Archive Runbook", "internal", "2026-09-15"),
        ] {
            let meta = serde_json::json!({
                "id": id,
                "title": title,
                "department": "Operations",
                "tags": [],
                "access": access,
                "updated": updated,
            });
            fs::write(
                documents_dir.join(format!("{id}.md")),
                format!("---\n{meta}\n---\n# {title}\n\nArchive reference.\n"),
            )
            .unwrap();
        }
        let config = ServerConfig {
            host: "127.0.0.1".into(),
            port: 0,
            cert_path,
            key_path,
            documents_dir,
            users_path,
            token_ttl_minutes: 60,
            login_attempts_per_minute: 100,
            allow_guest: true,
        };
        let secrets = Secrets {
            token_secret: Zeroizing::new(vec![42; 32]),
            env_users: vec![EnvUser {
                username: STAFF.into(),
                password: Zeroizing::new(PASSWORD.into()),
                admin: false,
                role: Role::Staff,
                display_name: "Staff Tester".into(),
            }],
        };
        let server = server::prepare(&config, secrets).await.unwrap();
        let url = format!("https://{}", server.local_addr().unwrap());
        let (stop, stopped) = oneshot::channel();
        tokio::spawn(server.run(async {
            let _ = stopped.await;
        }));
        Self {
            dir,
            url,
            ca: ca_path,
            _stop: stop,
        }
    }

    fn api(&self) -> Api {
        Api::new(&self.url, &self.ca).unwrap()
    }
}

#[tokio::test]
async fn guest_can_search_and_open_public_documents_only() {
    let fixture = Fixture::start().await;
    let api = fixture.api();
    assert_eq!(api.health().await.unwrap().status, "ok");
    let session = api.guest().await.unwrap();
    assert_eq!(session.role, Role::Guest);
    let hits = api.search(&session.token, "archive").await.unwrap().hits;
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].meta.id, "welcome");
    assert_eq!(api.documents(&session.token).await.unwrap().len(), 1);
    let document = api.document(&session.token, "welcome").await.unwrap();
    assert!(document.body.contains("Archive reference."));
    assert_eq!(
        api.document(&session.token, "runbook").await.unwrap_err(),
        NetError::Api(ErrorCode::NotFound)
    );
}

#[tokio::test]
async fn staff_search_and_list_include_internal_documents() {
    let fixture = Fixture::start().await;
    let api = fixture.api();
    let session = api.login(STAFF, PASSWORD).await.unwrap();
    assert_eq!(api.me(&session.token).await.unwrap().role, Role::Staff);
    let results = api.search(&session.token, "archive").await.unwrap();
    assert!(results.hits.iter().any(|hit| hit.meta.id == "runbook"));
    assert_eq!(
        api.documents(&session.token).await.unwrap()[0].id,
        "runbook"
    );
    assert_eq!(
        api.document(&session.token, "runbook")
            .await
            .unwrap()
            .meta
            .id,
        "runbook"
    );
}

#[tokio::test]
async fn wrong_password_maps_to_invalid_credentials() {
    let fixture = Fixture::start().await;
    let error = fixture
        .api()
        .login(STAFF, "wrong password")
        .await
        .unwrap_err();
    assert_eq!(error, NetError::Api(ErrorCode::InvalidCredentials));
    assert_eq!(error.key(), Key::InvalidCredentials);
}

#[tokio::test]
async fn client_rejects_an_untrusted_server() {
    let fixture = Fixture::start().await;
    let other_ca = fixture.dir.path().join("other-ca.pem");
    fs::write(&other_ca, generate_ca().unwrap().cert).unwrap();
    let api = Api::new(&fixture.url, &other_ca).unwrap();
    let error = api.guest().await.unwrap_err();
    assert_eq!(error, NetError::Tls);
    assert_eq!(error.key(), Key::TlsError);
}

#[test]
fn client_refuses_plain_http_before_loading_ca() {
    assert!(matches!(
        Api::new("http://localhost:8443", Path::new("unused.pem")),
        Err(NetError::HttpsRequired)
    ));
}

#[test]
fn missing_and_malformed_ca_are_distinct() {
    let dir = tempfile::tempdir().unwrap();
    let ca = dir.path().join("root.pem");
    assert!(matches!(
        Api::new("https://localhost:8443", &ca),
        Err(NetError::CaMissing)
    ));
    fs::write(&ca, "not a certificate").unwrap();
    assert!(matches!(
        Api::new("https://localhost:8443", &ca),
        Err(NetError::CaInvalid)
    ));
}

#[test]
fn client_rejects_a_leaf_certificate_as_a_ca() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("leaf.pem");
    let ca = generate_ca().unwrap();
    let leaf = issue_server_cert(&ca.cert, &ca.key, &[]).unwrap();
    fs::write(&path, leaf.cert).unwrap();
    assert!(matches!(
        Api::new("https://localhost:8443", &path),
        Err(NetError::CaInvalid)
    ));
}

#[tokio::test]
async fn refused_connection_maps_to_its_own_error() {
    let dir = tempfile::tempdir().unwrap();
    let ca = dir.path().join("ca.pem");
    fs::write(&ca, generate_ca().unwrap().cert).unwrap();
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);
    let api = Api::new(&format!("https://{addr}"), &ca).unwrap();
    let error = api.health().await.unwrap_err();
    assert_eq!(error, NetError::ConnectionRefused);
    assert_eq!(error.key(), Key::ConnectionRefused);
}

#[tokio::test]
async fn forbidden_request_leaves_the_session_usable() {
    let fixture = Fixture::start().await;
    let api = fixture.api();
    let session = api.guest().await.unwrap();
    assert_eq!(
        api.reload(&session.token).await,
        Err(NetError::Api(ErrorCode::Forbidden))
    );
    assert_eq!(api.documents(&session.token).await.unwrap().len(), 1);
    assert_eq!(
        api.documents("invalid-token").await.unwrap_err(),
        NetError::Api(ErrorCode::Unauthorized)
    );
}

#[tokio::test]
async fn attachment_transfers_keep_access_rules_and_existing_files_on_error() {
    let fixture = Fixture::start().await;
    let api = fixture.api();
    let staff = api.login(STAFF, PASSWORD).await.unwrap();
    let guest = api.guest().await.unwrap();
    let source = fixture.dir.path().join("Relação.TXT");
    let destination = fixture.dir.path().join("saved.txt");
    fs::write(&source, "Receiving checklist").unwrap();
    fs::write(&destination, "Previous contents").unwrap();

    let ready = api.upload(&staff.token, "welcome", &source).await.unwrap();
    assert_eq!(ready.name, "relacao.txt");
    assert_eq!(ready.size, 19);
    assert_eq!(
        api.attachments(&guest.token, "welcome").await.unwrap(),
        vec![ready.clone()]
    );
    assert_eq!(
        api.upload(&guest.token, "welcome", &source)
            .await
            .unwrap_err(),
        NetError::Api(ErrorCode::Forbidden)
    );

    assert_eq!(
        api.download(&guest.token, "welcome", "missing.txt", &destination)
            .await,
        Err(NetError::Api(ErrorCode::NotFound))
    );
    assert_eq!(
        fs::read_to_string(&destination).unwrap(),
        "Previous contents"
    );
    api.download(&guest.token, "welcome", &ready.name, &destination)
        .await
        .unwrap();
    assert_eq!(
        fs::read_to_string(&destination).unwrap(),
        "Receiving checklist"
    );

    assert_eq!(
        api.delete_attachment(&guest.token, "welcome", &ready.name)
            .await,
        Err(NetError::Api(ErrorCode::Forbidden))
    );
    api.delete_attachment(&staff.token, "welcome", &ready.name)
        .await
        .unwrap();
    assert!(
        api.attachments(&guest.token, "welcome")
            .await
            .unwrap()
            .is_empty()
    );
}
