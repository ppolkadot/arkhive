#![allow(dead_code)]

use std::fs;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Once;
use std::time::Duration;

use certgen::{generate_ca, issue_server_cert};
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use reqwest::{Certificate, Client, Response};
use serde::de::DeserializeOwned;
use server::auth::{AUDIENCE, Claims, ISSUER};
use server::config::{EnvUser, Secrets, ServerConfig};
use server::users::{UserRecord, hash_password};
use shared::{LoginResponse, Role};
use tempfile::TempDir;
use tokio::sync::oneshot;
use zeroize::Zeroizing;

pub const TOKEN_SECRET: [u8; 32] = [42; 32];
pub const STAFF_USER: &str = "staff";
pub const STAFF_PASSWORD: &str = "Staff-Passw0rd!";
pub const VISITOR_USER: &str = "visitor";
pub const VISITOR_PASSWORD: &str = "Visitor-Passw0rd!";
pub const ADMIN_USER: &str = "operator";
pub const ADMIN_PASSWORD: &str = "Operator-Passw0rd!";
pub const EDITOR_USER: &str = "editor";
pub const EDITOR_PASSWORD: &str = "Editor-Passw0rd!";
pub const SECRET_WORD: &str = "zephyrcanary";

pub struct Options {
    pub login_attempts: u32,
    pub staff_enabled: bool,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            login_attempts: 1000,
            staff_enabled: true,
        }
    }
}

pub struct TestServer {
    pub address: SocketAddr,
    pub base: String,
    pub client: Client,
    pub ca_pem: String,
    pub dir: TempDir,
    stop: Option<oneshot::Sender<()>>,
}

impl Drop for TestServer {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
}

pub async fn start() -> TestServer {
    start_with(Options::default()).await
}

pub async fn start_with(options: Options) -> TestServer {
    start_configured(options, true, vec![], None).await
}

pub async fn start_release(allow_guest: bool) -> TestServer {
    let records = vec![
        record(ADMIN_USER, ADMIN_PASSWORD, Role::Staff, true),
        record(EDITOR_USER, EDITOR_PASSWORD, Role::Staff, false),
    ];
    start_configured(Options::default(), allow_guest, records, None).await
}

pub fn record(username: &str, password: &str, role: Role, admin: bool) -> UserRecord {
    UserRecord {
        username: username.to_owned(),
        display_name: username.to_owned(),
        role,
        admin,
        disabled: false,
        session_epoch: 0,
        password_hash: hash_password(password).unwrap(),
    }
}

pub async fn start_with_accounts(records: Vec<UserRecord>, env_accounts: &str) -> TestServer {
    start_configured(Options::default(), true, records, Some(env_accounts)).await
}

async fn start_configured(
    options: Options,
    allow_guest: bool,
    records: Vec<UserRecord>,
    env_accounts: Option<&str>,
) -> TestServer {
    install_crypto_provider();
    let dir = tempfile::tempdir().unwrap();
    let ca = generate_ca().unwrap();
    let leaf = issue_server_cert(&ca.cert, &ca.key, &[]).unwrap();
    let cert_path = dir.path().join("server.pem");
    let key_path = dir.path().join("server.key");
    fs::write(&cert_path, &leaf.chain).unwrap();
    fs::write(&key_path, &leaf.key).unwrap();

    let documents_dir = dir.path().join("documents");
    fs::create_dir(&documents_dir).unwrap();
    write_documents(&documents_dir);

    let users_path = dir.path().join("users.json");
    fs::write(&users_path, serde_json::to_vec(&records).unwrap()).unwrap();

    let config = ServerConfig {
        host: "127.0.0.1".to_owned(),
        port: 0,
        cert_path,
        key_path,
        documents_dir,
        users_path,
        token_ttl_minutes: 60,
        login_attempts_per_minute: options.login_attempts,
        allow_guest,
    };
    let mut env_users = vec![env_user(
        VISITOR_USER,
        VISITOR_PASSWORD,
        Role::Guest,
        "Visitor Tester",
    )];
    if options.staff_enabled {
        env_users.push(env_user(
            STAFF_USER,
            STAFF_PASSWORD,
            Role::Staff,
            "Staff Tester",
        ));
    }
    let secrets = Secrets {
        token_secret: Zeroizing::new(TOKEN_SECRET.to_vec()),
        env_users,
    };

    let secrets = if let Some(accounts) = env_accounts {
        let encoded = hex::encode(TOKEN_SECRET);
        Secrets::parse(Some(&encoded), Some(accounts)).unwrap()
    } else {
        secrets
    };
    let running = server::prepare(&config, secrets).await.unwrap();
    let address = running.local_addr().unwrap();
    let (stop, stopped) = oneshot::channel::<()>();
    tokio::spawn(running.run(async move {
        let _ = stopped.await;
    }));

    TestServer {
        address,
        base: format!("https://{address}"),
        client: client_trusting(&ca.cert),
        ca_pem: ca.cert,
        dir,
        stop: Some(stop),
    }
}

pub fn install_crypto_provider() {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

pub fn client_trusting(ca_pem: &str) -> Client {
    Client::builder()
        .tls_certs_only([Certificate::from_pem(ca_pem.as_bytes()).unwrap()])
        .https_only(true)
        .timeout(Duration::from_secs(20))
        .build()
        .unwrap()
}

fn env_user(username: &str, password: &str, role: Role, display_name: &str) -> EnvUser {
    EnvUser {
        username: username.to_owned(),
        password: Zeroizing::new(password.to_owned()),
        admin: false,
        role,
        display_name: display_name.to_owned(),
    }
}

impl TestServer {
    pub fn url(&self, path: &str) -> String {
        format!("{}/api/v1{path}", self.base)
    }

    pub async fn get(&self, path: &str, token: Option<&str>) -> Response {
        let mut request = self.client.get(self.url(path));
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        request.send().await.unwrap()
    }

    pub async fn post_json(&self, path: &str, body: &serde_json::Value) -> Response {
        self.client
            .post(self.url(path))
            .json(body)
            .send()
            .await
            .unwrap()
    }

    pub async fn login(&self, username: &str, password: &str) -> Response {
        self.post_json(
            "/auth/login",
            &serde_json::json!({ "username": username, "password": password }),
        )
        .await
    }

    pub async fn login_token(&self, username: &str, password: &str) -> String {
        let response = self.login(username, password).await;
        assert_eq!(response.status(), 200);
        response.json::<LoginResponse>().await.unwrap().token
    }

    pub async fn staff_token(&self) -> String {
        self.login_token(STAFF_USER, STAFF_PASSWORD).await
    }

    pub async fn guest_token(&self) -> String {
        let response = self.post_json("/auth/guest", &serde_json::json!({})).await;
        assert_eq!(response.status(), 200);
        response.json::<LoginResponse>().await.unwrap().token
    }

    pub async fn search(&self, query: &str, token: &str) -> Response {
        let request = self
            .client
            .get(self.url("/search"))
            .query(&[("q", query)])
            .bearer_auth(token);
        request.send().await.unwrap()
    }
}

pub async fn json<T: DeserializeOwned>(response: Response) -> T {
    response.json().await.unwrap()
}

pub fn forge_token(secret: &[u8], subject: &str, role: Role, expires_in_secs: i64) -> String {
    let now = chrono::Utc::now().timestamp();
    let claims = Claims {
        epoch: 0,
        sub: subject.to_owned(),
        role,
        iat: now,
        exp: now + expires_in_secs,
        iss: ISSUER.to_owned(),
        aud: AUDIENCE.to_owned(),
        jti: "forged".to_owned(),
    };
    encode(
        &Header::new(Algorithm::HS256),
        &claims,
        &EncodingKey::from_secret(secret).unwrap(),
    )
    .unwrap()
}

struct Fixture {
    id: String,
    title: &'static str,
    department: &'static str,
    tags: &'static [&'static str],
    access: &'static str,
    updated: &'static str,
    body: String,
}

fn write_documents(dir: &Path) {
    let mut fixtures = vec![
        Fixture {
            id: "politica-ferias".into(),
            title: "Pol\u{ed}tica de F\u{e9}rias",
            department: "People",
            tags: &["ferias", "rh"],
            access: "public",
            updated: "2026-02-10",
            body: "# Pol\u{ed}tica de F\u{e9}rias\n\nOs colaboradores t\u{ea}m direito a 22 dias \u{fa}teis de f\u{e9}rias por ano.\n"
                .to_owned(),
        },
        Fixture {
            id: "password-policy".into(),
            title: "Password Policy",
            department: "Security",
            tags: &["security", "credentials"],
            access: "public",
            updated: "2026-03-01",
            body: "Passwords must contain at least 14 characters and be rotated yearly.\nUse a password manager.\n"
                .to_owned(),
        },
        Fixture {
            id: "vpn-guide".into(),
            title: "VPN Setup Guide",
            department: "IT",
            tags: &["network"],
            access: "public",
            updated: "2026-01-15",
            body: "Install the client, sign in and approve the device.\nNever reuse your password from other services.\n"
                .to_owned(),
        },
        Fixture {
            id: "expense-claims".into(),
            title: "Expense Claims",
            department: "Finance",
            tags: &["expenses"],
            access: "public",
            updated: "2025-12-01",
            body: format!(
                "# Expense Claims\n\n**Submit** every receipt within thirty days.\n\n{}Your reimbursement arrives with the next payroll run.\n\n{}",
                "Keep digital copies of all documents for the audit trail. ".repeat(6),
                "Questions go to the finance desk. ".repeat(6),
            ),
        },
        Fixture {
            id: "salary-bands".into(),
            title: "Salary Bands",
            department: "Finance",
            tags: &["compensation"],
            access: "internal",
            updated: "2026-03-20",
            body: "Band tables are reviewed every January.\n".to_owned(),
        },
        Fixture {
            id: "incident-runbook".into(),
            title: "Zephyrcanary Escalation Runbook",
            department: "Operations",
            tags: &["zephyrcanary", "oncall"],
            access: "internal",
            updated: "2026-03-25",
            body: "Page the zephyrcanary rotation when a severity one incident starts.\n".to_owned(),
        },
        Fixture {
            id: "holiday-a".into(),
            title: "Holiday Calendar",
            department: "People",
            tags: &[],
            access: "public",
            updated: "2026-01-01",
            body: "Dates for the year.\n".to_owned(),
        },
        Fixture {
            id: "holiday-b".into(),
            title: "Holiday Calendar",
            department: "People",
            tags: &[],
            access: "public",
            updated: "2026-01-01",
            body: "Dates for the year.\n".to_owned(),
        },
        Fixture {
            id: "holiday-old".into(),
            title: "Holiday Calendar",
            department: "People",
            tags: &[],
            access: "public",
            updated: "2025-01-01",
            body: "Dates for the year.\n".to_owned(),
        },
    ];
    for number in 0..55 {
        fixtures.push(Fixture {
            id: format!("bulk-{number:02}"),
            title: "Bulk Notes",
            department: "Archive",
            tags: &[],
            access: "public",
            updated: "2024-06-01",
            body: "Filler text.\n".to_owned(),
        });
    }

    for fixture in fixtures {
        let meta = serde_json::json!({
            "id": fixture.id,
            "title": fixture.title,
            "department": fixture.department,
            "tags": fixture.tags,
            "access": fixture.access,
            "updated": fixture.updated,
        });
        let mut text = format!("---\n{meta}\n---\n{}", fixture.body);
        if fixture.id == "politica-ferias" {
            text = format!("\u{feff}{}", text.replace('\n', "\r\n"));
        }
        fs::write(dir.join(format!("{}.md", fixture.id)), text).unwrap();
    }
}
