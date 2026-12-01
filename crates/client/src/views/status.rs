use eframe::egui::{
    self, Align, Atom, AtomExt, Frame, Layout, Rect, RichText, Sense, TextWrapMode, Ui, UiBuilder,
    containers::menu::{MenuButton, MenuConfig},
    vec2,
};
use shared::{Role, SessionInfo};

use crate::i18n::{Key, Lang, account_name, t};
use crate::net::User;
use crate::{icons, theme};

/// Below this window width the TLS tag keeps only its glyph.
const COMPACT_WIDTH: f32 = 880.0;
const ACCOUNT_MIN_WIDTH: f32 = 120.0;
const ACCOUNT_MAX_WIDTH: f32 = 240.0;
const MENU_WIDTH: f32 = 208.0;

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
    pub retry: bool,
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
                .inner_margin(theme::pad(theme::space::LG, theme::space::XS)),
        )
        .show(ui, |ui| {
            let mut actions = Actions::default();
            let compact = ui.ctx().content_rect().width() < COMPACT_WIDTH;
            let (bar, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), theme::CONTROL), Sense::hover());

            // The right group is placed first so the left one can stop short of it.
            let mut right = ui.new_child(
                UiBuilder::new()
                    .id_salt("status-right")
                    .max_rect(bar)
                    .layout(Layout::right_to_left(Align::Center)),
            );
            display_menu(&mut right, lang, reduce_motion);
            if let Some(user) = user {
                account_menu(&mut right, *lang, &user.info, &mut actions);
            }

            let left_edge = right.min_rect().left() - theme::space::SM;
            let mut left = ui.new_child(
                UiBuilder::new()
                    .id_salt("status-left")
                    .max_rect(Rect::from_min_max(
                        bar.min,
                        egui::pos2(left_edge.max(bar.left()), bar.bottom()),
                    ))
                    .layout(Layout::left_to_right(Align::Center)),
            );
            left.style_mut().wrap_mode = Some(TextWrapMode::Truncate);
            connection_status(&mut left, *lang, connection, user.is_some(), &mut actions);
            if verified && matches!(connection, Connection::Online) {
                left.add_space(theme::space::SM);
                tls_tag(&mut left, *lang, compact);
            }
            actions
        })
        .inner
}

fn connection_status(
    ui: &mut Ui,
    lang: Lang,
    connection: Connection,
    signed_in: bool,
    actions: &mut Actions,
) {
    let (key, color) = match connection {
        Connection::Connecting => (Key::Connecting, theme::ACCENT),
        _ if !signed_in => (Key::NotSignedIn, theme::MUTED),
        Connection::Online => (Key::Online, theme::ACCENT),
        Connection::Offline => (Key::OfflineRetrying, theme::ERROR),
    };
    if matches!(connection, Connection::Connecting) {
        theme::spinner(ui, theme::ICON_SM);
    } else {
        let (dot, _) =
            ui.allocate_exact_size(vec2(theme::space::SM, theme::space::SM), Sense::hover());
        ui.painter()
            .circle_filled(dot.center(), theme::space::XS, color);
    }
    ui.label(
        RichText::new(t(lang, key))
            .size(theme::text::META)
            .color(theme::MUTED),
    );
    if signed_in && matches!(connection, Connection::Offline) {
        ui.add_space(theme::space::XS);
        actions.retry = theme::plain_button(ui, t(lang, Key::RetryNow), true).clicked();
    }
}

fn tls_tag(ui: &mut Ui, lang: Lang, compact: bool) {
    let text = t(lang, Key::Verified);
    if compact {
        let tag = theme::meta_tag(
            ui,
            icons::glyph(icons::TLS, theme::ICON_SM, theme::MUTED),
            theme::MUTED,
        );
        theme::name(ui, &tag, text);
        tag.on_hover_text(text);
    } else {
        theme::meta_tag(
            ui,
            icons::label(icons::TLS, text, theme::text::META, theme::MUTED),
            theme::MUTED,
        );
    }
}

fn menu_item(ui: &mut Ui, text: &str) -> bool {
    theme::plain_button(ui, text, true).clicked()
}

#[derive(Clone, Copy)]
enum Pick {
    Profile,
    Admin,
    SignOut,
}

fn account_menu(ui: &mut Ui, lang: Lang, info: &SessionInfo, actions: &mut Actions) {
    let name = if matches!(info.username.as_str(), "guest" | "staff" | "visitor") {
        account_name(lang, info.role, &info.display_name)
    } else {
        &info.display_name
    };
    let font = theme::medium(theme::text::UI);
    let measure = |ui: &Ui, text: &str, font: egui::FontId| {
        ui.painter()
            .layout_no_wrap(text.to_owned(), font, theme::TEXT)
            .size()
            .x
    };
    let natural = measure(ui, name, font.clone());
    let caret_width = measure(ui, icons::CARET_DOWN, icons::font(theme::ICON_SM));
    let chrome =
        2.0 * ui.spacing().button_padding.x + 2.0 * ui.spacing().icon_spacing + caret_width;
    let width = (natural + chrome).clamp(ACCOUNT_MIN_WIDTH, ACCOUNT_MAX_WIDTH);

    let button = egui::Button::new((
        RichText::new(name)
            .font(font)
            .color(theme::TEXT)
            .atom_shrink(true)
            .atom_max_width(ACCOUNT_MAX_WIDTH - chrome),
        Atom::grow(),
        icons::glyph(icons::CARET_DOWN, theme::ICON_SM, theme::MUTED),
    ))
    .truncate()
    .min_size(vec2(width, theme::CONTROL));

    let (response, menu) = MenuButton::from_button(button).ui(ui, |ui| {
        ui.set_min_width(MENU_WIDTH);
        let mut role = match info.role {
            Role::Guest => t(lang, Key::Guest).to_owned(),
            Role::Staff => t(lang, Key::Staff).to_owned(),
        };
        if info.admin {
            role = format!("{role} · {}", t(lang, Key::Admin));
        }
        ui.label(
            RichText::new(format!("{}: {role}", t(lang, Key::Role)))
                .size(theme::text::META)
                .color(theme::MUTED),
        );
        let mut picked = None;
        if info.username != "guest" && !info.managed_by_env && menu_item(ui, t(lang, Key::Profile))
        {
            picked = Some(Pick::Profile);
        }
        if info.admin && menu_item(ui, t(lang, Key::Users)) {
            picked = Some(Pick::Admin);
        }
        ui.separator();
        if menu_item(ui, t(lang, Key::SignOut)) {
            picked = Some(Pick::SignOut);
        }
        picked
    });
    theme::name(ui, &response, name);
    theme::focus_ring(ui, &response, theme::radius::CONTROL);
    let id = response.id;
    response.on_hover_text(name);

    // The dialogs remember the focused widget and give focus back to it on close.
    match menu.and_then(|menu| menu.inner) {
        Some(Pick::Profile) => {
            ui.memory_mut(|memory| memory.request_focus(id));
            actions.profile = true;
        }
        Some(Pick::Admin) => {
            ui.memory_mut(|memory| memory.request_focus(id));
            actions.admin = true;
        }
        Some(Pick::SignOut) => actions.logout = true,
        None => {}
    }
}

fn display_menu(ui: &mut Ui, lang: &mut Lang, reduce_motion: &mut bool) {
    let code = t(
        *lang,
        if *lang == Lang::Pt {
            Key::Portuguese
        } else {
            Key::English
        },
    );
    let button = egui::Button::new(icons::label(
        icons::GEAR,
        code,
        theme::text::UI,
        theme::TEXT,
    ))
    .min_size(vec2(0.0, theme::CONTROL));
    let current = *lang;
    let (response, _) = MenuButton::from_button(button)
        .config(MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside))
        .ui(ui, |ui| {
            ui.set_min_width(MENU_WIDTH);
            for (value, key) in [
                (Lang::En, Key::EnglishName),
                (Lang::Pt, Key::PortugueseName),
            ] {
                let item = ui.selectable_value(lang, value, t(current, key));
                theme::focus_ring(ui, &item, theme::radius::CONTROL);
                if item.clicked() {
                    ui.close();
                }
            }
            ui.separator();
            // Menus clear widget frames, which hides the checkbox square.
            let toggle = ui
                .scope(|ui| {
                    let widgets = &mut ui.visuals_mut().widgets;
                    for state in [&mut widgets.inactive, &mut widgets.hovered] {
                        state.bg_fill = theme::BG;
                        state.bg_stroke = egui::Stroke::new(1.0, theme::BORDER);
                    }
                    ui.checkbox(reduce_motion, t(current, Key::ReduceMotion))
                })
                .inner;
            theme::focus_ring(ui, &toggle, theme::radius::CONTROL);
            if toggle.changed() {
                theme::set_motion(ui.ctx(), *reduce_motion);
            }
            ui.label(
                RichText::new(t(current, Key::ReduceMotionHint))
                    .size(theme::text::META)
                    .color(theme::MUTED),
            );
        });
    theme::name(ui, &response, t(current, Key::Language));
    theme::focus_ring(ui, &response, theme::radius::CONTROL);
    response.on_hover_text(t(current, Key::Language));
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use eframe::egui::epaint::Shape;
    use eframe::egui::{Event, Modifiers, PointerButton, RawInput};

    fn user(role: Role, name: &str, username: &str, admin: bool) -> User {
        User {
            info: SessionInfo {
                username: username.into(),
                display_name: name.into(),
                role,
                admin,
                managed_by_env: false,
                default_password: false,
                expires_at: Utc::now(),
            },
            pin_scope: String::new(),
        }
    }

    fn staff(admin: bool) -> User {
        user(Role::Staff, "Staff User", "staff", admin)
    }

    struct Bar {
        ctx: egui::Context,
        lang: Lang,
        reduce: bool,
        connection: Connection,
        verified: bool,
        user: Option<User>,
        width: f32,
        actions: Actions,
        texts: Vec<(String, Rect)>,
        names: std::collections::HashMap<egui::accesskit::NodeId, String>,
        focus: Option<egui::accesskit::NodeId>,
    }

    impl Bar {
        fn new(width: f32, lang: Lang, user: Option<User>) -> Self {
            let ctx = egui::Context::default();
            theme::apply(&ctx);
            ctx.enable_accesskit();
            let mut bar = Self {
                ctx,
                lang,
                reduce: false,
                connection: Connection::Online,
                verified: true,
                user,
                width,
                actions: Actions::default(),
                texts: Vec::new(),
                names: Default::default(),
                focus: None,
            };
            bar.frames(3, vec![]);
            bar
        }

        fn frames(&mut self, count: usize, mut events: Vec<Event>) {
            for _ in 0..count {
                let input = RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(self.width, 400.0),
                    )),
                    events: std::mem::take(&mut events),
                    ..Default::default()
                };
                let Self {
                    ctx,
                    lang,
                    reduce,
                    connection,
                    verified,
                    user,
                    actions,
                    ..
                } = self;
                let mut output = ctx.run_ui(input, |ui| {
                    let taken = show(ui, lang, reduce, *connection, *verified, user.as_ref());
                    actions.logout |= taken.logout;
                    actions.profile |= taken.profile;
                    actions.admin |= taken.admin;
                    actions.retry |= taken.retry;
                });
                output.textures_delta.clear();
                if let Some(update) = &output.platform_output.accesskit_update {
                    self.focus = Some(update.focus);
                    for (id, node) in &update.nodes {
                        if let Some(label) = node.label() {
                            self.names.insert(*id, label.to_owned());
                        }
                    }
                }
                self.texts.clear();
                for clipped in &output.shapes {
                    collect(&clipped.shape, &mut self.texts);
                }
            }
        }

        fn text(&self, text: &str) -> Option<Rect> {
            self.texts
                .iter()
                .find(|(shown, _)| shown.contains(text))
                .map(|(_, rect)| *rect)
        }

        /// Accessibility label of the widget that holds focus.
        fn focused(&self) -> Option<&str> {
            self.names.get(&self.focus?).map(String::as_str)
        }

        fn shown(&self, text: &str) -> bool {
            self.text(text).is_some()
        }

        fn click(&mut self, text: &str) {
            let at = self
                .text(text)
                .unwrap_or_else(|| panic!("{text:?} not painted: {:?}", self.texts))
                .center();
            let button = |pressed| Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            self.frames(1, vec![Event::PointerMoved(at)]);
            self.frames(1, vec![button(true)]);
            self.frames(1, vec![button(false)]);
            self.frames(3, vec![]);
        }
    }

    fn collect(shape: &Shape, out: &mut Vec<(String, Rect)>) {
        match shape {
            Shape::Text(text) => out.push((
                // A cut label keeps its full text in the galley, so mark it.
                format!(
                    "{}{}",
                    text.galley.text(),
                    if text.galley.elided { "…" } else { "" }
                ),
                text.galley.rect.translate(text.pos.to_vec2()),
            )),
            Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, out)),
            _ => {}
        }
    }

    #[test]
    fn the_portuguese_account_name_is_not_cut_at_1100_and_1920() {
        for width in [1100.0, 1920.0] {
            let bar = Bar::new(width, Lang::Pt, Some(staff(false)));
            assert!(bar.shown("Usuário da equipe"), "{width}: {:?}", bar.texts);
            assert!(!bar.shown("…"), "{width}: {:?}", bar.texts);
        }
    }

    #[test]
    fn a_long_account_name_is_cut_and_keeps_the_caret() {
        let long = "A very long display name that cannot fit in the account button";
        let bar = Bar::new(
            1100.0,
            Lang::En,
            Some(user(Role::Staff, long, "ana", false)),
        );
        let (_, rect) = bar
            .texts
            .iter()
            .find(|(shown, _)| shown.ends_with('…'))
            .expect("cut name");
        assert!(rect.width() <= ACCOUNT_MAX_WIDTH, "{rect:?}");
        assert!(bar.shown(icons::CARET_DOWN), "{:?}", bar.texts);
    }

    #[test]
    fn an_admin_in_portuguese_at_760_has_no_overlap() {
        let mut bar = Bar::new(760.0, Lang::Pt, Some(staff(true)));
        for connection in [
            Connection::Online,
            Connection::Connecting,
            Connection::Offline,
        ] {
            bar.connection = connection;
            bar.frames(3, vec![]);
            let name = bar.text("Usuário da equipe").expect("name");
            let display = bar.text("PT").expect("display menu");
            let reach = bar
                .texts
                .iter()
                .filter(|(_, rect)| rect.right() < name.left())
                .map(|(_, rect)| rect.right())
                .fold(f32::MIN, f32::max);
            assert!(reach > 0.0, "no left group: {:?}", bar.texts);
            assert!(reach < name.left(), "left {reach} against name {name:?}");
            assert!(name.right() < display.left(), "{name:?} {display:?}");
            assert!(display.right() <= bar.width, "{display:?}");
        }
    }

    #[test]
    fn the_left_group_stops_before_the_right_one_when_space_runs_out() {
        let mut bar = Bar::new(420.0, Lang::Pt, Some(staff(true)));
        bar.connection = Connection::Offline;
        bar.frames(3, vec![]);
        let name = bar.text("Usuário da equipe").expect("name");
        let status = bar.text("Desconectado").expect("status");
        assert!(status.right() <= name.left(), "{status:?} {name:?}");
    }

    #[test]
    fn manage_accounts_is_in_the_menu_for_admins_only() {
        for admin in [true, false] {
            let mut bar = Bar::new(1100.0, Lang::En, Some(staff(admin)));
            assert!(!bar.shown("Manage accounts"));
            bar.click("Staff User");
            assert!(bar.shown("Profile"), "{:?}", bar.texts);
            assert!(bar.shown("Sign out"), "{:?}", bar.texts);
            assert_eq!(bar.shown("Manage accounts"), admin, "{:?}", bar.texts);
        }
    }

    #[test]
    fn sign_out_profile_and_accounts_are_reachable_from_the_menu() {
        let mut bar = Bar::new(1100.0, Lang::En, Some(staff(true)));
        bar.click("Staff User");
        bar.click("Sign out");
        assert!(bar.actions.logout);
        assert!(!bar.actions.profile && !bar.actions.admin);

        let mut bar = Bar::new(1100.0, Lang::En, Some(staff(true)));
        bar.click("Staff User");
        bar.click("Manage accounts");
        assert!(bar.actions.admin);

        let mut bar = Bar::new(1100.0, Lang::En, Some(staff(false)));
        bar.click("Staff User");
        bar.click("Profile");
        assert!(bar.actions.profile);
    }

    #[test]
    fn opening_a_dialog_from_the_menu_leaves_focus_on_the_account_button() {
        let mut bar = Bar::new(1100.0, Lang::En, Some(staff(false)));
        bar.click("Staff User");
        bar.click("Profile");
        assert_eq!(bar.focused(), Some("Staff User"));
    }

    #[test]
    fn guests_get_sign_out_without_profile() {
        let guest = user(Role::Guest, "Guest", "guest", false);
        let mut bar = Bar::new(1100.0, Lang::En, Some(guest));
        bar.click("Guest");
        assert!(!bar.shown("Profile"));
        bar.click("Sign out");
        assert!(bar.actions.logout);
    }

    #[test]
    fn the_tls_tag_keeps_only_its_glyph_under_880() {
        let wide = Bar::new(900.0, Lang::En, Some(staff(false)));
        assert!(wide.shown("TLS 1.3 verified"), "{:?}", wide.texts);
        let narrow = Bar::new(860.0, Lang::En, Some(staff(false)));
        assert!(!narrow.shown("TLS 1.3 verified"), "{:?}", narrow.texts);
        assert!(narrow.shown(icons::TLS));
    }

    #[test]
    fn offline_offers_retry_now() {
        let mut bar = Bar::new(1100.0, Lang::En, Some(staff(false)));
        assert!(!bar.shown("Retry now"));
        bar.connection = Connection::Offline;
        bar.frames(3, vec![]);
        assert!(bar.shown("Offline · retrying"), "{:?}", bar.texts);
        assert!(bar.shown("Retry now"));
        assert!(!bar.shown("TLS 1.3 verified"), "no TLS claim while offline");
        bar.click("Retry now");
        assert!(bar.actions.retry);
    }

    #[test]
    fn connecting_shows_text_and_no_retry() {
        let mut bar = Bar::new(1100.0, Lang::En, Some(staff(false)));
        bar.connection = Connection::Connecting;
        bar.frames(3, vec![]);
        assert!(bar.shown("Connecting…"));
        assert!(!bar.shown("Retry now"));
    }

    #[test]
    fn before_sign_in_the_bar_reads_not_signed_in() {
        for (lang, text) in [
            (Lang::En, "Not signed in"),
            (Lang::Pt, "Sessão não iniciada"),
        ] {
            let mut bar = Bar::new(1100.0, lang, None);
            bar.connection = Connection::Offline;
            bar.verified = false;
            bar.frames(3, vec![]);
            assert!(bar.shown(text), "{:?}", bar.texts);
            assert!(!bar.shown("Retry") && !bar.shown("Tentar"));
        }
    }

    #[test]
    fn the_display_menu_switches_language_and_reduces_motion() {
        let mut bar = Bar::new(1100.0, Lang::En, Some(staff(false)));
        assert!(!bar.reduce);
        bar.click("EN");
        assert!(bar.shown("Turns off fades and the spinning indicator"));
        bar.click("Reduce motion");
        assert!(bar.reduce);
        assert!(bar.ctx.style_of(egui::Theme::Dark).animation_time <= 0.0);
        assert!(bar.shown("Reduce motion"), "the menu stays open");
        bar.click("Reduce motion");
        assert!(!bar.reduce);
        assert!(bar.ctx.style_of(egui::Theme::Dark).animation_time > 0.0);
        bar.click("Portuguese");
        assert_eq!(bar.lang, Lang::Pt);
    }
}
