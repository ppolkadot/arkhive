use std::error::Error;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use pulldown_cmark::{Event as MarkdownEvent, Parser, TagEnd};
use reqwest::{Client, RequestBuilder, StatusCode, Url};
use rustls::pki_types::{CertificateDer, pem::PemObject};
use serde::de::DeserializeOwned;
use shared::api;
use shared::{
    ApiError, Document, DocumentMeta, ErrorCode, HealthResponse, LoginResponse, Role,
    SearchResponse, SessionInfo,
};
use tokio::sync::mpsc as commands;
use tokio::task::{AbortHandle, JoinSet};
use zeroize::Zeroizing;

use crate::i18n::Key;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetError {
    Api(ErrorCode),
    InvalidUrl,
    HttpsRequired,
    CaMissing,
    CaInvalid,
    Tls,
    ConnectionRefused,
    ConnectionFailed,
    Timeout,
    InvalidResponse,
    WorkerUnavailable,
}

impl NetError {
    pub fn key(self) -> Key {
        match self {
            Self::Api(code) => match code {
                ErrorCode::InvalidCredentials => Key::InvalidCredentials,
                ErrorCode::Unauthorized => Key::Unauthorized,
                ErrorCode::TokenExpired => Key::SessionExpired,
                ErrorCode::NotFound => Key::NotFound,
                ErrorCode::Forbidden => Key::Forbidden,
                ErrorCode::Conflict => Key::Conflict,
                ErrorCode::BadRequest => Key::BadRequest,
                ErrorCode::RateLimited => Key::RateLimited,
                ErrorCode::Internal => Key::ServerError,
            },
            Self::InvalidUrl => Key::InvalidUrl,
            Self::HttpsRequired => Key::HttpsRequired,
            Self::CaMissing => Key::CaMissing,
            Self::CaInvalid => Key::CaInvalid,
            Self::Tls => Key::TlsError,
            Self::ConnectionRefused => Key::ConnectionRefused,
            Self::ConnectionFailed => Key::ConnectionFailed,
            Self::Timeout => Key::Timeout,
            Self::InvalidResponse => Key::InvalidResponse,
            Self::WorkerUnavailable => Key::WorkerUnavailable,
        }
    }

    pub fn is_transport_failure(self) -> bool {
        !matches!(self, Self::Api(_) | Self::InvalidResponse)
    }

    fn ends_session(self) -> bool {
        matches!(
            self,
            Self::Api(ErrorCode::Unauthorized | ErrorCode::TokenExpired)
        )
    }
}

pub struct Api {
    client: Client,
    base: Url,
}

impl Api {
    pub fn server_url(value: &str) -> Result<Url, NetError> {
        let url = Url::parse(value.trim()).map_err(|_| NetError::InvalidUrl)?;
        if url.scheme() != "https" {
            return Err(NetError::HttpsRequired);
        }
        if url.host().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(NetError::InvalidUrl);
        }
        Ok(url)
    }

    pub fn new(server: &str, ca_path: &Path) -> Result<Self, NetError> {
        let base = Self::server_url(server)?;
        let pem = std::fs::read(ca_path).map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => NetError::CaMissing,
            _ => NetError::CaInvalid,
        })?;
        let mut certificates = CertificateDer::pem_slice_iter(&pem);
        let Some(Ok(certificate)) = certificates.next() else {
            return Err(NetError::CaInvalid);
        };
        if certificates.next().is_some() {
            return Err(NetError::CaInvalid);
        }
        let (remaining, parsed) = x509_parser::parse_x509_certificate(certificate.as_ref())
            .map_err(|_| NetError::CaInvalid)?;
        if !remaining.is_empty() || !parsed.is_ca() {
            return Err(NetError::CaInvalid);
        }
        let mut roots = rustls::RootCertStore::empty();
        roots.add(certificate).map_err(|_| NetError::CaInvalid)?;
        let mut tls = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|_| NetError::Tls)?
        .with_root_certificates(roots)
        .with_no_client_auth();
        tls.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
        let client = Client::builder()
            .use_preconfigured_tls(tls)
            .https_only(true)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(10))
            .build()
            .map_err(|_| NetError::Tls)?;
        Ok(Self { client, base })
    }

    fn url(&self, endpoint: &str) -> Url {
        let mut url = self.base.clone();
        url.set_path(&format!("{}{endpoint}", api::API_PREFIX));
        url
    }

    pub async fn health(&self) -> Result<HealthResponse, NetError> {
        read(self.client.get(self.url(api::HEALTH))).await
    }

    pub async fn login(&self, username: &str, password: &str) -> Result<LoginResponse, NetError> {
        #[derive(serde::Serialize)]
        struct Credentials<'a> {
            username: &'a str,
            password: &'a str,
        }

        read(
            self.client
                .post(self.url(api::LOGIN))
                .json(&Credentials { username, password }),
        )
        .await
    }

    pub async fn guest(&self) -> Result<LoginResponse, NetError> {
        read(self.client.post(self.url(api::GUEST))).await
    }

    pub async fn me(&self, token: &str) -> Result<SessionInfo, NetError> {
        read(self.client.get(self.url(api::ME)).bearer_auth(token)).await
    }

    pub async fn documents(&self, token: &str) -> Result<Vec<DocumentMeta>, NetError> {
        read(self.client.get(self.url(api::DOCUMENTS)).bearer_auth(token)).await
    }

    pub async fn document(&self, token: &str, id: &str) -> Result<Document, NetError> {
        let mut url = self.url(api::DOCUMENTS);
        url.path_segments_mut()
            .map_err(|_| NetError::InvalidUrl)?
            .push(id);
        read(self.client.get(url).bearer_auth(token)).await
    }

    pub async fn search(&self, token: &str, query: &str) -> Result<SearchResponse, NetError> {
        read(
            self.client
                .get(self.url(api::SEARCH))
                .query(&[("q", query), ("limit", &api::MAX_SEARCH_LIMIT.to_string())])
                .bearer_auth(token),
        )
        .await
    }
}

async fn read<T: DeserializeOwned>(request: RequestBuilder) -> Result<T, NetError> {
    let response = request.send().await.map_err(request_error)?;
    let status = response.status();
    if status.is_success() {
        return response.json().await.map_err(|error| {
            if error.is_decode() {
                NetError::InvalidResponse
            } else {
                request_error(error)
            }
        });
    }
    let error = response.json::<ApiError>().await;
    let code = match status {
        StatusCode::UNAUTHORIZED => match error {
            Ok(error) if error.code == ErrorCode::TokenExpired => ErrorCode::TokenExpired,
            Ok(error) if error.code == ErrorCode::InvalidCredentials => {
                ErrorCode::InvalidCredentials
            }
            _ => ErrorCode::Unauthorized,
        },
        StatusCode::FORBIDDEN => ErrorCode::Forbidden,
        StatusCode::CONFLICT => ErrorCode::Conflict,
        StatusCode::TOO_MANY_REQUESTS => ErrorCode::RateLimited,
        StatusCode::REQUEST_TIMEOUT | StatusCode::GATEWAY_TIMEOUT => return Err(NetError::Timeout),
        _ => match error {
            Ok(error) => error.code,
            Err(error) if error.is_timeout() => return Err(NetError::Timeout),
            Err(_) if status.is_server_error() => ErrorCode::Internal,
            Err(_) => return Err(NetError::InvalidResponse),
        },
    };
    Err(NetError::Api(code))
}

fn request_error(error: reqwest::Error) -> NetError {
    if error.is_timeout() {
        return NetError::Timeout;
    }
    let mut source: Option<&(dyn Error + 'static)> = Some(&error);
    while let Some(cause) = source {
        if cause.is::<rustls::Error>() {
            return NetError::Tls;
        }
        if let Some(io) = cause.downcast_ref::<io::Error>() {
            if io.kind() == io::ErrorKind::ConnectionRefused {
                return NetError::ConnectionRefused;
            }
            if let Some(inner) = io.get_ref() {
                source = Some(inner);
                continue;
            }
        }
        source = cause.source();
    }
    NetError::ConnectionFailed
}

pub(crate) enum Command {
    Login {
        server: String,
        username: String,
        password: Zeroizing<String>,
    },
    Guest {
        server: String,
    },
    Probe {
        server: String,
    },
    Logout,
    Search {
        seq: u64,
        q: String,
    },
    ListDocuments {
        seq: u64,
    },
    Previews {
        seq: u64,
        rows: Vec<(usize, String)>,
    },
    OpenDocument {
        seq: u64,
        id: String,
    },
    Health,
}

#[derive(Debug)]
pub(crate) struct User {
    pub role: Role,
    pub display_name: String,
}

pub(crate) enum Event {
    Login(Result<User, NetError>),
    Results(u64, Result<Vec<ResultRow>, NetError>),
    Previews(u64, Result<Vec<(usize, String)>, NetError>),
    Document(u64, Result<Document, NetError>),
    Health(Result<(), NetError>),
    GuestAvailability(String, bool),
    SessionExpired,
    WorkerUnavailable,
}

impl Event {
    fn ends_session(&self) -> bool {
        match self {
            Self::Results(_, Err(error))
            | Self::Previews(_, Err(error))
            | Self::Document(_, Err(error)) => error.ends_session(),
            _ => false,
        }
    }
}

pub(crate) struct ResultRow {
    pub meta: DocumentMeta,
    pub snippet: Option<String>,
}

struct Session {
    api: Api,
    token: Zeroizing<String>,
}

enum TaskResult {
    Login(Result<(Session, User), NetError>),
    Request(Event),
}

#[derive(Default)]
struct PendingRequests {
    results: Option<AbortHandle>,
    previews: Option<AbortHandle>,
    document: Option<AbortHandle>,
    health: Option<AbortHandle>,
}

pub(crate) struct Worker {
    pub commands: commands::UnboundedSender<Command>,
    pub events: mpsc::Receiver<Event>,
}

impl Worker {
    pub fn start(ca: PathBuf, ctx: eframe::egui::Context) -> io::Result<Self> {
        let (send, receive) = commands::unbounded_channel();
        let (events, replies) = mpsc::channel();
        std::thread::Builder::new()
            .name("arkhive-network".into())
            .spawn(move || {
                let notify = move |event| {
                    let _ = events.send(event);
                    ctx.request_repaint();
                };
                match tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                {
                    Ok(runtime) => runtime.block_on(run(ca, receive, notify)),
                    Err(_) => notify(Event::WorkerUnavailable),
                }
            })?;
        Ok(Self {
            commands: send,
            events: replies,
        })
    }
}

async fn run(
    ca: PathBuf,
    mut commands: commands::UnboundedReceiver<Command>,
    notify: impl Fn(Event),
) {
    let mut session = None;
    let mut tasks = JoinSet::new();
    let mut pending = PendingRequests::default();
    let mut probe: Option<AbortHandle> = None;
    loop {
        tokio::select! {
            command = commands.recv() => {
                let Some(command) = command else { break };
                match command {
                    Command::Login { server, username, password } => {
                        let ca = ca.clone();
                        tasks.spawn(async move {
                            TaskResult::Login(authenticate(server, ca, Some((username, password))).await)
                        });
                    }
                    Command::Guest { server } => {
                        let ca = ca.clone();
                        tasks.spawn(async move {
                            TaskResult::Login(authenticate(server, ca, None).await)
                        });
                    }
                    Command::Probe { server } => {
                        if let Some(task) = probe.take() { task.abort(); }
                        let ca = ca.clone();
                        probe = Some(tasks.spawn(async move {
                            let allow_guest = match Api::new(&server, &ca) {
                                Ok(api) => api.health().await.map_or(true, |health| health.allow_guest),
                                Err(_) => true,
                            };
                            TaskResult::Request(Event::GuestAvailability(server, allow_guest))
                        }));
                    }
                    Command::Logout => {
                        tasks = JoinSet::new();
                        pending = PendingRequests::default();
                        session = None;
                    }
                    request => {
                        if let Some(session) = &session {
                            start_request(&mut tasks, Arc::clone(session), request, &mut pending);
                        }
                    }
                }
            }
            joined = tasks.join_next(), if !tasks.is_empty() => {
                match joined {
                    Some(Ok(TaskResult::Login(Ok((active, user))))) => {
                        session = Some(Arc::new(active));
                        notify(Event::Login(Ok(user)));
                    }
                    Some(Ok(TaskResult::Login(Err(error)))) => notify(Event::Login(Err(error))),
                    Some(Ok(TaskResult::Request(event))) => {
                        if event.ends_session() {
                            tasks = JoinSet::new();
                            pending = PendingRequests::default();
                            session = None;
                            notify(Event::SessionExpired);
                        } else {
                            notify(event);
                        }
                    }
                    Some(Err(error)) if error.is_panic() => {
                        notify(Event::WorkerUnavailable);
                        break;
                    }
                    _ => {}
                }
            }
        }
    }
}

async fn authenticate(
    server: String,
    ca: PathBuf,
    credentials: Option<(String, Zeroizing<String>)>,
) -> Result<(Session, User), NetError> {
    let api = Api::new(&server, &ca)?;
    let response = match credentials {
        Some((username, password)) => api.login(&username, password.as_str()).await?,
        None => api.guest().await?,
    };
    let user = User {
        role: response.role,
        display_name: response.display_name,
    };
    Ok((
        Session {
            api,
            token: Zeroizing::new(response.token),
        },
        user,
    ))
}

fn start_request(
    tasks: &mut JoinSet<TaskResult>,
    session: Arc<Session>,
    request: Command,
    pending: &mut PendingRequests,
) {
    let pending = match request {
        Command::Search { .. } | Command::ListDocuments { .. } => {
            if let Some(task) = pending.previews.take() {
                task.abort();
            }
            &mut pending.results
        }
        Command::Previews { .. } => &mut pending.previews,
        Command::OpenDocument { .. } => &mut pending.document,
        Command::Health => &mut pending.health,
        _ => return,
    };
    if let Some(task) = pending.take() {
        task.abort();
    }
    *pending = Some(tasks.spawn(async move {
        let Session { api, token } = session.as_ref();
        let event = match request {
            Command::Search { seq, q } => Event::Results(
                seq,
                api.search(token, &q).await.map(|results| {
                    results
                        .hits
                        .into_iter()
                        .map(|hit| ResultRow {
                            meta: hit.meta,
                            snippet: Some(hit.snippet),
                        })
                        .collect()
                }),
            ),
            Command::ListDocuments { seq } => Event::Results(
                seq,
                api.documents(token).await.map(|documents| {
                    documents
                        .into_iter()
                        .map(|meta| ResultRow {
                            meta,
                            snippet: None,
                        })
                        .collect()
                }),
            ),
            Command::Previews { seq, rows } => {
                Event::Previews(seq, document_previews(session, rows).await)
            }
            Command::OpenDocument { seq, id } => {
                Event::Document(seq, api.document(token, &id).await)
            }
            Command::Health => Event::Health(api.health().await.map(|_| ())),
            _ => return TaskResult::Request(Event::WorkerUnavailable),
        };
        TaskResult::Request(event)
    }));
}

async fn document_previews(
    session: Arc<Session>,
    rows: Vec<(usize, String)>,
) -> Result<Vec<(usize, String)>, NetError> {
    let mut tasks = JoinSet::new();
    for (index, id) in rows {
        let session = Arc::clone(&session);
        tasks.spawn(async move { (index, session.api.document(&session.token, &id).await) });
    }
    let mut previews = Vec::with_capacity(tasks.len());
    while let Some(task) = tasks.join_next().await {
        let (index, result) = task.map_err(|_| NetError::WorkerUnavailable)?;
        let text = match result {
            Ok(document) => snippet(&document.body),
            Err(error) if error.ends_session() => return Err(error),
            Err(_) => String::new(),
        };
        previews.push((index, text));
    }
    Ok(previews)
}

fn snippet(markdown: &str) -> String {
    const LIMIT: usize = 220;
    let mut text = String::new();
    let mut length = 0;
    let mut space = false;
    for event in Parser::new(markdown) {
        let piece = match &event {
            MarkdownEvent::Text(piece) | MarkdownEvent::Code(piece) => piece.as_ref(),
            MarkdownEvent::SoftBreak
            | MarkdownEvent::HardBreak
            | MarkdownEvent::End(
                TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::Item | TagEnd::CodeBlock,
            ) => " ",
            _ => continue,
        };
        for ch in piece.chars() {
            if ch.is_whitespace() {
                space = length != 0;
                continue;
            }
            if length + usize::from(space) >= LIMIT {
                if length == LIMIT {
                    text.pop();
                }
                text.push('…');
                return text;
            }
            if space {
                text.push(' ');
                length += 1;
                space = false;
            }
            text.push(ch);
            length += 1;
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use crate::i18n::Key;
    use crate::net::NetError;
    use shared::ErrorCode;

    #[test]
    fn document_preview_uses_plain_text_and_preserves_unicode() {
        assert_eq!(
            super::snippet("## Política\n\nGuia de **férias** e `benefícios`."),
            "Política Guia de férias e benefícios."
        );
        let markdown = "ã".repeat(300);
        let preview = super::snippet(&markdown);
        assert_eq!(preview.chars().count(), 220);
        assert!(preview.ends_with('…'));
    }

    #[test]
    fn maps_all_server_error_codes() {
        for (code, key) in [
            (ErrorCode::InvalidCredentials, Key::InvalidCredentials),
            (ErrorCode::Unauthorized, Key::Unauthorized),
            (ErrorCode::TokenExpired, Key::SessionExpired),
            (ErrorCode::NotFound, Key::NotFound),
            (ErrorCode::BadRequest, Key::BadRequest),
            (ErrorCode::RateLimited, Key::RateLimited),
            (ErrorCode::Internal, Key::ServerError),
        ] {
            assert_eq!(NetError::Api(code).key(), key);
        }
        assert_eq!(NetError::ConnectionRefused.key(), Key::ConnectionRefused);
        assert_eq!(NetError::Tls.key(), Key::TlsError);
        assert_eq!(NetError::Timeout.key(), Key::Timeout);
    }
}
