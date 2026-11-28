use eframe::egui::{self, Align, Frame, Layout, Margin, RichText, Ui};
use shared::Role;

use crate::i18n::{Key, Lang, account_name, t};
use crate::net::User;
use crate::theme;

#[derive(Clone, Copy, Default)]
pub enum Connection {
    #[default]
    Offline,
    Connecting,
    Online,
}

#[derive(Default)]
pub struct Actions {
    pub logout: bool,
    pub profile: bool,
    pub admin: bool,
}

pub fn show(
    ui: &mut Ui,
    lang: &mut Lang,
    connection: Connection,
    verified: bool,
    user: Option<&User>,
) -> Actions {
    egui::Panel::bottom("status")
        .resizable(false)
        .frame(
            Frame::new()
                .fill(theme::ELEVATED)
                .inner_margin(Margin::symmetric(16, 7)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let mut actions = Actions::default();
                let (key, color) = match connection {
                    Connection::Offline => (Key::Offline, theme::MUTED),
                    Connection::Connecting => (Key::Connecting, theme::ACCENT),
                    Connection::Online => (Key::Online, theme::ACCENT),
                };
                let (dot, _) = ui.allocate_exact_size(egui::vec2(6.0, 6.0), egui::Sense::hover());
                ui.painter().circle_filled(dot.center(), 3.0, color);
                ui.label(RichText::new(t(*lang, key)).size(12.0).color(theme::MUTED));
                ui.add_space(4.0);
                let (key, color) = if verified {
                    (Key::Verified, theme::ACCENT)
                } else {
                    (Key::Unconnected, theme::MUTED)
                };
                theme::chip(ui, t(*lang, key), color);

                if let Some(user) = user {
                    ui.add_space(4.0);
                    let role = match user.info.role {
                        Role::Guest => Key::Guest,
                        Role::Staff => Key::Staff,
                    };
                    let role = t(*lang, role);
                    theme::chip(ui, role, theme::TEXT);
                    let info = &user.info;
                    let name = if matches!(info.username.as_str(), "guest" | "staff" | "visitor") {
                        account_name(*lang, info.role, &info.display_name)
                    } else {
                        &info.display_name
                    };
                    if info.username != "guest" && !info.managed_by_env {
                        let profile = ui.add_sized(
                            [110.0, 20.0],
                            egui::Button::new(RichText::new(name).size(12.0)).truncate(),
                        );
                        actions.profile = profile.on_hover_text(t(*lang, Key::Profile)).clicked();
                    } else if name != role {
                        ui.add_sized(
                            [108.0, 20.0],
                            egui::Label::new(RichText::new(name).size(12.0)).truncate(),
                        )
                        .on_hover_text(name);
                    }
                    if info.admin {
                        actions.admin = ui
                            .button(t(*lang, Key::Admin))
                            .on_hover_text(t(*lang, Key::Users))
                            .clicked();
                    }
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    actions.logout = user.is_some() && ui.button(t(*lang, Key::SignOut)).clicked();
                    if user.is_some() {
                        ui.separator();
                    }
                    if ui
                        .selectable_label(*lang == Lang::Pt, t(*lang, Key::Portuguese))
                        .clicked()
                    {
                        *lang = Lang::Pt;
                    }
                    if ui
                        .selectable_label(*lang == Lang::En, t(*lang, Key::English))
                        .clicked()
                    {
                        *lang = Lang::En;
                    }
                });
                actions
            })
            .inner
        })
        .inner
}
