use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::TryRecvError;
use std::time::{Duration, Instant};

use eframe::egui::{self, Context, Frame, Key as EguiKey, Modifiers, Ui};
use egui_commonmark::CommonMarkCache;
use serde::{Deserialize, Serialize};
use shared::{AttachmentInfo, Document, Role};
use zeroize::{Zeroize, Zeroizing};

use crate::config::{ClientConfig, ConfigError};
use crate::dialog;
use crate::i18n::{Key, Lang, t};
use crate::net::{
    AccountsCommand, AccountsReply, AttachmentAction, Command, Event, NetError, ResultRow, User,
    Worker,
};
use crate::state::{Debounce, KeyAction, SearchKey, Selection, Sequence};
use crate::views::status::Connection;
use crate::views::{Load, accounts, editor, login, search, status, toast, viewer};
use crate::{icons, theme};

const PREFERENCES: &str = "preferences";
const HEALTH_INTERVAL: Duration = Duration::from_secs(30);
const MAX_PINS: usize = 128;
const NOTICE_TIME: Duration = Duration::from_secs(4);
const TOAST_FADE_IN: f32 = 0.18;
const TOAST_FADE_OUT: f32 = 0.12;

#[derive(Serialize, Deserialize)]
struct Preferences {
    lang: Lang,
    #[serde(default)]
    reduce_motion: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pins: BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    results_width: Option<f32>,
}

fn startup_settings(
    config: Option<&ClientConfig>,
    storage: Option<&dyn eframe::Storage>,
    system_lang: Lang,
) -> (String, Preferences) {
    let server = config.map_or_else(String::new, |config| config.server_url.clone());
    let saved = storage.and_then(|storage| eframe::get_value::<Preferences>(storage, PREFERENCES));
    let lang = config
        .and_then(|config| config.locale.as_deref())
        .map(|locale| Lang::from_locale(Some(locale)))
        .or_else(|| saved.as_ref().map(|preferences| preferences.lang))
        .unwrap_or(system_lang);
    (
        server,
        Preferences {
            lang,
            reduce_motion: saved
                .as_ref()
                .is_some_and(|preferences| preferences.reduce_motion),
            results_width: saved
                .as_ref()
                .and_then(|preferences| preferences.results_width),
            pins: saved.map_or_else(BTreeMap::new, |preferences| preferences.pins),
        },
    )
}

struct Notice {
    key: Key,
    error: bool,
    expires: Option<Instant>,
}

impl Notice {
    fn new(key: Key, error: bool) -> Self {
        Self::at(key, error, Instant::now())
    }

    fn at(key: Key, error: bool, now: Instant) -> Self {
        Self {
            key,
            error,
            expires: (!error).then(|| now + NOTICE_TIME),
        }
    }

    fn active(&self, now: Instant) -> bool {
        self.expires.is_none_or(|expires| expires > now)
    }

    fn dismiss(&mut self, now: Instant) {
        self.expires = Some(now);
    }
}

struct Archive {
    query: String,
    selection: Selection,
    reselect: Option<String>,
    scroll_to: Option<usize>,
    results: Load<Vec<ResultRow>>,
    result_seq: Sequence,
    debounce: Debounce,
    department: Option<String>,
    departments: Vec<String>,
    reload_pending: bool,
    reload_message: Option<Notice>,
    document: Load<Document>,
    document_id: Option<String>,
    document_seq: Sequence,
    markdown_cache: CommonMarkCache,
    attachments: Load<Vec<AttachmentInfo>>,
    attachments_seq: Sequence,
    attachment_transfer: Option<String>,
    transfer_label: Option<(Key, String)>,
    results_since: Option<Instant>,
    confirm_delete: Option<String>,
    viewer_scroll: Option<viewer::Scroll>,
}

impl Default for Archive {
    fn default() -> Self {
        Self {
            query: String::new(),
            selection: Selection::default(),
            reselect: None,
            scroll_to: None,
            results: Load::Empty,
            result_seq: Sequence::default(),
            debounce: Debounce::default(),
            department: None,
            departments: Vec::new(),
            reload_pending: false,
            reload_message: None,
            document: Load::Empty,
            document_id: None,
            document_seq: Sequence::default(),
            markdown_cache: CommonMarkCache::default(),
            attachments: Load::Empty,
            attachments_seq: Sequence::default(),
            attachment_transfer: None,
            transfer_label: None,
            results_since: None,
            confirm_delete: None,
            viewer_scroll: None,
        }
    }
}

impl Archive {
    /// Marks a results request as running. Rows already on screen stay until the reply arrives.
    fn begin_refresh(&mut self, now: Instant) {
        if !matches!(self.results, Load::Ready(_)) {
            self.results = Load::Loading;
        }
        self.results_since.get_or_insert(now);
    }

    fn refreshing(&self) -> bool {
        self.results_since.is_some()
    }

    fn showing_document(&self, id: &str) -> bool {
        matches!(&self.document, Load::Ready(document) if document.meta.id == id)
    }
}

pub struct App {
    worker: Option<Worker>,
    config_error: Option<ConfigError>,
    ca_path: PathBuf,
    preferences: Preferences,
    server: String,
    username: String,
    password: Zeroizing<String>,
    allow_guest_button: bool,
    guest_availability: Option<(String, bool)>,
    probed_server: Option<String>,
    probe_due: Option<Instant>,
    login_error: Option<Key>,
    login_pending: bool,
    focus_login: bool,
    login: login::State,
    focus_search: bool,
    icon: Option<egui::TextureHandle>,
    user: Option<User>,
    account: Option<accounts::Dialog>,
    editor: Option<editor::Dialog>,
    /// Widget to focus again once the editor closes.
    editor_opener: Option<egui::Id>,
    /// Widget to focus again once the accounts dialog closes.
    account_opener: Option<egui::Id>,
    print_dir: Option<tempfile::TempDir>,
    attachment_dialog: dialog::Dialog,
    password_warning_dismissed: bool,
    connection: Connection,
    verified: bool,
    next_health: Option<Instant>,
    archive: Archive,
}

pub fn run(config: Result<ClientConfig, ConfigError>) -> eframe::Result {
    crate::print::purge_legacy_files();
    let lang = Lang::from_locale(sys_locale::get_locale().as_deref());
    let icon = image::load_from_memory_with_format(theme::ICON, image::ImageFormat::Png)
        .ok()
        .map(|image| {
            let rgba = image.into_rgba8();
            let (width, height) = rgba.dimensions();
            egui::IconData {
                rgba: rgba.into_raw(),
                width,
                height,
            }
        });
    let mut viewport = egui::ViewportBuilder::default()
        .with_app_id("Arkhive")
        .with_inner_size([1100.0, 700.0])
        .with_min_inner_size([760.0, 480.0]);
    if let Some(icon) = &icon {
        viewport = viewport.with_icon(icon.clone());
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        t(lang, Key::AppName),
        options,
        Box::new(move |context| Ok(Box::new(App::new(context, config, lang, icon)))),
    )
}

impl App {
    fn new(
        context: &eframe::CreationContext<'_>,
        config: Result<ClientConfig, ConfigError>,
        lang: Lang,
        icon: Option<egui::IconData>,
    ) -> Self {
        theme::apply(&context.egui_ctx);
        let icon = icon.map(|icon| {
            let pixels = egui::ColorImage::from_rgba_unmultiplied(
                [icon.width as usize, icon.height as usize],
                &icon.rgba,
            );
            context.egui_ctx.load_texture(
                "arkhive-mark",
                pixels,
                egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)),
            )
        });
        let (config, config_error) = match config {
            Ok(config) => (Some(config), None),
            Err(error) => (None, Some(error)),
        };
        let ca_path = config
            .as_ref()
            .map_or_else(PathBuf::new, |config| config.ca_path.clone());
        let (server, preferences) = startup_settings(config.as_ref(), context.storage, lang);
        theme::set_motion(&context.egui_ctx, preferences.reduce_motion);
        let allow_guest_button = config
            .as_ref()
            .is_none_or(|config| config.allow_guest_button);
        let worker =
            config.and_then(|_| Worker::start(ca_path.clone(), context.egui_ctx.clone()).ok());
        let login_error =
            (worker.is_none() && config_error.is_none()).then_some(Key::WorkerUnavailable);
        Self {
            worker,
            config_error,
            ca_path,
            server,
            preferences,
            username: String::new(),
            password: Zeroizing::new(String::new()),
            allow_guest_button,
            guest_availability: None,
            probed_server: None,
            probe_due: None,
            login_error,
            login_pending: false,
            focus_login: true,
            login: login::State::default(),
            focus_search: false,
            icon,
            user: None,
            account: None,
            editor: None,
            editor_opener: None,
            account_opener: None,
            print_dir: None,
            attachment_dialog: dialog::Dialog::default(),
            password_warning_dismissed: false,
            connection: Connection::Offline,
            verified: false,
            next_health: None,
            archive: Archive::default(),
        }
    }

    fn send(&mut self, command: Command) -> bool {
        if matches!(command, Command::Accounts(AccountsCommand::Change(_))) {
            self.archive.reload_pending = false;
            self.archive.attachment_transfer = None;
            self.archive.transfer_label = None;
            self.archive.attachments = Load::Empty;
            self.archive.attachments_seq.advance();
            self.attachment_dialog.invalidate();
        }
        if self
            .worker
            .as_ref()
            .is_some_and(|worker| worker.commands.send(command).is_ok())
        {
            true
        } else {
            self.worker_failed();
            false
        }
    }

    fn worker_failed(&mut self) {
        let draft = self.editor.take().filter(editor::Dialog::dirty);
        self.worker = None;
        self.end_session(Some(Key::WorkerUnavailable));
        self.editor = draft.map(|mut editor| {
            editor.connection_lost();
            editor
        });
    }

    fn submit(&mut self, action: login::Submit, ctx: &Context) {
        let server = self.server.trim().to_owned();
        let command = match action {
            login::Submit::SignIn => Command::Login {
                server,
                username: self.username.trim().to_owned(),
                password: Zeroizing::new(std::mem::take(&mut *self.password)),
            },
            login::Submit::Guest => {
                self.password.zeroize();
                Command::Guest { server }
            }
        };
        login::clear_password_history(ctx);
        self.login_error = None;
        self.verified = false;
        if self.send(command) {
            self.connection = Connection::Connecting;
            self.login_pending = true;
        }
    }

    fn end_session(&mut self, error: Option<Key>) {
        self.user = None;
        self.print_dir = None;
        self.account = None;
        self.editor = None;
        self.attachment_dialog.invalidate();
        self.password_warning_dismissed = false;
        self.probed_server = None;
        self.username.clear();
        self.password.zeroize();
        self.connection = Connection::Offline;
        self.verified = false;
        self.next_health = None;
        self.login_pending = false;
        self.login_error = error;
        self.focus_login = true;
        self.login.reset();
        self.archive = Archive::default();
    }

    fn receive(&mut self) {
        while let Some(worker) = &self.worker {
            match worker.events.try_recv() {
                Ok(event) => self.handle_event(event),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => self.handle_event(Event::WorkerUnavailable),
            }
        }
    }

    fn handle_event(&mut self, event: Event) {
        match event {
            Event::Login(result) if self.login_pending => {
                self.login_pending = false;
                match result {
                    Ok(user) => {
                        self.user = Some(user);
                        self.focus_search = true;
                        self.next_health = Some(Instant::now() + HEALTH_INTERVAL);
                        self.observe::<()>(Ok(()));
                        self.send(Command::Departments);
                        self.fetch_results();
                    }
                    Err(error) => {
                        self.login_error = Some(error.key());
                        self.connection = Connection::Offline;
                        self.focus_login = true;
                    }
                }
            }
            Event::Results(seq, result)
                if self.user.is_some() && self.archive.result_seq.accepts(seq) =>
            {
                self.observe(result.as_ref().map_err(|error| *error));
                self.archive.results_since = None;
                self.archive.results = match result {
                    Ok(mut rows) => {
                        if self.archive.query.trim().is_empty() {
                            if self.archive.department.is_none()
                                && let Some(user) = &self.user
                                && let Some(pins) = self.preferences.pins.get_mut(&user.pin_scope)
                            {
                                pins.retain(|id| rows.iter().any(|row| row.meta.id == *id));
                            }
                            let pins = self.pins();
                            rows.sort_by_key(|row| !pins.contains(&row.meta.id));
                        }
                        if let Some(id) = self.archive.reselect.take()
                            && let Some(index) = rows.iter().position(|row| row.meta.id == id)
                        {
                            self.archive.selection.select(index);
                            self.archive.scroll_to = Some(index);
                        }
                        Load::Ready(rows)
                    }
                    Err(error) => Load::Failed(error),
                };
            }
            Event::Departments(Ok(departments)) if self.user.is_some() => {
                self.archive.departments = departments;
                if self
                    .archive
                    .department
                    .as_ref()
                    .is_some_and(|name| !self.archive.departments.contains(name))
                {
                    self.archive.department = None;
                    self.archive.selection.clear();
                    self.fetch_results();
                }
            }
            Event::Reload(result) if self.user.is_some() => {
                self.archive.reload_pending = false;
                self.archive.reload_message = Some(match result {
                    Ok(()) => {
                        self.send(Command::Departments);
                        self.fetch_results();
                        if let Some(id) = self.archive.document_id.clone() {
                            self.archive.document = Load::Empty;
                            self.open_document(id);
                        }
                        Notice::new(Key::IndexReloaded, false)
                    }
                    Err(error) => Notice::new(error.key(), true),
                });
            }
            Event::SessionInfo(Ok(info)) if self.user.is_some() => {
                if !info.default_password {
                    self.password_warning_dismissed = false;
                }
                if let Some(user) = &mut self.user {
                    user.info = info;
                }
            }
            Event::Accounts(result) if self.user.is_some() => {
                if let Some(user) = &mut self.user {
                    match &result {
                        Ok(AccountsReply::Profile(info)) => user.info = info.clone(),
                        Ok(AccountsReply::User(entry)) if entry.username == user.info.username => {
                            user.info.display_name.clone_from(&entry.display_name);
                            user.info.role = entry.role;
                            user.info.admin = entry.admin;
                            if entry.disabled {
                                self.send(Command::Logout);
                                self.end_session(Some(Key::SessionExpired));
                                return;
                            }
                        }
                        _ => {}
                    }
                }
                if matches!(
                    result,
                    Ok(AccountsReply::PasswordChanged
                        | AccountsReply::Reset
                        | AccountsReply::User(_))
                ) {
                    self.send(Command::SessionInfo);
                }
                if matches!(result, Ok(AccountsReply::PasswordChanged))
                    || matches!(self.archive.results, Load::Loading)
                    || matches!(self.archive.document, Load::Loading)
                {
                    self.send(Command::Departments);
                    self.fetch_results();
                    if matches!(self.archive.document, Load::Loading)
                        && let Some(id) = self.archive.document_id.clone()
                    {
                        self.archive.document = Load::Empty;
                        self.open_document(id);
                    }
                }
                if let Some(dialog) = &mut self.account {
                    dialog.resolve(result);
                }
                if matches!(self.archive.attachments, Load::Empty) {
                    self.refresh_attachments();
                }
            }
            Event::SavedDocument(result) if self.user.is_some() && self.editor.is_some() => {
                self.observe(result.as_ref().map_err(|error| *error));
                match result {
                    Ok(document) => {
                        self.editor = None;
                        self.archive.document_seq.advance();
                        self.archive.document_id = Some(document.meta.id.clone());
                        self.archive.reselect = Some(document.meta.id.clone());
                        self.archive.document = Load::Ready(document);
                        self.attachment_dialog.invalidate();
                        self.archive.confirm_delete = None;
                        self.refresh_attachments();
                        self.archive.reload_message = Some(Notice::new(Key::DocumentSaved, false));
                        self.send(Command::Departments);
                        self.fetch_results();
                    }
                    Err(error) => {
                        if let Some(editor) = &mut self.editor {
                            editor.save_failed(error);
                        }
                    }
                }
            }
            Event::Document(seq, result)
                if self.user.is_some() && self.archive.document_seq.accepts(seq) =>
            {
                self.observe(result.as_ref().map_err(|error| *error));
                if let Some(editor) = &mut self.editor
                    && editor.reloading()
                {
                    editor.reload_result(&result);
                    if result.is_err() {
                        return;
                    }
                }
                self.archive.document = match result {
                    Ok(document) => Load::Ready(document),
                    Err(error) => Load::Failed(error),
                };
                self.refresh_attachments();
            }
            Event::Attachments(id, seq, result)
                if self.archive.showing_document(&id)
                    && self.archive.attachments_seq.accepts(seq) =>
            {
                self.observe(result.as_ref().map_err(|error| *error));
                self.archive.attachments = match result {
                    Ok(files) => Load::Ready(files),
                    Err(error) => Load::Failed(error),
                };
            }
            Event::AttachmentTransfer(id, action, result)
                if self.archive.attachment_transfer.as_deref() == Some(id.as_str()) =>
            {
                self.archive.attachment_transfer = None;
                self.archive.transfer_label = None;
                if self.archive.showing_document(&id) {
                    self.observe(result);
                    self.archive.reload_message = Some(match result {
                        Ok(()) => Notice::new(
                            match action {
                                AttachmentAction::Upload => Key::AttachmentUploaded,
                                AttachmentAction::Download => Key::AttachmentSaved,
                                AttachmentAction::Delete => Key::AttachmentDeleted,
                            },
                            false,
                        ),
                        Err(NetError::Api(shared::ErrorCode::PayloadTooLarge)) => {
                            Notice::new(Key::AttachmentTooLarge, true)
                        }
                        Err(error) => Notice::new(error.key(), true),
                    });
                    if !matches!(action, AttachmentAction::Download) {
                        self.refresh_attachments();
                    }
                }
            }
            Event::GuestAvailability(server, Some(allowed)) if server == self.server.trim() => {
                self.guest_availability = Some((server, allowed));
            }
            Event::Health(result) if self.user.is_some() => self.observe(result),
            Event::SessionExpired if self.user.is_some() => {
                self.end_session(Some(Key::SessionExpired))
            }
            Event::WorkerUnavailable => self.worker_failed(),
            _ => {}
        }
    }

    fn observe<T>(&mut self, result: Result<T, NetError>) {
        match result {
            Ok(_) => {
                self.connection = Connection::Online;
                self.verified = true;
            }
            Err(error) if error.is_transport_failure() => self.connection = Connection::Offline,
            Err(_) => self.connection = Connection::Online,
        }
    }

    fn connecting_if_offline(&mut self) {
        if matches!(self.connection, Connection::Offline) {
            self.connection = Connection::Connecting;
        }
    }

    fn fetch_results(&mut self) {
        self.archive.debounce.clear();
        let seq = self.archive.result_seq.advance();
        let query = self.archive.query.trim();
        let department = self.archive.department.clone();
        let command = if query.is_empty() {
            Command::ListDocuments { seq, department }
        } else {
            Command::Search {
                seq,
                q: query.to_owned(),
                department,
            }
        };
        if self.send(command) {
            self.archive.begin_refresh(Instant::now());
            self.connecting_if_offline();
        }
    }

    fn query_changed(&mut self, now: Instant) {
        self.archive.selection.clear();
        self.archive.reselect = None;
        self.archive.scroll_to = Some(0);
        self.archive.result_seq.advance();
        self.archive.begin_refresh(now);
        if self.archive.query.trim().is_empty() {
            self.fetch_results();
        } else {
            self.archive.debounce.schedule(now);
        }
    }

    fn pins(&self) -> &[String] {
        self.user
            .as_ref()
            .and_then(|user| self.preferences.pins.get(&user.pin_scope))
            .map_or(&[], Vec::as_slice)
    }

    fn toggle_pin(&mut self, id: String) {
        let Some(user) = &self.user else { return };
        let pins = self
            .preferences
            .pins
            .entry(user.pin_scope.clone())
            .or_default();
        if let Some(index) = pins.iter().position(|pin| *pin == id) {
            pins.remove(index);
        } else {
            if pins.len() >= MAX_PINS {
                pins.remove(0);
            }
            pins.push(id);
        }
        if self.archive.query.trim().is_empty()
            && let Load::Ready(rows) = &mut self.archive.results
        {
            let selected = self
                .archive
                .selection
                .index()
                .and_then(|index| rows.get(index))
                .map(|row| row.meta.id.clone());
            rows.sort_by(|a, b| {
                pins.contains(&b.meta.id)
                    .cmp(&pins.contains(&a.meta.id))
                    .then_with(|| b.meta.updated.cmp(&a.meta.updated))
                    .then_with(|| a.meta.id.cmp(&b.meta.id))
            });
            if let Some(index) =
                selected.and_then(|id| rows.iter().position(|row| row.meta.id == id))
            {
                self.archive.selection.select(index);
            }
        }
    }

    fn open_row(&mut self, index: usize) {
        if let Load::Ready(rows) = &self.archive.results
            && let Some(row) = rows.get(index)
        {
            let id = row.meta.id.clone();
            self.archive.selection.select(index);
            self.open_document(id);
        }
    }

    fn open_document(&mut self, id: String) {
        if matches!(self.archive.document, Load::Ready(_) | Load::Loading)
            && self.archive.document_id.as_ref() == Some(&id)
        {
            return;
        }
        let seq = self.archive.document_seq.advance();
        if self.send(Command::OpenDocument {
            seq,
            id: id.clone(),
        }) {
            self.archive.document = Load::Loading;
            self.archive.document_id = Some(id);
            self.archive.attachments = Load::Empty;
            self.archive.attachments_seq.advance();
            self.archive.confirm_delete = None;
            self.attachment_dialog.invalidate();
            self.connecting_if_offline();
        }
    }

    fn refresh_attachments(&mut self) {
        if let Load::Ready(document) = &self.archive.document {
            let id = document.meta.id.clone();
            let seq = self.archive.attachments_seq.advance();
            if self.send(Command::Attachments { id, seq }) {
                self.archive.attachments = Load::Loading;
            }
        }
    }

    fn start_transfer(&mut self, id: String, command: Command) {
        if self.archive.attachment_transfer.is_some() {
            return;
        }
        let file_name = |path: &std::path::Path| {
            path.file_name()
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
        };
        let label = match &command {
            Command::UploadAttachment { path, .. } => Some((Key::UploadingFile, file_name(path))),
            Command::DownloadAttachment { name, .. } => Some((Key::SavingFile, name.clone())),
            Command::DeleteAttachment { name, .. } => Some((Key::DeletingFile, name.clone())),
            _ => None,
        };
        if self.send(command) {
            self.archive.attachment_transfer = Some(id);
            self.archive.transfer_label = label;
        }
    }

    fn handle_attachment_selection(&mut self) {
        let Some((selection, path)) = self.attachment_dialog.poll() else {
            return;
        };
        let dialog::Selection { id, name } = selection;
        if self.user.is_none() || !self.archive.showing_document(&id) {
            return;
        }
        let command = match name {
            Some(name) => Command::DownloadAttachment {
                id: id.clone(),
                name,
                path,
            },
            None if self
                .user
                .as_ref()
                .is_some_and(|user| user.info.role == Role::Staff) =>
            {
                Command::UploadAttachment {
                    id: id.clone(),
                    path,
                }
            }
            None => return,
        };
        self.start_transfer(id, command);
    }

    fn is_staff(&self) -> bool {
        self.user
            .as_ref()
            .is_some_and(|user| user.info.role == Role::Staff)
    }

    fn shortcuts_available(&self) -> bool {
        self.account.is_none() && self.editor.is_none() && self.archive.confirm_delete.is_none()
    }

    fn search_keys(&mut self, ctx: &Context, now: Instant) {
        let available = self.shortcuts_available();
        let (focus_search, key) = read_search_shortcuts(ctx, available);
        self.focus_search |= focus_search;
        if let Some(scroll) = read_viewer_keys(ctx, available, self.archive.query.is_empty()) {
            self.archive.viewer_scroll = Some(scroll);
        }
        let has_document = matches!(self.archive.document, Load::Ready(_));
        match read_editor_shortcut(ctx, available, self.is_staff(), has_document) {
            Some(EditorShortcut::New) => self.editor = Some(editor::Dialog::new(None)),
            Some(EditorShortcut::Edit) => {
                if let Load::Ready(document) = &self.archive.document {
                    self.editor = Some(editor::Dialog::new(Some(document)));
                }
            }
            None => {}
        }
        if let Some(key) = key {
            let count = match &self.archive.results {
                Load::Ready(rows) if !self.archive.refreshing() => rows.len(),
                _ => 0,
            };
            match self
                .archive
                .selection
                .handle(key, count, self.archive.query.trim().is_empty())
            {
                KeyAction::None => {}
                KeyAction::ScrollTo(index) => self.archive.scroll_to = Some(index),
                KeyAction::Open(index) => self.open_row(index),
                KeyAction::ClearQuery => {
                    let selected = match &self.archive.results {
                        Load::Ready(rows) => self
                            .archive
                            .selection
                            .index()
                            .and_then(|index| rows.get(index))
                            .map(|row| row.meta.id.clone()),
                        _ => None,
                    };
                    self.archive.query.clear();
                    self.query_changed(now);
                    self.archive.reselect = selected;
                    self.focus_search = true;
                }
                KeyAction::ClearSelection => {
                    self.archive.reselect = None;
                    self.archive.document_seq.advance();
                    self.archive.document = Load::Empty;
                    self.archive.document_id = None;
                    self.focus_search = true;
                }
            }
        }
    }

    fn busy_text(&self, lang: Lang) -> Option<String> {
        if self.archive.attachment_transfer.is_some()
            && let Some((key, name)) = &self.archive.transfer_label
        {
            Some(format!("{} {name}", t(lang, *key)))
        } else if self.attachment_dialog.busy() {
            Some(t(lang, Key::WaitingForDialog).to_owned())
        } else {
            None
        }
    }

    /// Shows the one toast: work in progress first, then the latest notice.
    fn toast(&mut self, ui: &Ui, lang: Lang, corner: egui::Pos2) {
        let now = Instant::now();
        let busy = self.busy_text(lang);
        let notice_active = self
            .archive
            .reload_message
            .as_ref()
            .is_some_and(|notice| notice.active(now));
        if let Some(expires) = self
            .archive
            .reload_message
            .as_ref()
            .and_then(|notice| notice.expires)
            && expires > now
        {
            ui.ctx().request_repaint_after(expires - now);
        }
        let modal_open = !self.shortcuts_available();
        let wanted = busy.is_some() || notice_active;
        let opacity = theme::animated_for(
            ui,
            egui::Id::unique("archive-notice"),
            wanted && !modal_open,
            TOAST_FADE_IN,
            TOAST_FADE_OUT,
        );
        if !wanted && opacity == 0.0 {
            self.archive.reload_message = None;
        }
        if opacity == 0.0 {
            return;
        }
        let (kind, text) = match (&busy, &self.archive.reload_message) {
            (Some(text), _) => (toast::Kind::Busy, text.clone()),
            (None, Some(notice)) => (
                if notice.error {
                    toast::Kind::Error
                } else {
                    toast::Kind::Info
                },
                t(lang, notice.key).to_owned(),
            ),
            (None, None) => return,
        };
        let toast = toast::Toast {
            kind,
            text: &text,
            opacity,
        };
        if toast::show(ui.ctx(), lang, corner, toast)
            && let Some(notice) = &mut self.archive.reload_message
        {
            notice.dismiss(now);
        }
    }

    fn archive_ui(&mut self, ui: &mut Ui, lang: Lang, frame: &eframe::Frame) {
        let staff = self.is_staff();
        let bar = search::bar(
            ui,
            lang,
            search::Bar {
                query: &mut self.archive.query,
                focus: std::mem::take(&mut self.focus_search),
                departments: &self.archive.departments,
                department: &mut self.archive.department,
                staff,
                reload_pending: self.archive.reload_pending,
            },
        );
        if bar.new_document && self.editor.is_none() && self.account.is_none() {
            self.editor = Some(editor::Dialog::new(None));
        }
        if bar.reload && self.send(Command::Reload) {
            self.archive.reload_pending = true;
            self.archive.reload_message = None;
        }
        if bar.department_changed {
            self.archive.selection.clear();
            self.archive.reselect = None;
            self.archive.scroll_to = Some(0);
            self.fetch_results();
        } else if bar.query_changed {
            let now = Instant::now();
            self.query_changed(now);
            if let Some(remaining) = self.archive.debounce.remaining(now) {
                ui.ctx().request_repaint_after(remaining);
            }
        }
        let scroll_to =
            if matches!(self.archive.results, Load::Ready(_)) && !self.archive.refreshing() {
                self.archive.scroll_to.take()
            } else {
                None
            };
        let actions = search::results(
            ui,
            lang,
            search::Results {
                load: &self.archive.results,
                recent: self.archive.query.trim().is_empty(),
                selected: self.archive.selection.index(),
                scroll_to,
                pins: self.pins(),
                waiting: self.archive.results_since.map(|since| since.elapsed()),
                width: self.preferences.results_width,
                filtered: self.archive.department.is_some(),
                guest: self
                    .user
                    .as_ref()
                    .is_some_and(|user| user.info.role == shared::Role::Guest),
            },
        );
        if let Some(width) = actions.width
            && self
                .preferences
                .results_width
                .is_none_or(|saved| (saved - width).abs() >= 1.0)
        {
            self.preferences.results_width = Some(width);
        }
        if actions.clear_search {
            self.archive.query.clear();
            self.query_changed(Instant::now());
            self.focus_search = true;
        }
        if actions.all_departments {
            self.archive.department = None;
            self.archive.selection.clear();
            self.archive.reselect = None;
            self.archive.scroll_to = Some(0);
            self.fetch_results();
        }
        if let Some(index) = actions.selected {
            self.open_row(index);
            self.focus_search = true;
            ui.ctx().request_repaint();
        }
        if actions.retry {
            self.fetch_results();
        }
        if let Some(id) = actions.pin {
            self.toggle_pin(id);
        }
        let pinned = self
            .archive
            .document_id
            .as_ref()
            .is_some_and(|id| self.pins().contains(id));
        let was_confirming = self.archive.confirm_delete.is_some();
        let action = viewer::show(
            ui,
            lang,
            &self.archive.document,
            &mut self.archive.markdown_cache,
            viewer::ViewState {
                version: self.archive.document_seq.current(),
                pinned,
                staff,
                attachments: &self.archive.attachments,
                busy: self.archive.attachment_transfer.is_some() || self.attachment_dialog.busy(),
                confirm_delete: &mut self.archive.confirm_delete,
                scroll: self.archive.viewer_scroll.take(),
            },
        );
        if was_confirming && self.archive.confirm_delete.is_none() {
            self.focus_search = true;
        }
        if let Some(id) = self.archive.document_id.clone() {
            match action {
                viewer::Action::Retry => self.open_document(id),
                viewer::Action::Pin => self.toggle_pin(id),
                viewer::Action::Edit => {
                    if self.account.is_none()
                        && let Load::Ready(document) = &self.archive.document
                    {
                        self.editor = Some(editor::Dialog::new(Some(document)));
                    }
                }
                viewer::Action::Print => {
                    if let Load::Ready(document) = &self.archive.document
                        && crate::print::open(&mut self.print_dir, lang, document).is_err()
                    {
                        self.archive.reload_message = Some(Notice::new(Key::PrintFailed, true));
                    }
                }
                viewer::Action::CopyReference => {
                    if let Load::Ready(document) = &self.archive.document {
                        ui.ctx()
                            .copy_text(viewer::reference(&document.meta.title, &id));
                        self.archive.reload_message =
                            Some(Notice::new(Key::ReferenceCopied, false));
                    }
                }
                viewer::Action::RetryAttachments => self.refresh_attachments(),
                viewer::Action::Attach | viewer::Action::SaveAttachment(_) => {
                    let name = match action {
                        viewer::Action::SaveAttachment(name) => Some(name),
                        _ => None,
                    };
                    let selection = dialog::Selection { id, name };
                    if self
                        .attachment_dialog
                        .start(frame, ui.ctx(), lang, selection)
                        .is_err()
                    {
                        self.archive.reload_message = Some(Notice::new(Key::AttachmentIo, true));
                    }
                }
                viewer::Action::DeleteAttachment(name) => {
                    let command = Command::DeleteAttachment {
                        id: id.clone(),
                        name,
                    };
                    self.start_transfer(id, command);
                }
                viewer::Action::None => {}
            }
        }
    }

    fn probe_guest(&mut self, ctx: &Context) {
        if !self.allow_guest_button || self.worker.is_none() {
            return;
        }
        let server = self.server.trim();
        let now = Instant::now();
        if self.probed_server.as_deref() != Some(server) {
            self.probed_server = Some(server.to_owned());
            self.probe_due = Some(now + Duration::from_millis(250));
        }
        if let Some(due) = self.probe_due {
            if now >= due {
                self.probe_due = Some(now + HEALTH_INTERVAL);
                ctx.request_repaint_after(HEALTH_INTERVAL);
                self.send(Command::Probe {
                    server: server.to_owned(),
                });
            } else {
                ctx.request_repaint_after(due - now);
            }
        }
    }

    fn login_ui(&mut self, ui: &mut Ui, lang: Lang) {
        let error = if let Some(config) = &self.config_error {
            Some((config.key(), Some(config.path())))
        } else {
            self.login_error.map(|key| {
                let path = matches!(key, Key::CaMissing | Key::CaInvalid)
                    .then_some(self.ca_path.as_path());
                (key, path)
            })
        };
        let guest_available = self.allow_guest_button
            && self
                .guest_availability
                .as_ref()
                .is_none_or(|(server, allowed)| server != self.server.trim() || *allowed);
        let action = login::show(
            ui,
            lang,
            login::View {
                server: &mut self.server,
                username: &mut self.username,
                password: &mut self.password,
                error,
                pending: self.login_pending,
                enabled: self.worker.is_some(),
                allow_guest_button: self.allow_guest_button,
                guest_available,
                focus: std::mem::take(&mut self.focus_login),
                icon: self.icon.as_ref(),
            },
            &mut self.login,
        );
        if let Some(action) = action {
            self.submit(action, ui.ctx());
        }
        self.probe_guest(ui.ctx());
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        let had_account_dialog = self.account.is_some();
        self.receive();
        self.handle_attachment_selection();
        if had_account_dialog && self.account.is_none() {
            accounts::clear_password_history(ctx);
        }
        if ctx.input(|input| input.viewport().close_requested())
            && self
                .editor
                .as_mut()
                .is_some_and(editor::Dialog::intercept_exit)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        if self.user.is_none() {
            return;
        }
        let now = Instant::now();
        self.search_keys(ctx, now);
        if self.archive.debounce.take_due(now) {
            self.fetch_results();
        }
        if let Some(remaining) = self.archive.debounce.remaining(now) {
            ctx.request_repaint_after(remaining);
        }
        if let Some(next) = self.next_health {
            let next = if now >= next && self.send(Command::Health) {
                let next = now + HEALTH_INTERVAL;
                self.next_health = Some(next);
                next
            } else {
                next
            };
            if self.user.is_some() {
                ctx.request_repaint_after(next.saturating_duration_since(now));
            }
        }
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        theme::track_input(ui.ctx());
        let status = status::show(
            ui,
            &mut self.preferences.lang,
            &mut self.preferences.reduce_motion,
            self.connection,
            self.verified,
            self.user.as_ref(),
        );
        let free = ui.available_rect_before_wrap();
        let toast_corner = egui::pos2(
            free.right() - theme::space::LG,
            free.bottom() - theme::space::LG,
        );
        if status.logout && self.editor.is_none() && self.send(Command::Logout) {
            self.end_session(None);
        }
        if status.retry && self.user.is_some() && self.send(Command::Health) {
            self.connection = Connection::Connecting;
            self.next_health = Some(Instant::now() + HEALTH_INTERVAL);
        }
        let lang = self.preferences.lang;
        let warning =
            should_show_password_warning(self.user.as_ref(), self.password_warning_dismissed);
        let warning_opacity = theme::animated(ui, egui::Id::unique("default-password"), warning);
        if self.user.is_none() {
            theme::animated_for(ui, egui::Id::unique("archive-notice"), false, 0.0, 0.0);
        }
        if let Some(user) = &self.user {
            if self.account.is_none() && self.editor.is_none() {
                if status.profile {
                    self.account = Some(accounts::Dialog::profile(user.info.display_name.clone()));
                } else if status.admin && self.send(Command::Accounts(AccountsCommand::List)) {
                    self.account = Some(accounts::Dialog::users());
                }
            }
            if warning_opacity > 0.0 {
                let mut manage = false;
                egui::Panel::top("default-password")
                    .resizable(false)
                    .frame(
                        Frame::new()
                            .fill(theme::ERROR_BG)
                            .inner_margin(theme::pad(theme::space::LG, theme::space::SM)),
                    )
                    .show(ui, |ui| {
                        ui.multiply_opacity(warning_opacity);
                        ui.horizontal(|ui| {
                            ui.label(icons::glyph(icons::WARNING, theme::ICON_MD, theme::WARNING));
                            ui.label(t(lang, Key::DefaultPassword));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let size = egui::vec2(0.0, theme::CONTROL);
                                    if ui
                                        .add(
                                            egui::Button::new(t(lang, Key::Dismiss)).min_size(size),
                                        )
                                        .clicked()
                                    {
                                        self.password_warning_dismissed = true;
                                    }
                                    manage = ui
                                        .add(egui::Button::new(t(lang, Key::Users)).min_size(size))
                                        .clicked();
                                },
                            );
                        });
                    });
                if manage
                    && self.account.is_none()
                    && self.editor.is_none()
                    && self.send(Command::Accounts(AccountsCommand::List))
                {
                    self.account = Some(accounts::Dialog::users());
                }
            }
            self.archive_ui(ui, lang, frame);
            if let Some(action) = self
                .account
                .as_mut()
                .zip(self.user.as_ref())
                .and_then(|(dialog, user)| dialog.show(ui.ctx(), lang, &user.info.username))
            {
                match action {
                    accounts::Action::Close => self.account = None,
                    accounts::Action::Send(command) => {
                        self.send(Command::Accounts(command));
                    }
                }
            }
        } else {
            egui::CentralPanel::default()
                .frame(Frame::new().fill(theme::BG))
                .show(ui, |ui| {
                    self.login_ui(ui, lang);
                });
        }
        let connected = self.user.is_some() && self.worker.is_some();
        if let Some(action) = self
            .editor
            .as_mut()
            .and_then(|editor| editor.show(ui.ctx(), lang, connected, &self.archive.departments))
        {
            match action {
                editor::Action::Close => self.editor = None,
                editor::Action::Exit => {
                    self.editor = None;
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
                editor::Action::Reload(id) => {
                    let seq = self.archive.document_seq.advance();
                    self.send(Command::OpenDocument { seq, id });
                }
                editor::Action::Save(save) => {
                    self.send(Command::SaveDocument(save));
                }
            }
        }
        if let Some(account) = &self.account {
            self.account_opener = account.opener();
        } else if let Some(opener) = self.account_opener.take()
            && self.user.is_some()
        {
            ui.ctx().memory_mut(|memory| memory.request_focus(opener));
        }
        if let Some(editor) = &self.editor {
            self.editor_opener = editor.opener();
        } else if let Some(opener) = self.editor_opener.take()
            && self.user.is_some()
        {
            ui.ctx().memory_mut(|memory| memory.request_focus(opener));
        }
        if self.user.is_some() {
            self.toast(ui, lang, toast_corner);
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, PREFERENCES, &self.preferences);
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }
}

fn read_search_shortcuts(ctx: &Context, available: bool) -> (bool, Option<SearchKey>) {
    if !available || egui::Popup::is_any_open(ctx) {
        return (false, None);
    }
    let focus_search = ctx.input_mut(|input| input.consume_key(Modifiers::CTRL, EguiKey::K));
    let focus = ctx.memory(|memory| memory.focused());
    let query_focused = focus.is_none() || focus == Some(search::input_id());
    if !query_focused && ctx.text_edit_focused() {
        return (focus_search, None);
    }
    let key = ctx.input_mut(|input| {
        if input.consume_key(Modifiers::NONE, EguiKey::Escape) {
            return Some(SearchKey::Escape);
        }
        for (key, action) in [
            (EguiKey::ArrowUp, SearchKey::Up),
            (EguiKey::ArrowDown, SearchKey::Down),
        ] {
            if input.consume_key(Modifiers::NONE, key) {
                return Some(action);
            }
        }
        if query_focused && input.consume_key(Modifiers::NONE, EguiKey::Enter) {
            return Some(SearchKey::Enter);
        }
        None
    });
    (focus_search, key)
}

enum EditorShortcut {
    New,
    Edit,
}

/// Ctrl+N opens a new document, Ctrl+E the one on screen. Both need staff and no open dialog or menu.
fn read_editor_shortcut(
    ctx: &Context,
    available: bool,
    staff: bool,
    has_document: bool,
) -> Option<EditorShortcut> {
    if !available || !staff || egui::Popup::is_any_open(ctx) {
        return None;
    }
    // On macOS Ctrl+N and Ctrl+E move the caret inside text fields.
    if ctx.os() == egui::os::OperatingSystem::Mac && ctx.text_edit_focused() {
        return None;
    }
    ctx.input_mut(|input| {
        if input.consume_key(Modifiers::CTRL, EguiKey::N) {
            Some(EditorShortcut::New)
        } else if has_document && input.consume_key(Modifiers::CTRL, EguiKey::E) {
            Some(EditorShortcut::Edit)
        } else {
            None
        }
    })
}

/// PageUp and PageDown always scroll the viewer. Home and End do too, unless a
/// non-empty search field needs them for the caret. Ctrl+Home and Ctrl+End always do.
fn read_viewer_keys(ctx: &Context, available: bool, query_empty: bool) -> Option<viewer::Scroll> {
    if !available || egui::Popup::is_any_open(ctx) {
        return None;
    }
    let focus = ctx.memory(|memory| memory.focused());
    let in_search = focus == Some(search::input_id());
    if focus.is_some() && !in_search && ctx.text_edit_focused() {
        return None;
    }
    let edges = query_empty || !in_search;
    ctx.input_mut(|input| {
        [
            (Modifiers::CTRL, EguiKey::Home, viewer::Scroll::Top, true),
            (Modifiers::CTRL, EguiKey::End, viewer::Scroll::Bottom, true),
            (
                Modifiers::NONE,
                EguiKey::PageUp,
                viewer::Scroll::PageUp,
                true,
            ),
            (
                Modifiers::NONE,
                EguiKey::PageDown,
                viewer::Scroll::PageDown,
                true,
            ),
            (Modifiers::NONE, EguiKey::Home, viewer::Scroll::Top, edges),
            (Modifiers::NONE, EguiKey::End, viewer::Scroll::Bottom, edges),
        ]
        .into_iter()
        .filter(|(.., allowed)| *allowed)
        .find_map(|(modifiers, key, scroll, _)| input.consume_key(modifiers, key).then_some(scroll))
    })
}

fn should_show_password_warning(user: Option<&User>, dismissed: bool) -> bool {
    !dismissed && user.is_some_and(|user| user.info.admin && user.info.default_password)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::Storage;

    struct PreferencesStorage(Option<String>);

    impl Storage for PreferencesStorage {
        fn get_string(&self, key: &str) -> Option<String> {
            assert_eq!(key, PREFERENCES);
            self.0.clone()
        }

        fn set_string(&mut self, key: &str, value: String) {
            assert_eq!(key, PREFERENCES);
            self.0 = Some(value);
        }

        fn remove_string(&mut self, key: &str) {
            assert_eq!(key, PREFERENCES);
            self.0 = None;
        }

        fn flush(&mut self) {}
    }

    #[test]
    fn attachment_results_only_apply_to_the_visible_document() {
        let document: Document = serde_json::from_value(serde_json::json!({
            "meta": {"id":"open","title":"Guide","department":"Operations","tags":[],"access":"public","updated":"2026-02-02"},
            "body":""
        })).unwrap();
        let mut archive = Archive {
            document_id: Some(document.meta.id.clone()),
            document: Load::Ready(document),
            ..Archive::default()
        };
        assert!(archive.showing_document("open"));
        assert!(!archive.showing_document("other"));
        archive.document = Load::Loading;
        assert!(!archive.showing_document("open"));
    }

    #[test]
    fn editor_blocks_global_shortcuts_without_consuming_text_input() {
        let context = Context::default();
        let key = |key, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let input = egui::RawInput {
            events: vec![
                key(EguiKey::K, Modifiers::CTRL),
                key(EguiKey::ArrowUp, Modifiers::NONE),
                key(EguiKey::ArrowDown, Modifiers::NONE),
                key(EguiKey::Escape, Modifiers::NONE),
            ],
            ..Default::default()
        };
        let mut output = context.run_ui(input, |ui| {
            let ctx = ui.ctx();
            let (focus, key) = read_search_shortcuts(ctx, false);
            assert!(!focus);
            assert!(key.is_none());
            let (focus, key) = read_search_shortcuts(ctx, true);
            assert!(focus);
            assert!(matches!(key, Some(SearchKey::Escape)));
            assert!(ctx.input_mut(|i| i.consume_key(Modifiers::NONE, EguiKey::ArrowUp)));
            assert!(ctx.input_mut(|i| i.consume_key(Modifiers::NONE, EguiKey::ArrowDown)));
        });
        output.textures_delta.clear();
    }

    #[test]
    fn search_shortcut_leaves_focus_with_an_open_popup() {
        let context = Context::default();
        let mut output = context.run_ui(
            egui::RawInput {
                events: vec![egui::Event::Key {
                    key: EguiKey::K,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::CTRL,
                }],
                ..Default::default()
            },
            |ui| {
                let ctx = ui.ctx();
                egui::Popup::open_id(ctx, egui::Id::unique("open-department-menu"));
                let (focus_search, navigation) = read_search_shortcuts(ctx, true);
                assert!(!focus_search);
                assert!(navigation.is_none());
                assert!(ctx.input_mut(|input| input.consume_key(Modifiers::CTRL, EguiKey::K)));
            },
        );
        output.textures_delta.clear();
    }

    #[test]
    fn editor_shortcuts_need_staff_and_no_open_modal() {
        let context = Context::default();
        let ctrl = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::CTRL,
        };
        let read = |events, available, staff, has_document| {
            let mut found = None;
            let mut output = context.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| found = read_editor_shortcut(ui.ctx(), available, staff, has_document),
            );
            output.textures_delta.clear();
            found
        };

        assert!(matches!(
            read(vec![ctrl(EguiKey::N)], true, true, false),
            Some(EditorShortcut::New)
        ));
        assert!(read(vec![ctrl(EguiKey::N)], true, false, false).is_none());
        assert!(read(vec![ctrl(EguiKey::N)], false, true, false).is_none());
        assert!(matches!(
            read(vec![ctrl(EguiKey::E)], true, true, true),
            Some(EditorShortcut::Edit)
        ));
        assert!(read(vec![ctrl(EguiKey::E)], true, true, false).is_none());
        assert!(read(vec![ctrl(EguiKey::E)], true, false, true).is_none());
    }

    #[test]
    fn editor_shortcuts_leave_keys_to_an_open_popup() {
        for key in [EguiKey::N, EguiKey::E] {
            let context = Context::default();
            let mut output = context.run_ui(
                egui::RawInput {
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::CTRL,
                    }],
                    ..Default::default()
                },
                |ui| {
                    let ctx = ui.ctx();
                    egui::Popup::open_id(ctx, egui::Id::unique("open-department-menu"));
                    assert!(read_editor_shortcut(ctx, true, true, true).is_none());
                    assert!(ctx.input_mut(|input| input.consume_key(Modifiers::CTRL, key)));
                },
            );
            output.textures_delta.clear();
        }
    }

    #[test]
    fn editor_shortcuts_leave_mac_caret_keys_to_a_focused_field() {
        let ctrl = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::CTRL,
        };
        let read = |os, events: Vec<egui::Event>| {
            let context = Context::default();
            context.set_os(os);
            let mut text = String::from("soup");
            let mut found = None;
            let mut left = 0;
            for events in [vec![], events] {
                let mut output = context.run_ui(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        let response =
                            ui.add(egui::TextEdit::singleline(&mut text).id(search::input_id()));
                        response.request_focus();
                        found = read_editor_shortcut(ui.ctx(), true, true, true);
                        left = ui.input(|input| {
                            input
                                .events
                                .iter()
                                .filter(|event| matches!(event, egui::Event::Key { .. }))
                                .count()
                        });
                    },
                );
                output.textures_delta.clear();
            }
            (found, left)
        };

        let mac = egui::os::OperatingSystem::Mac;
        let windows = egui::os::OperatingSystem::Windows;
        for key in [EguiKey::N, EguiKey::E] {
            let (found, left) = read(mac, vec![ctrl(key)]);
            assert!(found.is_none());
            assert_eq!(left, 1, "the field keeps the key");
        }
        assert!(matches!(
            read(windows, vec![ctrl(EguiKey::N)]).0,
            Some(EditorShortcut::New)
        ));
    }

    #[test]
    fn page_keys_reach_the_viewer_while_search_has_focus() {
        let context = Context::default();
        let key = |key, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let mut text = String::from("soup");
        let mut frame = |events: Vec<egui::Event>, query_empty: bool| {
            let mut found = None;
            let mut output = context.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    found = read_viewer_keys(ui.ctx(), true, query_empty);
                    let field =
                        ui.add(egui::TextEdit::singleline(&mut text).id(search::input_id()));
                    field.request_focus();
                },
            );
            output.textures_delta.clear();
            found
        };
        frame(vec![], false);
        assert_eq!(
            frame(vec![key(EguiKey::PageDown, Modifiers::NONE)], false),
            Some(viewer::Scroll::PageDown)
        );
        assert_eq!(
            frame(vec![key(EguiKey::PageUp, Modifiers::NONE)], false),
            Some(viewer::Scroll::PageUp)
        );
        // The caret needs Home and End while the field holds text.
        assert_eq!(frame(vec![key(EguiKey::End, Modifiers::NONE)], false), None);
        assert_eq!(
            frame(vec![key(EguiKey::Home, Modifiers::NONE)], false),
            None
        );
        assert_eq!(
            frame(vec![key(EguiKey::End, Modifiers::CTRL)], false),
            Some(viewer::Scroll::Bottom)
        );
        assert_eq!(
            frame(vec![key(EguiKey::Home, Modifiers::CTRL)], false),
            Some(viewer::Scroll::Top)
        );
        assert_eq!(
            frame(vec![key(EguiKey::End, Modifiers::NONE)], true),
            Some(viewer::Scroll::Bottom)
        );
        assert_eq!(
            read_viewer_keys(&context, false, true),
            None,
            "a modal blocks the keys"
        );
    }

    #[test]
    fn pins_and_motion_survive_restart_with_separate_account_scopes() {
        let mut storage = PreferencesStorage(None);
        let (_, mut preferences) = startup_settings(None, Some(&storage), Lang::En);
        preferences.pins.insert(
            "archive-account-one".to_owned(),
            vec!["document-one".to_owned()],
        );
        preferences.pins.insert(
            "archive-account-two".to_owned(),
            vec!["document-two".to_owned()],
        );
        preferences.reduce_motion = true;
        eframe::set_value(&mut storage, PREFERENCES, &preferences);
        let (_, reopened) = startup_settings(None, Some(&storage), Lang::Pt);
        assert_eq!(reopened.pins, preferences.pins);
        assert!(reopened.reduce_motion);
        assert_eq!(reopened.lang, Lang::En);
    }

    #[test]
    fn results_width_is_saved_and_older_preferences_still_load() {
        let mut storage = PreferencesStorage(Some("(lang:Pt)".to_owned()));
        let (_, mut preferences) = startup_settings(None, Some(&storage), Lang::En);
        assert_eq!(preferences.lang, Lang::Pt);
        assert_eq!(preferences.results_width, None);
        preferences.results_width = Some(412.0);
        eframe::set_value(&mut storage, PREFERENCES, &preferences);
        let (_, reopened) = startup_settings(None, Some(&storage), Lang::En);
        assert_eq!(reopened.results_width, Some(412.0));
    }

    #[test]
    fn config_wins_over_legacy_preferences_and_only_language_is_saved() {
        let mut storage = PreferencesStorage(Some(
            r#"(server_url:"https://old:8443",username:"previous",lang:En)"#.to_owned(),
        ));
        let mut config = ClientConfig {
            server_url: "https://configured:8443".into(),
            ca_path: PathBuf::new(),
            locale: Some("pt-BR".into()),
            allow_guest_button: true,
        };
        let (server, preferences) = startup_settings(Some(&config), Some(&storage), Lang::En);
        assert_eq!(server, config.server_url);
        assert_eq!(preferences.lang, Lang::Pt);
        config.locale = None;
        let (_, saved) = startup_settings(Some(&config), Some(&storage), Lang::Pt);
        assert_eq!(saved.lang, Lang::En);

        eframe::set_value(&mut storage, PREFERENCES, &preferences);
        assert_eq!(
            storage.get_string(PREFERENCES).as_deref(),
            Some("(lang:Pt,reduce_motion:false)")
        );
    }

    fn sample_row(title: &str) -> ResultRow {
        let meta = serde_json::from_value(serde_json::json!({
            "id": title.to_lowercase(),
            "title": title,
            "department": "Operations",
            "tags": [],
            "access": "public",
            "updated": "2026-02-02"
        }))
        .unwrap();
        ResultRow {
            meta,
            snippet: None,
            highlight: None,
        }
    }

    #[test]
    fn info_notices_expire_after_four_seconds_and_errors_stay_until_dismissed() {
        let start = Instant::now();
        let info = Notice::at(Key::DocumentSaved, false, start);
        assert!(info.active(start));
        assert!(info.active(start + Duration::from_millis(3900)));
        assert!(!info.active(start + Duration::from_millis(4100)));

        let mut error = Notice::at(Key::ServerError, true, start);
        assert!(error.expires.is_none());
        assert!(error.active(start + Duration::from_secs(3600)));
        error.dismiss(start + Duration::from_secs(10));
        assert!(error.active(start + Duration::from_secs(9)));
        assert!(!error.active(start + Duration::from_secs(11)));
    }

    #[test]
    fn a_refresh_keeps_the_rows_and_a_cold_load_does_not() {
        let now = Instant::now();
        let mut archive = Archive {
            results: Load::Ready(vec![sample_row("Opening"), sample_row("Closing")]),
            ..Archive::default()
        };
        archive.begin_refresh(now);
        assert!(archive.refreshing());
        assert!(matches!(&archive.results, Load::Ready(rows) if rows.len() == 2));

        archive.begin_refresh(now + Duration::from_secs(1));
        assert_eq!(archive.results_since, Some(now));

        let mut cold = Archive::default();
        cold.begin_refresh(now);
        assert!(matches!(cold.results, Load::Loading));
        let mut failed = Archive {
            results: Load::Failed(NetError::Timeout),
            ..Archive::default()
        };
        failed.begin_refresh(now);
        assert!(matches!(failed.results, Load::Loading));
    }
}
