use std::path::Path;

use eframe::egui::{
    self, Button, Context, Frame, Id, Key as EguiKey, Margin, RichText, Stroke, TextEdit,
    TextureHandle, Ui,
};

use crate::i18n::{Key, Lang, t};
use crate::theme;

#[derive(Clone, Copy)]
pub enum Submit {
    SignIn,
    Guest,
}

fn server_id() -> Id {
    Id::unique("login-server")
}

fn username_id() -> Id {
    Id::unique("login-user")
}

fn password_id() -> Id {
    Id::unique("login-password")
}

pub fn clear_password_history(ctx: &Context) {
    if let Some(mut state) = TextEdit::load_state(ctx, password_id()) {
        state.clear_undoer();
        TextEdit::store_state(ctx, password_id(), state);
    }
}

pub struct View<'a> {
    pub server: &'a mut String,
    pub username: &'a mut String,
    pub password: &'a mut String,
    pub error: Option<(Key, Option<&'a Path>)>,
    pub pending: bool,
    pub enabled: bool,
    pub allow_guest_button: bool,
    pub focus: bool,
    pub icon: Option<&'a TextureHandle>,
}

pub fn show(ctx: &Context, lang: Lang, view: View<'_>) -> Option<Submit> {
    let focus = ctx.memory(|memory| memory.focused());
    let enter = view.enabled
        && !view.pending
        && [
            None,
            Some(server_id()),
            Some(username_id()),
            Some(password_id()),
        ]
        .contains(&focus)
        && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, EguiKey::Enter));
    egui::Area::new(Id::unique("login-card"))
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, -20.0))
        .movable(false)
        .show(ctx, |ui| {
            Frame::new()
                .fill(theme::ELEVATED)
                .stroke(Stroke::new(1.0, theme::BORDER))
                .corner_radius(8)
                .inner_margin(Margin::same(24))
                .show(ui, |ui| {
                    ui.set_width(328.0);
                    ui.horizontal(|ui| {
                        if let Some(icon) = view.icon {
                            ui.image((icon.id(), egui::vec2(40.0, 40.0)));
                            ui.add_space(4.0);
                        }
                        ui.label(RichText::new(t(lang, Key::AppName)).font(theme::medium(29.0)));
                    });
                    ui.add_space(16.0);

                    let action = ui
                        .add_enabled_ui(!view.pending, |ui| {
                            field(ui, t(lang, Key::ServerUrl), view.server, server_id(), false);
                            let username = field(
                                ui,
                                t(lang, Key::Username),
                                view.username,
                                username_id(),
                                false,
                            );
                            field(
                                ui,
                                t(lang, Key::Password),
                                view.password,
                                password_id(),
                                true,
                            );
                            if view.focus {
                                username.request_focus();
                            }
                            ui.add_space(8.0);
                            let can_sign_in = view.enabled
                                && !view.username.trim().is_empty()
                                && !view.password.is_empty();
                            let primary = Button::new(
                                RichText::new(t(lang, Key::SignIn))
                                    .font(theme::medium(14.0))
                                    .color(theme::BG),
                            )
                            .fill(theme::ACCENT)
                            .stroke(Stroke::new(1.0, theme::ACCENT))
                            .min_size(egui::vec2(ui.available_width(), 32.0));
                            let sign_in = ui.add_enabled(can_sign_in, primary).clicked()
                                || (enter && can_sign_in);
                            let guest = view.allow_guest_button
                                && ui
                                    .add_enabled(
                                        view.enabled,
                                        Button::new(t(lang, Key::ContinueAsGuest))
                                            .min_size(egui::vec2(ui.available_width(), 32.0)),
                                    )
                                    .clicked();
                            if sign_in {
                                Some(Submit::SignIn)
                            } else if guest {
                                Some(Submit::Guest)
                            } else {
                                None
                            }
                        })
                        .inner;

                    if view.pending {
                        ui.horizontal(|ui| {
                            ui.add(egui::Spinner::new().size(14.0).color(theme::ACCENT));
                            ui.label(RichText::new(t(lang, Key::Connecting)).color(theme::MUTED));
                        });
                    }
                    if let Some((key, path)) = view.error {
                        ui.label(RichText::new(t(lang, key)).size(13.0).color(theme::ERROR));
                        if let Some(path) = path {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(path.to_string_lossy())
                                        .size(11.0)
                                        .color(theme::MUTED),
                                )
                                .truncate(),
                            )
                            .on_hover_text(path.to_string_lossy());
                        }
                    }
                    action
                })
                .inner
        })
        .inner
}

fn field(ui: &mut Ui, name: &str, value: &mut String, id: Id, password: bool) -> egui::Response {
    let label = ui.label(
        RichText::new(name)
            .font(theme::medium(12.0))
            .color(theme::MUTED),
    );
    ui.add(
        TextEdit::singleline(value)
            .id(id)
            .password(password)
            .desired_width(f32::INFINITY)
            .margin(Margin::symmetric(8, 5)),
    )
    .labelled_by(label.id)
}
