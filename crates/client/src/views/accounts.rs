use eframe::egui::{
    self, Align, Context, Frame, Id, Layout, RichText, Role as AccessRole, ScrollArea, Sense,
    Stroke, TextEdit, Ui, WidgetInfo, vec2,
};
use shared::{
    ChangePassword, CreateUser, ResetPassword, Role, UpdateProfile, UpdateUser, UserSummary,
};
use zeroize::Zeroizing;

use crate::i18n::{Key, Lang, t};
use crate::net::{AccountsCommand, AccountsReply, NetError};
use crate::views::viewer;
use crate::{icons, theme};

const MODAL_MIN_WIDTH: f32 = 540.0;
const MODAL_MAX_WIDTH: f32 = 720.0;
const MODAL_FRACTION: f32 = 0.85;
const NAME_LIMIT: usize = 60;
const USERNAME_LIMIT: usize = 32;
const USERNAME_MIN: usize = 3;
const PASSWORD_RANGE: std::ops::RangeInclusive<usize> = 10..=128;
const RESERVED_USERNAME: &str = "guest";

const USERNAME: &str = "account-username";
const NAME: &str = "account-name";
const CURRENT: &str = "current-user-password";
const NEW_PROFILE: &str = "new-user-password";
const CREATE_PASSWORD: &str = "create-user-password";
const RESET_PASSWORD: &str = "reset-user-password";

pub enum Action {
    Close,
    Send(AccountsCommand),
}

pub struct Dialog {
    page: Page,
    users: Vec<UserSummary>,
    pending: bool,
    notice: Option<(Key, bool)>,
    /// Password fields show their text. Resets on submit, close and page change.
    reveal: bool,
    focus: Option<&'static str>,
    errors: Errors,
    discard: bool,
    keep_focus: bool,
    opener: Option<Id>,
    opener_seen: bool,
}

enum Page {
    Profile {
        name: String,
        current: Zeroizing<String>,
        new: Zeroizing<String>,
    },
    Users,
    Create(CreateUser),
    Edit {
        original: UserSummary,
        data: UserSummary,
    },
    Reset(String, Zeroizing<String>),
}

/// One message per field, cleared when that field is edited.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Errors {
    username: Option<Key>,
    name: Option<Key>,
    current: Option<Key>,
    password: Option<Key>,
}

impl Errors {
    fn any(&self) -> bool {
        *self != Self::default()
    }
}

#[derive(Default)]
struct Out {
    command: Option<AccountsCommand>,
    submit: bool,
    back: bool,
    close: bool,
    new_account: bool,
}

struct Env<'a> {
    lang: Lang,
    focus: &'a mut Option<&'static str>,
    reveal: &'a mut bool,
}

struct Input<'a> {
    label: &'a str,
    helper: &'a str,
    id: &'static str,
}

/// Width of the whole modal for a window of this width.
pub fn dialog_width(window: f32) -> f32 {
    (window * MODAL_FRACTION)
        .clamp(MODAL_MIN_WIDTH, MODAL_MAX_WIDTH)
        .min(window)
}

fn first_focus(page: &Page) -> Option<&'static str> {
    match page {
        Page::Users => None,
        Page::Profile { .. } | Page::Edit { .. } => Some(NAME),
        Page::Create(_) => Some(USERNAME),
        Page::Reset(..) => Some(RESET_PASSWORD),
    }
}

fn password_id(page: &Page) -> &'static str {
    match page {
        Page::Create(_) => CREATE_PASSWORD,
        Page::Reset(..) => RESET_PASSWORD,
        _ => NEW_PROFILE,
    }
}

fn check_username(value: &str) -> Option<Key> {
    let value = value.trim();
    let valid = (USERNAME_MIN..=USERNAME_LIMIT).contains(&value.len())
        && value.starts_with(|ch: char| ch.is_ascii_alphanumeric())
        && value
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'-' | b'_' | b'.'))
        && !value.eq_ignore_ascii_case(RESERVED_USERNAME);
    (!valid).then_some(Key::UsernameInvalid)
}

fn check_name(value: &str) -> Option<Key> {
    let count = value.trim().chars().count();
    (!(1..=NAME_LIMIT).contains(&count) || value.chars().any(char::is_control))
        .then_some(Key::NameInvalid)
}

fn check_password(value: &str) -> Option<Key> {
    (!PASSWORD_RANGE.contains(&value.chars().count())).then_some(Key::PasswordLength)
}

impl Dialog {
    pub fn profile(name: String) -> Self {
        Self::new(Page::Profile {
            name,
            current: Default::default(),
            new: Default::default(),
        })
    }

    pub fn users() -> Self {
        let mut dialog = Self::new(Page::Users);
        dialog.pending = true;
        dialog
    }

    fn new(page: Page) -> Self {
        Self {
            focus: first_focus(&page),
            page,
            users: Vec::new(),
            pending: false,
            notice: None,
            reveal: false,
            errors: Errors::default(),
            discard: false,
            keep_focus: false,
            opener: None,
            opener_seen: false,
        }
    }

    /// Widget that had focus when the dialog opened.
    pub fn opener(&self) -> Option<Id> {
        self.opener
    }

    fn go(&mut self, page: Page) {
        self.focus = first_focus(&page);
        self.page = page;
        self.reveal = false;
        self.errors = Errors::default();
        self.discard = false;
        self.notice = None;
    }

    pub fn resolve(&mut self, result: Result<AccountsReply, NetError>) {
        self.pending = false;
        let notice = match result {
            Ok(AccountsReply::List(users)) => {
                self.users = users;
                None
            }
            Ok(AccountsReply::User(user)) => {
                self.users.retain(|entry| entry.username != user.username);
                self.users.push(user);
                self.users.sort_by(|a, b| a.username.cmp(&b.username));
                self.go(Page::Users);
                Some((Key::Saved, false))
            }
            Ok(AccountsReply::Reset) => {
                self.go(Page::Users);
                Some((Key::PasswordChanged, false))
            }
            Ok(AccountsReply::PasswordChanged) => Some((Key::PasswordChanged, false)),
            Ok(AccountsReply::Profile(info)) => {
                // Typed passwords stay in their fields.
                if let Page::Profile { name, .. } = &mut self.page {
                    *name = info.display_name;
                } else {
                    self.go(Self::profile(info.display_name).page);
                }
                Some((Key::Saved, false))
            }
            Ok(AccountsReply::Changed(_)) => None,
            Err(NetError::Api(shared::ErrorCode::Conflict)) => match self.page {
                Page::Create(_) => {
                    self.errors.username = Some(Key::DuplicateUser);
                    self.focus = Some(USERNAME);
                    None
                }
                Page::Edit { .. } => Some((Key::LastAdmin, true)),
                _ => Some((Key::Conflict, true)),
            },
            Err(error) => Some((error.key(), true)),
        };
        self.notice = notice;
    }

    pub fn show(&mut self, ctx: &Context, lang: Lang, username: &str) -> Option<Action> {
        if !self.opener_seen {
            self.opener = ctx.memory(|memory| memory.focused());
            self.opener_seen = true;
        }
        let window = ctx.content_rect().size();
        let width = dialog_width(window.x);
        let margin = theme::space::XL * 2.0;
        let response = theme::modal(Id::unique("account-dialog")).show(ctx, |ui| {
            ui.set_width(width - margin);
            let mut out = Out::default();
            self.header(ui, lang, &mut out);
            ui.add_enabled_ui(!self.pending && !self.discard, |ui| {
                ScrollArea::vertical()
                    .max_height(window.y * 0.62)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = theme::space::MD;
                        self.body(ui, lang, username, &mut out);
                    });
            });
            if let Some((key, error)) = self.notice {
                ui.label(if error {
                    icons::label(icons::WARNING, t(lang, key), theme::text::UI, theme::ERROR)
                } else {
                    RichText::new(t(lang, key)).color(theme::MUTED).into()
                });
            }
            viewer::hairline(ui);
            self.footer(ui, lang, &mut out);
            out
        });
        let dismiss = !self.pending && response.should_close();
        let mut out = response.inner;
        if dismiss {
            if self.discard {
                self.discard = false;
            } else if matches!(self.page, Page::Users | Page::Profile { .. }) {
                out.close = true;
            } else {
                out.back = true;
            }
        }
        if out.new_account {
            self.go(Page::Create(CreateUser {
                username: String::new(),
                display_name: String::new(),
                role: Role::Guest,
                admin: false,
                password: Default::default(),
            }));
        }
        if out.back {
            self.request_back(ctx);
        }
        if out.submit {
            out.command = self.submit();
        }
        if let Some(command) = out.command {
            self.notice = None;
            self.pending = true;
            self.reveal = false;
            clear_password_history(ctx);
            return Some(Action::Send(command));
        }
        if !self.pending && out.close {
            self.reveal = false;
            clear_password_history(ctx);
            return Some(Action::Close);
        }
        None
    }

    /// Returns to the list, or asks first when the page holds unsaved input.
    fn request_back(&mut self, ctx: &Context) {
        if self.dirty() {
            self.discard = true;
            self.keep_focus = true;
        } else {
            clear_password_history(ctx);
            self.go(Page::Users);
        }
    }

    fn title(&self) -> Key {
        match self.page {
            Page::Profile { .. } => Key::Profile,
            Page::Users => Key::Users,
            Page::Create(_) => Key::NewUser,
            Page::Edit { .. } => Key::Edit,
            Page::Reset(..) => Key::ResetPassword,
        }
    }

    fn header(&self, ui: &mut Ui, lang: Lang, out: &mut Out) {
        let title = t(lang, self.title());
        match self.page {
            Page::Users => {
                ui.horizontal(|ui| {
                    ui.heading(title);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        out.new_account =
                            theme::primary_button(ui, t(lang, Key::NewUser), !self.pending)
                                .clicked();
                    });
                });
            }
            Page::Profile { .. } => {
                ui.heading(title);
            }
            _ => {
                ui.horizontal(|ui| {
                    let back = icons::icon_button(
                        ui,
                        icons::BACK,
                        t(lang, Key::Back),
                        !self.pending && !self.discard,
                    );
                    out.back = back.clicked();
                    let crumb = |text: &str| {
                        RichText::new(text)
                            .color(theme::MUTED)
                            .size(theme::text::SUBHEAD)
                    };
                    ui.label(crumb(t(lang, Key::Users)));
                    ui.label(crumb("›"));
                    ui.heading(title);
                });
            }
        }
    }

    fn footer(&mut self, ui: &mut Ui, lang: Lang, out: &mut Out) {
        if self.discard {
            match theme::discard_bar(ui, lang, &mut self.keep_focus) {
                Some(true) => {
                    self.discard = false;
                    clear_password_history(ui.ctx());
                    self.go(Page::Users);
                }
                Some(false) => self.discard = false,
                None => {}
            }
            return;
        }
        let idle = !self.pending;
        let row = vec2(ui.available_width(), theme::CONTROL);
        ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
            let (primary, danger) = match self.page {
                Page::Users => (None, false),
                Page::Profile { .. } | Page::Edit { .. } => (Some(Key::Save), false),
                Page::Create(_) => (Some(Key::Create), false),
                Page::Reset(..) => (Some(Key::ResetPassword), true),
            };
            if let Some(key) = primary {
                let text = t(lang, key);
                let button = if danger {
                    theme::danger_button(ui, text, idle)
                } else {
                    theme::primary_button(ui, text, idle)
                };
                out.submit = button.clicked();
            }
            let (key, leave) = match self.page {
                Page::Users | Page::Profile { .. } => (Key::Close, true),
                _ => (Key::Cancel, false),
            };
            if theme::plain_button(ui, t(lang, key), idle).clicked() {
                if leave {
                    out.close = true;
                } else {
                    out.back = true;
                }
            }
            if self.pending {
                theme::spinner(ui, theme::ICON_MD);
            }
        });
    }

    fn dirty(&self) -> bool {
        match &self.page {
            Page::Create(data) => {
                !data.username.is_empty()
                    || !data.display_name.is_empty()
                    || data.role != Role::Guest
                    || data.admin
                    || !data.password.is_empty()
            }
            Page::Edit { original, data } => {
                data.display_name != original.display_name
                    || data.role != original.role
                    || data.admin != original.admin
                    || data.disabled != original.disabled
            }
            _ => false,
        }
    }

    /// Checks the page and builds its command. Passwords leave their fields only here.
    fn submit(&mut self) -> Option<AccountsCommand> {
        let mut errors = Errors::default();
        match &self.page {
            Page::Create(data) => {
                errors.username = check_username(&data.username);
                errors.name = check_name(&data.display_name);
                errors.password = check_password(&data.password);
            }
            Page::Edit { data, .. } => errors.name = check_name(&data.display_name),
            Page::Reset(_, new) => errors.password = check_password(new),
            Page::Profile { name, .. } => errors.name = check_name(name),
            Page::Users => return None,
        }
        if errors.any() {
            self.focus = [
                (errors.username, USERNAME),
                (errors.name, NAME),
                (errors.password, password_id(&self.page)),
            ]
            .into_iter()
            .find_map(|(error, id)| error.map(|_| id));
            self.errors = errors;
            return None;
        }
        self.errors = Errors::default();
        self.reveal = false;
        Some(match &mut self.page {
            Page::Create(data) => AccountsCommand::Create(CreateUser {
                username: data.username.clone(),
                display_name: data.display_name.clone(),
                role: data.role,
                admin: data.admin,
                password: std::mem::take(&mut data.password),
            }),
            Page::Edit { data, .. } => AccountsCommand::Update(
                data.username.clone(),
                UpdateUser {
                    display_name: Some(data.display_name.clone()),
                    role: Some(data.role),
                    admin: Some(data.admin),
                    disabled: Some(data.disabled),
                },
            ),
            Page::Reset(username, new) => AccountsCommand::Reset(
                username.clone(),
                ResetPassword {
                    password: std::mem::take(new),
                },
            ),
            Page::Profile { name, .. } => AccountsCommand::Profile(UpdateProfile {
                display_name: name.clone(),
            }),
            Page::Users => return None,
        })
    }

    fn change_password(&mut self) -> Option<AccountsCommand> {
        let Page::Profile { current, new, .. } = &mut self.page else {
            return None;
        };
        let errors = Errors {
            current: current.is_empty().then_some(Key::CurrentPasswordRequired),
            password: check_password(new),
            ..Errors::default()
        };
        if errors.any() {
            self.focus = Some(if errors.current.is_some() {
                CURRENT
            } else {
                NEW_PROFILE
            });
            self.errors = errors;
            return None;
        }
        self.errors = Errors::default();
        self.reveal = false;
        Some(AccountsCommand::Change(ChangePassword {
            current: std::mem::take(current),
            new: std::mem::take(new),
        }))
    }

    fn body(&mut self, ui: &mut Ui, lang: Lang, username: &str, out: &mut Out) {
        let Self {
            page,
            users,
            pending,
            focus,
            reveal,
            errors,
            ..
        } = self;
        let mut env = Env {
            lang,
            focus,
            reveal,
        };
        let mut change = false;
        let mut next = None;
        match page {
            Page::Users => {
                if users.is_empty() && !*pending {
                    ui.label(t(lang, Key::NoAccounts));
                    if ui.button(t(lang, Key::Retry)).clicked() {
                        out.command = Some(AccountsCommand::List);
                    }
                } else {
                    next = user_table(ui, lang, users, username);
                }
            }
            Page::Create(data) => {
                let input = Input {
                    label: t(lang, Key::Username),
                    helper: t(lang, Key::UsernameRules),
                    id: USERNAME,
                };
                text_field(
                    ui,
                    &mut env,
                    input,
                    &mut errors.username,
                    &mut data.username,
                    USERNAME_LIMIT,
                );
                let input = Input {
                    label: t(lang, Key::DisplayName),
                    helper: t(lang, Key::NameRules),
                    id: NAME,
                };
                text_field(
                    ui,
                    &mut env,
                    input,
                    &mut errors.name,
                    &mut data.display_name,
                    NAME_LIMIT,
                );
                roles(ui, lang, &mut data.role, &mut data.admin);
                let input = Input {
                    label: t(lang, Key::InitialPassword),
                    helper: t(lang, Key::PasswordRules),
                    id: CREATE_PASSWORD,
                };
                password_field(
                    ui,
                    &mut env,
                    input,
                    &mut errors.password,
                    &mut data.password,
                );
            }
            Page::Edit { original, data } => {
                theme::form_field(ui, t(lang, Key::Username), None, None, |ui| {
                    ui.label(&data.username);
                });
                let input = Input {
                    label: t(lang, Key::DisplayName),
                    helper: t(lang, Key::NameRules),
                    id: NAME,
                };
                text_field(
                    ui,
                    &mut env,
                    input,
                    &mut errors.name,
                    &mut data.display_name,
                    NAME_LIMIT,
                );
                roles(ui, lang, &mut data.role, &mut data.admin);
                ui.checkbox(&mut data.disabled, t(lang, Key::Disabled));
                if data.disabled && !original.disabled {
                    callout(ui, t(lang, Key::DisableConfirm));
                }
            }
            Page::Reset(user, new) => {
                theme::form_field(ui, t(lang, Key::Username), None, None, |ui| {
                    ui.label(user.as_str());
                });
                callout(ui, t(lang, Key::ResetConfirm));
                let input = Input {
                    label: t(lang, Key::NewPassword),
                    helper: t(lang, Key::PasswordRules),
                    id: RESET_PASSWORD,
                };
                password_field(ui, &mut env, input, &mut errors.password, new);
            }
            Page::Profile { name, current, new } => {
                let input = Input {
                    label: t(lang, Key::DisplayName),
                    helper: t(lang, Key::NameRules),
                    id: NAME,
                };
                text_field(ui, &mut env, input, &mut errors.name, name, NAME_LIMIT);
                ui.add_space(theme::space::SM);
                ui.label(
                    RichText::new(t(lang, Key::ChangePassword))
                        .font(theme::medium(theme::text::SUBHEAD)),
                );
                let input = Input {
                    label: t(lang, Key::CurrentPassword),
                    helper: "",
                    id: CURRENT,
                };
                password_field(ui, &mut env, input, &mut errors.current, current);
                let input = Input {
                    label: t(lang, Key::NewPassword),
                    helper: t(lang, Key::PasswordRules),
                    id: NEW_PROFILE,
                };
                password_field(ui, &mut env, input, &mut errors.password, new);
                change = theme::plain_button(ui, t(lang, Key::ChangePassword), true).clicked();
            }
        }
        if let Some(next) = next {
            self.go(next);
        }
        if change {
            out.command = self.change_password();
        }
    }
}

fn take_focus(focus: &mut Option<&'static str>, id: &'static str, response: &egui::Response) {
    if *focus == Some(id) {
        response.request_focus();
        *focus = None;
    }
}

fn text_field(
    ui: &mut Ui,
    env: &mut Env,
    input: Input,
    error: &mut Option<Key>,
    value: &mut String,
    limit: usize,
) {
    let message = error.map(|key| t(env.lang, key));
    let changed = theme::form_field(ui, input.label, helper(&input), message, |ui| {
        let response = ui.add(
            TextEdit::singleline(value)
                .id(Id::unique(input.id))
                .desired_width(f32::INFINITY)
                .char_limit(limit),
        );
        theme::name(ui, &response, input.label);
        take_focus(env.focus, input.id, &response);
        response.changed()
    });
    if changed {
        *error = None;
    }
}

fn password_field(
    ui: &mut Ui,
    env: &mut Env,
    input: Input,
    error: &mut Option<Key>,
    value: &mut String,
) {
    let message = error.map(|key| t(env.lang, key));
    let changed = theme::form_field(ui, input.label, helper(&input), message, |ui| {
        ui.horizontal(|ui| {
            let width = ui.available_width() - theme::CONTROL - ui.spacing().item_spacing.x;
            let response = ui.add(
                TextEdit::singleline(value)
                    .id(Id::unique(input.id))
                    .desired_width(width)
                    .password(!*env.reveal),
            );
            theme::name(ui, &response, input.label);
            take_focus(env.focus, input.id, &response);
            let (glyph, tip) = if *env.reveal {
                (icons::EYE_SLASH, Key::HidePassword)
            } else {
                (icons::EYE, Key::ShowPassword)
            };
            if icons::icon_button(ui, glyph, t(env.lang, tip), true).clicked() {
                *env.reveal = !*env.reveal;
            }
            response.changed()
        })
        .inner
    });
    if changed {
        *error = None;
    }
}

fn helper<'a>(input: &Input<'a>) -> Option<&'a str> {
    (!input.helper.is_empty()).then_some(input.helper)
}

pub fn clear_password_history(ctx: &Context) {
    for key in [CURRENT, NEW_PROFILE, CREATE_PASSWORD, RESET_PASSWORD] {
        let id = Id::unique(key);
        if let Some(mut state) = TextEdit::load_state(ctx, id) {
            state.clear_undoer();
            TextEdit::store_state(ctx, id, state);
        }
    }
}

fn role_key(role: Role) -> Key {
    match role {
        Role::Guest => Key::Guest,
        Role::Staff => Key::Staff,
    }
}

fn roles(ui: &mut Ui, lang: Lang, role: &mut Role, admin: &mut bool) {
    theme::form_field(ui, t(lang, Key::Role), None, None, |ui| {
        ui.horizontal(|ui| {
            for choice in [Role::Guest, Role::Staff] {
                ui.radio_value(role, choice, t(lang, role_key(choice)));
            }
            if *role == Role::Guest {
                *admin = false;
            }
            ui.add_enabled_ui(*role == Role::Staff, |ui| {
                ui.checkbox(admin, t(lang, Key::Admin))
            });
        });
    });
}

/// Warning on a quiet background, for actions that end sessions.
fn callout(ui: &mut Ui, text: &str) {
    Frame::new()
        .fill(theme::SECONDARY)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .corner_radius(theme::radius::CONTROL)
        .inner_margin(theme::pad(theme::space::MD, theme::space::SM))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(icons::label(
                icons::WARNING,
                text,
                theme::text::UI,
                theme::WARNING,
            ));
        });
}

fn user_table(ui: &mut Ui, lang: Lang, users: &[UserSummary], username: &str) -> Option<Page> {
    let spacing = ui.spacing().item_spacing.x;
    let total = ui.available_width() - spacing * 4.0;
    let widths = [0.22, 0.30, 0.16, 0.20, 0.12].map(|share| (total * share).floor());
    let mut next = None;
    egui::Grid::new("account-table")
        .striped(true)
        .min_row_height(theme::CONTROL)
        .show(ui, |ui| {
            for (key, width) in [
                Key::Username,
                Key::DisplayName,
                Key::Role,
                Key::Status,
                Key::Actions,
            ]
            .into_iter()
            .zip(widths)
            {
                ui.allocate_ui_with_layout(
                    vec2(width, theme::CONTROL_SM),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.set_min_width(width);
                        ui.add(
                            egui::Label::new(
                                RichText::new(t(lang, key))
                                    .font(theme::medium(theme::text::META))
                                    .color(theme::MUTED),
                            )
                            .truncate(),
                        );
                    },
                );
            }
            ui.end_row();
            for user in users {
                cell(ui, &user.username, widths[0]);
                cell(ui, &user.display_name, widths[1]);
                let role = if user.admin {
                    Key::Admin
                } else {
                    role_key(user.role)
                };
                cell(ui, t(lang, role), widths[2]);
                ui.allocate_ui_with_layout(
                    vec2(widths[3], theme::CONTROL),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.set_min_width(widths[3]);
                        status(ui, lang, user.disabled);
                    },
                );
                ui.allocate_ui_with_layout(
                    vec2(widths[4], theme::CONTROL),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        if user.managed_by_env {
                            theme::chip(ui, t(lang, Key::ConfigBadge), theme::MUTED)
                                .on_hover_text(t(lang, Key::Managed));
                        } else if let Some(page) = row_menu(ui, lang, user, username) {
                            next = Some(page);
                        }
                    },
                );
                ui.end_row();
            }
        });
    next
}

fn status(ui: &mut Ui, lang: Lang, disabled: bool) {
    let (dot, _) = ui.allocate_exact_size(vec2(theme::space::SM, theme::space::SM), Sense::hover());
    let (key, color) = if disabled {
        (Key::Disabled, theme::MUTED)
    } else {
        (Key::Enabled, theme::ACCENT)
    };
    ui.painter()
        .circle_filled(dot.center(), theme::space::XS, color);
    ui.add(egui::Label::new(RichText::new(t(lang, key)).size(theme::text::UI)).truncate());
}

fn row_menu(ui: &mut Ui, lang: Lang, user: &UserSummary, username: &str) -> Option<Page> {
    let mut next = None;
    let menu = ui.menu_button(
        icons::glyph(icons::CARET_DOWN, theme::ICON_MD, theme::TEXT),
        |ui| {
            if ui.button(t(lang, Key::Edit)).clicked() {
                next = Some(Page::Edit {
                    original: user.clone(),
                    data: user.clone(),
                });
                ui.close();
            }
            if user.username != username && ui.button(t(lang, Key::ResetPassword)).clicked() {
                next = Some(Page::Reset(user.username.clone(), Default::default()));
                ui.close();
            }
        },
    );
    let label = format!("{}: {}", t(lang, Key::Actions), user.username);
    menu.response
        .widget_info(|| WidgetInfo::labeled(AccessRole::Button, true, &label));
    menu.response.on_hover_text(&label);
    next
}

fn cell(ui: &mut Ui, value: &str, width: f32) {
    ui.allocate_ui_with_layout(
        vec2(width, theme::CONTROL),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_min_width(width);
            ui.add(egui::Label::new(value).truncate())
                .on_hover_text(value);
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::tests::labels;
    use eframe::egui::{Event, Key as EguiKey, Modifiers, RawInput, Rect};
    use shared::SessionInfo;

    fn user(name: &str, managed: bool) -> UserSummary {
        UserSummary {
            username: name.into(),
            display_name: format!("{name} display"),
            role: Role::Staff,
            admin: false,
            disabled: false,
            managed_by_env: managed,
        }
    }

    fn listed() -> Dialog {
        let mut dialog = Dialog::users();
        dialog.resolve(Ok(AccountsReply::List(vec![
            user("ana", false),
            user("root", true),
        ])));
        dialog
    }

    fn frames(
        ctx: &Context,
        dialog: &mut Dialog,
        window: egui::Vec2,
        events: Vec<Event>,
    ) -> (Option<Action>, egui::FullOutput) {
        let mut result = None;
        let mut output = egui::FullOutput::default();
        let mut events = Some(events);
        for _ in 0..3 {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, window)),
                events: events.take().unwrap_or_default(),
                ..Default::default()
            };
            output = ctx.run_ui(input, |ui| {
                if let Some(action) = dialog.show(ui.ctx(), Lang::En, "boss") {
                    result = Some(action);
                }
            });
            output.textures_delta.clear();
        }
        (result, output)
    }

    fn setup() -> Context {
        let ctx = Context::default();
        ctx.enable_accesskit();
        theme::apply(&ctx);
        ctx
    }

    fn typed_passwords(dialog: &mut Dialog) -> (String, String) {
        let Page::Profile { current, new, .. } = &mut dialog.page else {
            panic!("not the profile page");
        };
        current.push_str("current password");
        new.push_str("brand new password");
        (current.to_string(), new.to_string())
    }

    #[test]
    fn saving_the_profile_name_keeps_typed_passwords() {
        let mut dialog = Dialog::profile("Ana".into());
        let (typed_current, typed_new) = typed_passwords(&mut dialog);

        let command = dialog.submit();
        assert!(matches!(command, Some(AccountsCommand::Profile(_))));
        let Page::Profile { current, new, .. } = &dialog.page else {
            panic!("not the profile page");
        };
        assert_eq!(**current, typed_current);
        assert_eq!(**new, typed_new);

        let info = SessionInfo {
            username: "ana".into(),
            display_name: "Ana Maria".into(),
            role: Role::Staff,
            admin: false,
            managed_by_env: false,
            default_password: false,
            expires_at: chrono::Utc::now(),
        };
        dialog.resolve(Ok(AccountsReply::Profile(info)));
        let Page::Profile { name, current, new } = &dialog.page else {
            panic!("not the profile page");
        };
        assert_eq!(name, "Ana Maria");
        assert_eq!(**current, typed_current);
        assert_eq!(**new, typed_new);
    }

    #[test]
    fn changing_the_password_takes_both_fields_out_of_the_form() {
        let mut dialog = Dialog::profile("Ana".into());
        typed_passwords(&mut dialog);
        assert!(matches!(
            dialog.change_password(),
            Some(AccountsCommand::Change(_))
        ));
        let Page::Profile { current, new, .. } = &dialog.page else {
            panic!("not the profile page");
        };
        assert!(current.is_empty() && new.is_empty());
    }

    #[test]
    fn the_password_eye_resets_on_submit_page_change_and_close() {
        let ctx = setup();
        let mut dialog = Dialog::profile("Ana".into());
        dialog.reveal = true;
        let (action, _) = frames(&ctx, &mut dialog, vec2(1100.0, 700.0), vec![]);
        assert!(action.is_none());
        assert!(dialog.reveal, "a plain frame keeps the toggle");

        let mut dialog = Dialog::profile("Ana".into());
        dialog.reveal = true;
        let command = dialog.submit();
        assert!(command.is_some());
        assert!(!dialog.reveal, "submit");
        let mut listing = listed();
        listing.reveal = true;
        listing.go(Page::Reset("ana".into(), Default::default()));
        assert!(!listing.reveal, "page change");

        let mut dialog = Dialog::profile("Ana".into());
        dialog.reveal = true;
        let (action, _) = frames(
            &ctx,
            &mut dialog,
            vec2(1100.0, 700.0),
            vec![Event::Key {
                key: EguiKey::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(matches!(action, Some(Action::Close)));
        assert!(!dialog.reveal, "close");
    }

    #[test]
    fn the_account_table_has_a_header_for_every_column() {
        let ctx = setup();
        let mut dialog = listed();
        let (_, output) = frames(&ctx, &mut dialog, vec2(1100.0, 700.0), vec![]);
        let texts = labels(&output);
        for header in ["Username", "Display name", "Role", "Status", "Actions"] {
            assert!(
                texts.iter().any(|text| text == header),
                "{header}: {texts:?}"
            );
        }
        assert!(texts.iter().any(|text| text == "Actions: ana"));
        assert!(texts.iter().all(|text| text != "Actions: root"));
        assert!(texts.iter().any(|text| text == "Config"));
    }

    #[test]
    fn a_dirty_create_or_edit_page_asks_before_it_is_left() {
        let ctx = Context::default();
        let create = || {
            Page::Create(CreateUser {
                username: String::new(),
                display_name: String::new(),
                role: Role::Guest,
                admin: false,
                password: Default::default(),
            })
        };

        let mut dialog = listed();
        dialog.go(create());
        dialog.request_back(&ctx);
        assert!(matches!(dialog.page, Page::Users), "clean form leaves");

        dialog.go(create());
        let Page::Create(data) = &mut dialog.page else {
            unreachable!()
        };
        data.username.push_str("bob");
        dialog.request_back(&ctx);
        assert!(dialog.discard);
        assert!(matches!(dialog.page, Page::Create(_)));

        let mut dialog = listed();
        let original = user("ana", false);
        dialog.go(Page::Edit {
            original: original.clone(),
            data: original,
        });
        dialog.request_back(&ctx);
        assert!(matches!(dialog.page, Page::Users), "untouched edit leaves");

        let original = user("ana", false);
        dialog.go(Page::Edit {
            original: original.clone(),
            data: original,
        });
        let Page::Edit { data, .. } = &mut dialog.page else {
            unreachable!()
        };
        data.disabled = true;
        dialog.request_back(&ctx);
        assert!(dialog.discard);
        assert!(matches!(dialog.page, Page::Edit { .. }));
    }

    #[test]
    fn a_discard_prompt_is_shown_for_a_dirty_page() {
        let ctx = setup();
        let mut dialog = listed();
        dialog.go(Page::Create(CreateUser {
            username: "bob".into(),
            display_name: String::new(),
            role: Role::Guest,
            admin: false,
            password: Default::default(),
        }));
        dialog.request_back(&ctx);
        let (_, output) = frames(&ctx, &mut dialog, vec2(1100.0, 700.0), vec![]);
        let texts = labels(&output);
        assert!(texts.iter().any(|text| text == "Discard changes"));
        assert!(texts.iter().any(|text| text == "Keep editing"));
        assert!(texts.iter().all(|text| text != "Create"));
    }

    #[test]
    fn create_checks_each_field_and_focuses_the_first_invalid_one() {
        let mut dialog = listed();
        dialog.go(Page::Create(CreateUser {
            username: "x".into(),
            display_name: String::new(),
            role: Role::Guest,
            admin: false,
            password: Zeroizing::new("short".into()),
        }));
        assert!(dialog.submit().is_none());
        assert_eq!(dialog.errors.username, Some(Key::UsernameInvalid));
        assert_eq!(dialog.errors.name, Some(Key::NameInvalid));
        assert_eq!(dialog.errors.password, Some(Key::PasswordLength));
        assert_eq!(dialog.focus, Some(USERNAME));

        let Page::Create(data) = &mut dialog.page else {
            unreachable!()
        };
        data.username = "bob.smith".into();
        data.display_name = "Bob".into();
        data.password = Zeroizing::new("long enough password".into());
        assert!(matches!(dialog.submit(), Some(AccountsCommand::Create(_))));
        let Page::Create(data) = &dialog.page else {
            unreachable!()
        };
        assert!(data.password.is_empty(), "password leaves the form");
    }

    #[test]
    fn usernames_follow_the_server_rules() {
        assert_eq!(check_username("bob_1.x"), None);
        assert!(check_username("ab").is_some());
        assert!(check_username(".bob").is_some());
        assert!(check_username("bob smith").is_some());
        assert!(check_username("Guest").is_some());
        assert!(check_username(&"a".repeat(33)).is_some());
    }

    #[test]
    fn the_modal_width_clamps_between_540_and_720() {
        assert_eq!(dialog_width(600.0), 540.0);
        assert_eq!(dialog_width(760.0), 646.0);
        assert_eq!(dialog_width(1100.0), 720.0);
        assert_eq!(dialog_width(1920.0), 720.0);
        assert_eq!(dialog_width(500.0), 500.0);
    }

    #[test]
    fn the_dialog_lays_out_at_760_by_480() {
        let ctx = setup();
        let mut dialog = listed();
        let (_, output) = frames(&ctx, &mut dialog, vec2(760.0, 480.0), vec![]);
        assert!(labels(&output).iter().any(|text| text == "Actions: ana"));
    }
}
