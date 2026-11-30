use eframe::egui::{self, Align, Frame, Layout, Margin, RichText, Ui};
use shared::Role;

use crate::i18n::{Key, Lang, account_name, t};
use crate::net::User;
use crate::{icons, theme};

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
    reduce_motion: &mut bool,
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
                if verified {
                    theme::chip(
                        ui,
                        icons::label(icons::TLS, t(*lang, key), 11.0, color),
                        color,
                    );
                } else {
                    theme::chip(ui, t(*lang, key), color);
                }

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
                        let profile = ui
                            .add_sized([110.0, 20.0], icons::action(icons::USER, name).truncate());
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
                            .add(icons::action(icons::ADMIN, t(*lang, Key::Admin)))
                            .on_hover_text(t(*lang, Key::Users))
                            .clicked();
                    }
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    actions.logout = user.is_some()
                        && ui
                            .add(icons::action(icons::SIGN_OUT, t(*lang, Key::SignOut)))
                            .clicked();
                    let language = t(
                        *lang,
                        if *lang == Lang::Pt {
                            Key::Portuguese
                        } else {
                            Key::English
                        },
                    );
                    let current = *lang;
                    ui.menu_button(
                        icons::label(icons::LANGUAGE, language, 13.0, theme::TEXT),
                        |ui| {
                            ui.selectable_value(lang, Lang::En, t(current, Key::EnglishName));
                            ui.selectable_value(lang, Lang::Pt, t(current, Key::PortugueseName));
                            ui.separator();
                            if ui
                                .checkbox(reduce_motion, t(*lang, Key::ReduceMotion))
                                .changed()
                            {
                                theme::set_motion(ui.ctx(), *reduce_motion);
                            }
                        },
                    )
                    .response
                    .on_hover_text(t(*lang, Key::Language));
                });
                actions
            })
            .inner
        })
        .inner
}
