use eframe::egui::{self, Context, Id, Modal, TextEdit, Ui};
use shared::{
    ChangePassword, CreateUser, ResetPassword, Role, UpdateProfile, UpdateUser, UserSummary,
};
use zeroize::{Zeroize, Zeroizing};

use crate::i18n::{Key, Lang, t};
use crate::net::{AccountsCommand, AccountsReply, NetError};
use crate::theme;

pub enum Action {
    Close,
    Send(AccountsCommand),
}

pub struct Dialog {
    page: Page,
    users: Vec<UserSummary>,
    pending: bool,
    notice: Option<(Key, bool)>,
}

enum Page {
    Profile(String, Zeroizing<String>, Zeroizing<String>),
    Users,
    Create(CreateUser),
    Edit(UserSummary, bool),
    Reset(String, Zeroizing<String>),
}

impl Dialog {
    pub fn profile(name: String) -> Self {
        Self::new(Page::Profile(name, Default::default(), Default::default()))
    }

    pub fn users() -> Self {
        let mut dialog = Self::new(Page::Users);
        dialog.pending = true;
        dialog
    }

    fn new(page: Page) -> Self {
        Self {
            page,
            users: Vec::new(),
            pending: false,
            notice: None,
        }
    }

    pub fn resolve(&mut self, result: Result<AccountsReply, NetError>) {
        self.pending = false;
        self.notice = match result {
            Ok(AccountsReply::List(users)) => {
                self.users = users;
                None
            }
            Ok(AccountsReply::User(user)) => {
                self.users.retain(|entry| entry.username != user.username);
                self.users.push(user);
                self.users.sort_by(|a, b| a.username.cmp(&b.username));
                self.page = Page::Users;
                Some((Key::Saved, false))
            }
            Ok(AccountsReply::Reset) => {
                self.page = Page::Users;
                Some((Key::PasswordChanged, false))
            }
            Ok(AccountsReply::PasswordChanged) => Some((Key::PasswordChanged, false)),
            Ok(AccountsReply::Profile(info)) => {
                self.page =
                    Page::Profile(info.display_name, Default::default(), Default::default());
                Some((Key::Saved, false))
            }
            Ok(AccountsReply::Changed(_)) => None,
            Err(NetError::Api(shared::ErrorCode::Conflict)) => Some((
                match self.page {
                    Page::Create(_) => Key::DuplicateUser,
                    Page::Edit(_, _) => Key::LastAdmin,
                    _ => Key::Conflict,
                },
                true,
            )),
            Err(error) => Some((error.key(), true)),
        };
    }

    pub fn show(&mut self, ctx: &Context, lang: Lang, username: &str) -> Option<Action> {
        let title = match self.page {
            Page::Profile(..) => Key::Profile,
            Page::Users => Key::Users,
            Page::Create(_) => Key::NewUser,
            Page::Edit(..) => Key::Edit,
            Page::Reset(..) => Key::ResetPassword,
        };
        let response = Modal::new(Id::unique("account-dialog")).show(ctx, |ui| {
            ui.set_width(520.0);
            ui.heading(t(lang, title));
            let command = ui
                .add_enabled_ui(!self.pending, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(ctx.content_rect().height() * 0.62)
                        .show(ui, |ui| self.body(ui, lang, username))
                        .inner
                })
                .inner;
            if let Some((key, error)) = self.notice {
                ui.colored_label(
                    if error { theme::ERROR } else { theme::MUTED },
                    t(lang, key),
                );
            }
            let close = ui
                .horizontal(|ui| {
                    let close = ui
                        .add_enabled(!self.pending, egui::Button::new(t(lang, Key::Close)))
                        .clicked();
                    if self.pending {
                        ui.spinner();
                    }
                    close
                })
                .inner;
            (command, close)
        });
        let dismiss = !self.pending && response.should_close();
        let (command, close) = response.inner;
        if let Some(command) = command {
            self.notice = None;
            self.pending = true;
            clear_password_history(ctx);
            return Some(Action::Send(command));
        }
        if !self.pending && (close || dismiss) {
            clear_password_history(ctx);
            return Some(Action::Close);
        }
        None
    }

    fn body(&mut self, ui: &mut Ui, lang: Lang, username: &str) -> Option<AccountsCommand> {
        match &mut self.page {
            Page::Users => {
                if ui.button(t(lang, Key::NewUser)).clicked() {
                    self.page = Page::Create(CreateUser {
                        username: String::new(),
                        display_name: String::new(),
                        role: Role::Guest,
                        admin: false,
                        password: Default::default(),
                    });
                    self.notice = None;
                    return None;
                }
                if self.users.is_empty() && !self.pending {
                    ui.label(t(lang, Key::NoAccounts));
                    if ui.button(t(lang, Key::Retry)).clicked() {
                        return Some(AccountsCommand::List);
                    }
                }
                let mut next = None;
                egui::Grid::new("account-table")
                    .striped(true)
                    .show(ui, |ui| {
                        for key in [Key::Username, Key::DisplayName, Key::Role] {
                            ui.label(t(lang, key));
                        }
                        ui.end_row();
                        for user in &self.users {
                            cell(ui, &user.username, 90.0);
                            cell(ui, &user.display_name, 125.0);
                            let role = if user.admin {
                                Key::Admin
                            } else {
                                role_key(user.role)
                            };
                            ui.label(t(lang, role));
                            if user.managed_by_env {
                                ui.label(t(lang, Key::Managed));
                            } else {
                                ui.label(t(
                                    lang,
                                    if user.disabled {
                                        Key::Disabled
                                    } else {
                                        Key::Enabled
                                    },
                                ));
                                if ui.button(t(lang, Key::Edit)).clicked() {
                                    next = Some(Page::Edit(user.clone(), user.disabled));
                                }
                                if user.username != username
                                    && ui.button(t(lang, Key::ResetPassword)).clicked()
                                {
                                    next = Some(Page::Reset(
                                        user.username.clone(),
                                        Default::default(),
                                    ));
                                }
                            }
                            ui.end_row();
                        }
                    });
                if let Some(next) = next {
                    self.page = next;
                    self.notice = None;
                }
            }
            Page::Create(data) => {
                field(ui, t(lang, Key::UsernameRules), &mut data.username, 32);
                field(ui, t(lang, Key::NameRules), &mut data.display_name, 60);
                roles(ui, lang, &mut data.role, &mut data.admin);
                password(
                    ui,
                    t(lang, Key::InitialPassword),
                    "create-user-password",
                    &mut data.password,
                );
                if ui.button(t(lang, Key::Create)).clicked() {
                    return Some(AccountsCommand::Create(CreateUser {
                        username: data.username.clone(),
                        display_name: data.display_name.clone(),
                        role: data.role,
                        admin: data.admin,
                        password: std::mem::take(&mut data.password),
                    }));
                }
            }
            Page::Edit(data, was_disabled) => {
                ui.label(&data.username);
                field(ui, t(lang, Key::NameRules), &mut data.display_name, 60);
                roles(ui, lang, &mut data.role, &mut data.admin);
                ui.checkbox(&mut data.disabled, t(lang, Key::Disabled));
                if data.disabled && !*was_disabled {
                    ui.label(t(lang, Key::DisableConfirm));
                }
                if ui.button(t(lang, Key::Save)).clicked() {
                    return Some(AccountsCommand::Update(
                        data.username.clone(),
                        UpdateUser {
                            display_name: Some(data.display_name.clone()),
                            role: Some(data.role),
                            admin: Some(data.admin),
                            disabled: Some(data.disabled),
                        },
                    ));
                }
            }
            Page::Reset(username, new) => {
                ui.label(username.as_str());
                ui.label(t(lang, Key::ResetConfirm));
                password(ui, t(lang, Key::NewPassword), "reset-user-password", new);
                if ui.button(t(lang, Key::ResetPassword)).clicked() {
                    return Some(AccountsCommand::Reset(
                        username.clone(),
                        ResetPassword {
                            password: std::mem::take(new),
                        },
                    ));
                }
            }
            Page::Profile(name, current, new) => {
                field(ui, t(lang, Key::NameRules), name, 60);
                if ui.button(t(lang, Key::Save)).clicked() {
                    current.zeroize();
                    new.zeroize();
                    return Some(AccountsCommand::Profile(UpdateProfile {
                        display_name: name.clone(),
                    }));
                }
                ui.separator();
                password(
                    ui,
                    t(lang, Key::CurrentPassword),
                    "current-user-password",
                    current,
                );
                password(ui, t(lang, Key::NewPassword), "new-user-password", new);
                if ui.button(t(lang, Key::ChangePassword)).clicked() {
                    return Some(AccountsCommand::Change(ChangePassword {
                        current: std::mem::take(current),
                        new: std::mem::take(new),
                    }));
                }
            }
        }
        if matches!(
            self.page,
            Page::Edit(..) | Page::Create(_) | Page::Reset(..)
        ) && ui.button(t(lang, Key::Cancel)).clicked()
        {
            clear_password_history(ui.ctx());
            self.page = Page::Users;
            self.notice = None;
        }
        None
    }
}

fn field(ui: &mut Ui, label: &str, value: &mut String, limit: usize) {
    let label = ui.label(label);
    ui.add(
        TextEdit::singleline(value)
            .desired_width(350.0)
            .char_limit(limit),
    )
    .labelled_by(label.id);
}

fn password(ui: &mut Ui, label: &str, id: &str, value: &mut String) {
    let label = ui.label(label);
    ui.add(
        TextEdit::singleline(value)
            .id(Id::unique(id))
            .desired_width(350.0)
            .password(true),
    )
    .labelled_by(label.id);
}

pub fn clear_password_history(ctx: &Context) {
    for key in [
        "current-user-password",
        "new-user-password",
        "create-user-password",
        "reset-user-password",
    ] {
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
}

fn cell(ui: &mut Ui, value: &str, width: f32) {
    ui.add_sized([width, 20.0], egui::Label::new(value).truncate())
        .on_hover_text(value);
}
