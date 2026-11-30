use std::error::Error;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use reqwest::{Client, RequestBuilder, StatusCode, Url};
use rustls::pki_types::{CertificateDer, pem::PemObject};
use serde::de::DeserializeOwned;
use shared::api;
use shared::{
    ApiError, AttachmentInfo, ChangePassword, CreateUser, Document, DocumentDraft,
    DocumentListItem, DocumentMeta, DocumentUpdate, ErrorCode, HealthResponse, LoginResponse,
    ResetPassword, SearchResponse, SessionInfo, UpdateProfile, UpdateUser, UserSummary,
};
use tokio::sync::mpsc as commands;
use tokio::task::{AbortHandle, JoinSet};
use zeroize::Zeroizing;

use crate::i18n::Key;

const TRANSFER_TIMEOUT: Duration = Duration::from_secs(120);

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
    DocumentSize,
    AttachmentIo,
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
                ErrorCode::PayloadTooLarge => Key::PayloadTooLarge,
                ErrorCode::UnsupportedAttachmentType => Key::UnsupportedAttachmentType,
                ErrorCode::AttachmentLimitReached => Key::AttachmentLimitReached,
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
            Self::DocumentSize => Key::DocumentSize,
            Self::AttachmentIo => Key::AttachmentIo,
            Self::WorkerUnavailable => Key::WorkerUnavailable,
        }
    }

    pub fn is_transport_failure(self) -> bool {
        !matches!(
            self,
            Self::Api(_) | Self::InvalidResponse | Self::DocumentSize | Self::AttachmentIo
        )
    }

    fn ends_session(self) -> bool {
        matches!(
            self,
            Self::Api(ErrorCode::Unauthorized | ErrorCode::TokenExpired)
        )
    }
}

#[derive(Clone)]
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

    fn account_url(&self, username: &str) -> Result<Url, NetError> {
        let mut url = self.url(api::USERS);
        url.path_segments_mut()
            .map_err(|_| NetError::InvalidUrl)?
            .push(username);
        Ok(url)
    }

    async fn manage(
        &self,
        token: &str,
        command: AccountsCommand,
    ) -> Result<AccountsReply, NetError> {
        let users = self.url(api::USERS);
        match command {
            AccountsCommand::List => read(self.client.get(users).bearer_auth(token))
                .await
                .map(AccountsReply::List),
            AccountsCommand::Create(data) => {
                read(self.client.post(users).bearer_auth(token).json(&data))
                    .await
                    .map(AccountsReply::User)
            }
            AccountsCommand::Update(username, data) => read(
                self.client
                    .patch(self.account_url(&username)?)
                    .bearer_auth(token)
                    .json(&data),
            )
            .await
            .map(AccountsReply::User),
            AccountsCommand::Reset(username, data) => {
                let mut url = self.account_url(&username)?;
                url.path_segments_mut()
                    .map_err(|_| NetError::InvalidUrl)?
                    .push("password");
                read::<()>(self.client.post(url).bearer_auth(token).json(&data)).await?;
                Ok(AccountsReply::Reset)
            }
            AccountsCommand::Profile(data) => read(
                self.client
                    .patch(self.url(api::PROFILE))
                    .bearer_auth(token)
                    .json(&data),
            )
            .await
            .map(AccountsReply::Profile),
            AccountsCommand::Change(data) => read(
                self.client
                    .put(self.url(api::PASSWORD))
                    .bearer_auth(token)
                    .json(&data),
            )
            .await
            .map(AccountsReply::Changed),
        }
    }

    pub async fn documents(&self, token: &str) -> Result<Vec<DocumentMeta>, NetError> {
        Ok(self
            .list(token, None)
            .await?
            .into_iter()
            .map(|item| item.meta)
            .collect())
    }

    pub async fn list(
        &self,
        token: &str,
        department: Option<&str>,
    ) -> Result<Vec<DocumentListItem>, NetError> {
        read(
            department_query(self.client.get(self.url(api::DOCUMENTS)), department)
                .bearer_auth(token),
        )
        .await
    }

    pub async fn departments(&self, token: &str) -> Result<Vec<String>, NetError> {
        read(
            self.client
                .get(self.url(api::DEPARTMENTS))
                .bearer_auth(token),
        )
        .await
    }

    pub async fn reload(&self, token: &str) -> Result<(), NetError> {
        read(self.client.post(self.url(api::RELOAD)).bearer_auth(token)).await
    }

    fn document_url(&self, id: &str) -> Result<Url, NetError> {
        let mut url = self.url(api::DOCUMENTS);
        url.path_segments_mut()
            .map_err(|_| NetError::InvalidUrl)?
            .push(id);
        Ok(url)
    }

    pub async fn document(&self, token: &str, id: &str) -> Result<Document, NetError> {
        read(self.client.get(self.document_url(id)?).bearer_auth(token)).await
    }

    fn attachment_url(&self, id: &str, file: Option<&str>) -> Result<Url, NetError> {
        let mut url = self.document_url(id)?;
        {
            let mut segments = url.path_segments_mut().map_err(|_| NetError::InvalidUrl)?;
            segments.push(api::FILES);
            if let Some(file) = file {
                segments.push(file);
            }
        }
        Ok(url)
    }

    pub async fn attachments(
        &self,
        token: &str,
        id: &str,
    ) -> Result<Vec<AttachmentInfo>, NetError> {
        read(
            self.client
                .get(self.attachment_url(id, None)?)
                .bearer_auth(token),
        )
        .await
    }

    pub async fn upload(
        &self,
        token: &str,
        id: &str,
        path: &Path,
    ) -> Result<AttachmentInfo, NetError> {
        let path = path.to_owned();
        let (name, bytes) = tokio::task::spawn_blocking(move || upload_file(&path))
            .await
            .map_err(|_| NetError::AttachmentIo)??;
        let form = reqwest::multipart::Form::new().part(
            "file",
            reqwest::multipart::Part::bytes(bytes).file_name(name),
        );
        read(
            self.client
                .post(self.attachment_url(id, None)?)
                .timeout(TRANSFER_TIMEOUT)
                .bearer_auth(token)
                .multipart(form),
        )
        .await
    }

    pub async fn download(
        &self,
        token: &str,
        id: &str,
        name: &str,
        path: &Path,
    ) -> Result<(), NetError> {
        let mut response = self
            .client
            .get(self.attachment_url(id, Some(name))?)
            .timeout(TRANSFER_TIMEOUT)
            .bearer_auth(token)
            .send()
            .await
            .map_err(request_error)?;
        if !response.status().is_success() {
            return Err(response_error(response).await);
        }
        let size = response.content_length().ok_or(NetError::InvalidResponse)?;
        if size > api::MAX_ATTACHMENT_BYTES as u64 {
            return Err(NetError::Api(ErrorCode::PayloadTooLarge));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(request_error)? {
            if chunk.len() > size as usize - bytes.len() {
                return Err(NetError::InvalidResponse);
            }
            bytes.extend_from_slice(&chunk);
        }
        if bytes.len() != size as usize {
            return Err(NetError::InvalidResponse);
        }
        let path = path.to_owned();
        tokio::task::spawn_blocking(move || save_attachment(&path, &bytes))
            .await
            .map_err(|_| NetError::AttachmentIo)?
            .map_err(|_| NetError::AttachmentIo)
    }

    pub async fn delete_attachment(
        &self,
        token: &str,
        id: &str,
        name: &str,
    ) -> Result<(), NetError> {
        read(
            self.client
                .delete(self.attachment_url(id, Some(name))?)
                .bearer_auth(token),
        )
        .await
    }

    async fn save_document(&self, token: &str, save: DocumentSave) -> Result<Document, NetError> {
        let (request, json) = match save {
            DocumentSave::Create(draft) => (
                self.client.post(self.url(api::DOCUMENTS)),
                serde_json::to_vec(&draft),
            ),
            DocumentSave::Update(id, draft) => (
                self.client.put(self.document_url(&id)?),
                serde_json::to_vec(&draft),
            ),
        };
        let json = json.map_err(|_| NetError::InvalidResponse)?;
        if json.len() > api::MAX_DOCUMENT_REQUEST_BYTES {
            return Err(NetError::DocumentSize);
        }
        read(
            request
                .bearer_auth(token)
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(json),
        )
        .await
    }

    pub async fn search(&self, token: &str, query: &str) -> Result<SearchResponse, NetError> {
        self.search_department(token, query, None).await
    }

    pub async fn search_department(
        &self,
        token: &str,
        query: &str,
        department: Option<&str>,
    ) -> Result<SearchResponse, NetError> {
        read(
            department_query(self.client.get(self.url(api::SEARCH)), department)
                .query(&[("q", query), ("limit", &api::MAX_SEARCH_LIMIT.to_string())])
                .bearer_auth(token),
        )
        .await
    }
}

fn upload_file(path: &Path) -> Result<(String, Vec<u8>), NetError> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(NetError::Api(ErrorCode::UnsupportedAttachmentType))?;
    let extension = path.extension().and_then(|extension| extension.to_str());
    if !extension.is_some_and(|extension| {
        api::ATTACHMENT_EXTENSIONS
            .iter()
            .any(|allowed| extension.eq_ignore_ascii_case(allowed))
    }) {
        return Err(NetError::Api(ErrorCode::UnsupportedAttachmentType));
    }
    let metadata = fs::metadata(path).map_err(|_| NetError::AttachmentIo)?;
    if !metadata.is_file() {
        return Err(NetError::AttachmentIo);
    }
    if metadata.len() > api::MAX_ATTACHMENT_BYTES as u64 {
        return Err(NetError::Api(ErrorCode::PayloadTooLarge));
    }
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|_| NetError::AttachmentIo)?
        .take(api::MAX_ATTACHMENT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| NetError::AttachmentIo)?;
    if bytes.len() > api::MAX_ATTACHMENT_BYTES {
        return Err(NetError::Api(ErrorCode::PayloadTooLarge));
    }
    Ok((name.to_owned(), bytes))
}

fn save_attachment(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

fn department_query(request: RequestBuilder, department: Option<&str>) -> RequestBuilder {
    match department {
        Some(department) => request.query(&[("department", department)]),
        None => request,
    }
}

async fn read<T: DeserializeOwned>(request: RequestBuilder) -> Result<T, NetError> {
    let response = request.send().await.map_err(request_error)?;
    let status = response.status();
    if status.is_success() {
        if status == StatusCode::NO_CONTENT {
            return serde_json::from_str("null").map_err(|_| NetError::InvalidResponse);
        }
        return response.json().await.map_err(|error| {
            if error.is_decode() {
                NetError::InvalidResponse
            } else {
                request_error(error)
            }
        });
    }
    Err(response_error(response).await)
}

async fn response_error(response: reqwest::Response) -> NetError {
    let status = response.status();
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
        StatusCode::PAYLOAD_TOO_LARGE => ErrorCode::PayloadTooLarge,
        StatusCode::TOO_MANY_REQUESTS => ErrorCode::RateLimited,
        StatusCode::REQUEST_TIMEOUT | StatusCode::GATEWAY_TIMEOUT => return NetError::Timeout,
        _ => match error {
            Ok(error) => error.code,
            Err(error) if error.is_timeout() => return NetError::Timeout,
            Err(_) if status.is_server_error() => ErrorCode::Internal,
            Err(_) => return NetError::InvalidResponse,
        },
    };
    NetError::Api(code)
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
        department: Option<String>,
    },
    ListDocuments {
        seq: u64,
        department: Option<String>,
    },
    Departments,
    Reload,
    SessionInfo,
    Accounts(AccountsCommand),
    SaveDocument(DocumentSave),
    OpenDocument {
        seq: u64,
        id: String,
    },
    Attachments {
        id: String,
        seq: u64,
    },
    UploadAttachment {
        id: String,
        path: PathBuf,
    },
    DownloadAttachment {
        id: String,
        name: String,
        path: PathBuf,
    },
    DeleteAttachment {
        id: String,
        name: String,
    },
    Health,
}

#[derive(Clone, Copy)]
pub(crate) enum AttachmentAction {
    Upload,
    Download,
    Delete,
}

pub(crate) enum DocumentSave {
    Create(DocumentDraft),
    Update(String, DocumentUpdate),
}

pub(crate) enum AccountsCommand {
    List,
    Create(CreateUser),
    Update(String, UpdateUser),
    Reset(String, ResetPassword),
    Profile(UpdateProfile),
    Change(ChangePassword),
}

pub(crate) enum AccountsReply {
    List(Vec<UserSummary>),
    User(UserSummary),
    Reset,
    Profile(SessionInfo),
    Changed(LoginResponse),
    PasswordChanged,
}

#[derive(Debug)]
pub(crate) struct User {
    pub info: SessionInfo,
    pub pin_scope: String,
}

pub(crate) enum Event {
    Login(Result<User, NetError>),
    Results(u64, Result<Vec<ResultRow>, NetError>),
    Departments(Result<Vec<String>, NetError>),
    Reload(Result<(), NetError>),
    SessionInfo(Result<SessionInfo, NetError>),
    Accounts(Result<AccountsReply, NetError>),
    Document(u64, Result<Document, NetError>),
    SavedDocument(Result<Document, NetError>),
    Attachments(String, u64, Result<Vec<AttachmentInfo>, NetError>),
    AttachmentTransfer(String, AttachmentAction, Result<(), NetError>),
    Health(Result<(), NetError>),
    GuestAvailability(String, Option<bool>),
    SessionExpired,
    WorkerUnavailable,
}

impl Event {
    fn ends_session(&self) -> bool {
        match self {
            Self::Results(_, Err(error))
            | Self::Departments(Err(error))
            | Self::Reload(Err(error))
            | Self::SessionInfo(Err(error))
            | Self::Accounts(Err(error))
            | Self::SavedDocument(Err(error))
            | Self::Document(_, Err(error))
            | Self::Attachments(_, _, Err(error))
            | Self::AttachmentTransfer(_, _, Err(error)) => error.ends_session(),
            _ => false,
        }
    }
}

pub(crate) struct ResultRow {
    pub meta: DocumentMeta,
    pub snippet: Option<String>,
    /// Matched word inside `snippet`, in characters.
    pub highlight: Option<(u32, u32)>,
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
    departments: Option<AbortHandle>,
    reload: Option<AbortHandle>,
    session_info: Option<AbortHandle>,
    accounts: Option<AbortHandle>,
    document: Option<AbortHandle>,
    save: Option<AbortHandle>,
    health: Option<AbortHandle>,
    attachments: Option<AbortHandle>,
    upload: Option<AbortHandle>,
    download: Option<AbortHandle>,
    delete_attachment: Option<AbortHandle>,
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
    let mut renewing = false;
    loop {
        tokio::select! {
            command = commands.recv(), if !renewing => {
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
                        if let Some(task) = probe.take() {
                            task.abort();
                        }
                        let ca = ca.clone();
                        probe = Some(tasks.spawn(async move {
                            let allow_guest = match Api::new(&server, &ca) {
                                Ok(api) => api.health().await.ok().map(|health| health.allow_guest),
                                Err(_) => None,
                            };
                            TaskResult::Request(Event::GuestAvailability(server, allow_guest))
                        }));
                    }
                    Command::Logout => {
                        tasks = JoinSet::new();
                        pending = PendingRequests::default();
                        session = None;
                        renewing = false;
                    }
                    request => {
                        if let Some(session) = &session {
                            if matches!(request, Command::Accounts(AccountsCommand::Change(_))) {
                                tasks = JoinSet::new();
                                pending = PendingRequests::default();
                                renewing = true;
                            }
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
                    Some(Ok(TaskResult::Request(mut event))) => {
                        if let Event::Accounts(result) = &mut event {
                            renewing = false;
                            if let Ok(AccountsReply::Changed(response)) = result
                                && let Some(active) = &session
                            {
                                session = Some(Arc::new(Session {
                                    api: active.api.clone(),
                                    token: Zeroizing::new(std::mem::take(&mut response.token)),
                                }));
                                *result = Ok(AccountsReply::PasswordChanged);
                            }
                        }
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
    let token = Zeroizing::new(response.token);
    let info = api.me(&token).await?;
    let user = User {
        pin_scope: pin_scope(&api.base, &info.username),
        info,
    };
    Ok((Session { api, token }, user))
}

fn start_request(
    tasks: &mut JoinSet<TaskResult>,
    session: Arc<Session>,
    request: Command,
    pending: &mut PendingRequests,
) {
    let pending = match request {
        Command::Search { .. } | Command::ListDocuments { .. } => &mut pending.results,
        Command::Departments => &mut pending.departments,
        Command::Reload => &mut pending.reload,
        Command::SessionInfo => &mut pending.session_info,
        Command::Accounts(_) => &mut pending.accounts,
        Command::OpenDocument { .. } => &mut pending.document,
        Command::SaveDocument(_) => &mut pending.save,
        Command::Health => &mut pending.health,
        Command::Attachments { .. } => &mut pending.attachments,
        Command::UploadAttachment { .. } => &mut pending.upload,
        Command::DownloadAttachment { .. } => &mut pending.download,
        Command::DeleteAttachment { .. } => &mut pending.delete_attachment,
        _ => return,
    };
    if let Some(task) = pending.take() {
        task.abort();
    }
    *pending = Some(tasks.spawn(async move {
        let Session { api, token } = session.as_ref();
        let event = match request {
            Command::Search { seq, q, department } => Event::Results(
                seq,
                api.search_department(token, &q, department.as_deref())
                    .await
                    .map(|results| {
                        results
                            .hits
                            .into_iter()
                            .map(|hit| ResultRow {
                                meta: hit.meta,
                                snippet: Some(hit.snippet),
                                highlight: hit.highlight,
                            })
                            .collect()
                    }),
            ),
            Command::ListDocuments { seq, department } => Event::Results(
                seq,
                api.list(token, department.as_deref())
                    .await
                    .map(|documents| {
                        documents
                            .into_iter()
                            .map(|item| ResultRow {
                                meta: item.meta,
                                snippet: item.snippet,
                                highlight: None,
                            })
                            .collect()
                    }),
            ),
            Command::Departments => Event::Departments(api.departments(token).await),
            Command::Reload => Event::Reload(api.reload(token).await),
            Command::SessionInfo => Event::SessionInfo(api.me(token).await),
            Command::Accounts(command) => Event::Accounts(api.manage(token, command).await),
            Command::OpenDocument { seq, id } => {
                Event::Document(seq, api.document(token, &id).await)
            }
            Command::SaveDocument(save) => {
                Event::SavedDocument(api.save_document(token, save).await)
            }
            Command::Attachments { id, seq } => {
                let result = api.attachments(token, &id).await;
                Event::Attachments(id, seq, result)
            }
            Command::UploadAttachment { id, path } => {
                let result = api.upload(token, &id, &path).await.map(|_| ());
                Event::AttachmentTransfer(id, AttachmentAction::Upload, result)
            }
            Command::DownloadAttachment { id, name, path } => {
                let result = api.download(token, &id, &name, &path).await;
                Event::AttachmentTransfer(id, AttachmentAction::Download, result)
            }
            Command::DeleteAttachment { id, name } => {
                let result = api.delete_attachment(token, &id, &name).await;
                Event::AttachmentTransfer(id, AttachmentAction::Delete, result)
            }
            Command::Health => Event::Health(api.health().await.map(|_| ())),
            _ => return TaskResult::Request(Event::WorkerUnavailable),
        };
        TaskResult::Request(event)
    }));
}

fn pin_scope(server: &Url, username: &str) -> String {
    let key = format!("{}\n{username}", server.origin().ascii_serialization());
    hex::encode(ring::digest::digest(&ring::digest::SHA256, key.as_bytes()))
}

#[cfg(test)]
mod tests {
    use crate::i18n::Key;
    use crate::net::NetError;
    use shared::ErrorCode;

    #[test]
    fn upload_prechecks_size_before_reading_contents() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("large.txt");
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(shared::api::MAX_ATTACHMENT_BYTES as u64 + 1)
            .unwrap();
        assert_eq!(
            super::upload_file(&path),
            Err(NetError::Api(ErrorCode::PayloadTooLarge)),
        );
    }

    #[test]
    fn attachment_errors_have_distinct_keys() {
        for (code, key) in [
            (ErrorCode::PayloadTooLarge, Key::PayloadTooLarge),
            (
                ErrorCode::UnsupportedAttachmentType,
                Key::UnsupportedAttachmentType,
            ),
            (
                ErrorCode::AttachmentLimitReached,
                Key::AttachmentLimitReached,
            ),
        ] {
            assert_eq!(NetError::Api(code).key(), key);
        }
    }

    #[test]
    fn forbidden_and_conflict_keep_the_session() {
        for code in [
            ErrorCode::Forbidden,
            ErrorCode::Conflict,
            ErrorCode::InvalidCredentials,
        ] {
            let event = super::Event::Reload(Err(NetError::Api(code)));
            assert!(!event.ends_session());
        }
        for code in [ErrorCode::Unauthorized, ErrorCode::TokenExpired] {
            let event = super::Event::Reload(Err(NetError::Api(code)));
            assert!(event.ends_session());
        }
    }

    #[test]
    fn pin_scope_combines_the_canonical_origin_and_username() {
        let a = super::Api::server_url("https://LOCALHOST:443").unwrap();
        let b = super::Api::server_url("https://localhost/").unwrap();
        let other = super::Api::server_url("https://localhost:8443").unwrap();
        let scope = super::pin_scope(&a, "staff");
        assert_eq!(scope, super::pin_scope(&b, "staff"));
        assert_ne!(scope, super::pin_scope(&b, "visitor"));
        assert_ne!(scope, super::pin_scope(&other, "staff"));
        assert!(!scope.contains("staff"));
    }

    #[test]
    fn maps_all_server_error_codes() {
        for (code, key) in [
            (ErrorCode::InvalidCredentials, Key::InvalidCredentials),
            (ErrorCode::Unauthorized, Key::Unauthorized),
            (ErrorCode::TokenExpired, Key::SessionExpired),
            (ErrorCode::Forbidden, Key::Forbidden),
            (ErrorCode::Conflict, Key::Conflict),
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
