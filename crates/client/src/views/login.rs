use std::path::Path;

use eframe::egui::{
    self, Align, Button, Context, Frame, Id, Key as EguiKey, Layout, RichText, ScrollArea, Stroke,
    TextEdit, TextureHandle, Ui, UiBuilder, WidgetInfo, vec2,
};

use crate::i18n::{Key, Lang, t};
use crate::{icons, theme};

#[derive(Clone, Copy)]
pub enum Submit {
    SignIn,
    Guest,
}

const CARD_WIDTH: f32 = 328.0;
const LOGO: f32 = 40.0;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Server,
    Username,
    Password,
}

/// Where an error belongs on the card.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Server,
    Password,
    General,
}

fn target(key: Key) -> Target {
    match key {
        Key::InvalidUrl
        | Key::HttpsRequired
        | Key::CaMissing
        | Key::CaInvalid
        | Key::TlsError
        | Key::ConnectionRefused
        | Key::ConnectionFailed
        | Key::Timeout => Target::Server,
        Key::InvalidCredentials => Target::Password,
        _ => Target::General,
    }
}

/// One message per field from checking the form. Cleared when the field is edited.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Errors {
    server: Option<Key>,
    username: Option<Key>,
    password: Option<Key>,
}

impl Errors {
    fn first(&self) -> Option<Field> {
        [
            (Field::Server, self.server),
            (Field::Username, self.username),
            (Field::Password, self.password),
        ]
        .into_iter()
        .find_map(|(field, error)| error.map(|_| field))
    }
}

#[derive(Default)]
pub struct State {
    /// The server row shows its field. Set by Change, an empty URL or a server error.
    expanded: bool,
    /// The password shows its text. Resets on submit.
    reveal: bool,
    errors: Errors,
    focus: Option<Field>,
    card_height: f32,
}

impl State {
    /// Clears field messages and the reveal toggle, for a new sign-in attempt.
    pub fn reset(&mut self) {
        self.reveal = false;
        self.errors = Errors::default();
        self.focus = None;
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
    /// The guest button is allowed by config but the server may refuse it.
    pub guest_available: bool,
    pub focus: bool,
    pub icon: Option<&'a TextureHandle>,
}

fn check(server: &str, username: &str, password: &str) -> Errors {
    Errors {
        server: server.trim().is_empty().then_some(Key::InvalidUrl),
        username: username.trim().is_empty().then_some(Key::UsernameRequired),
        password: password.is_empty().then_some(Key::PasswordRequired),
    }
}

pub fn show(ui: &mut Ui, lang: Lang, view: View<'_>, state: &mut State) -> Option<Submit> {
    let ctx = ui.ctx().clone();
    let remote = view.error.map(|(key, _)| target(key));
    if remote == Some(Target::Server) {
        state.expanded = true;
    }
    if view.focus {
        state.focus = Some(match remote {
            Some(Target::Server) => Field::Server,
            Some(Target::Password) => Field::Password,
            _ if view.server.trim().is_empty() => Field::Server,
            _ => Field::Username,
        });
    }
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

    let viewport = ui.available_height();
    let width = CARD_WIDTH.min(ui.available_width() - theme::space::XL * 4.0);
    let mut action = None;
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let top =
                ((viewport - state.card_height) / 2.0 - theme::space::XL).max(theme::space::LG);
            ui.add_space(top);
            ui.vertical_centered(|ui| {
                let card = Frame::new()
                    .fill(theme::ELEVATED)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .corner_radius(theme::radius::CARD)
                    .inner_margin(theme::pad_all(theme::space::XL))
                    .show(ui, |ui| {
                        ui.set_width(width);
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            action = card_contents(ui, lang, view, state, enter);
                        });
                    });
                let height = card.response.rect.height();
                if (height - state.card_height).abs() > 0.5 {
                    state.card_height = height;
                    ctx.request_repaint();
                }
            });
            ui.add_space(theme::space::LG);
        });
    if action.is_some() {
        state.reveal = false;
    }
    action
}

fn card_contents(
    ui: &mut Ui,
    lang: Lang,
    view: View<'_>,
    state: &mut State,
    enter: bool,
) -> Option<Submit> {
    ui.spacing_mut().item_spacing.y = theme::space::MD;
    ui.horizontal(|ui| {
        if let Some(icon) = view.icon {
            ui.image((icon.id(), vec2(LOGO, LOGO)));
            ui.add_space(theme::space::XS);
        }
        ui.label(RichText::new(t(lang, Key::AppName)).font(theme::medium(theme::text::TITLE)));
    });
    ui.add_space(theme::space::SM);

    let View {
        server,
        username,
        password,
        error,
        pending,
        enabled,
        allow_guest_button,
        guest_available,
        ..
    } = view;
    let remote = error.map(|(key, path)| (key, path, target(key)));
    let remote_for = |wanted: Target| {
        remote
            .filter(|(_, _, target)| *target == wanted)
            .map(|(key, path, _)| (key, path))
    };

    ui.add_enabled_ui(!pending, |ui| {
        let server_error = state
            .errors
            .server
            .or(remote_for(Target::Server).map(|(key, _)| key));
        let server_path = remote_for(Target::Server).and_then(|(_, path)| path);
        if state.expanded || server.trim().is_empty() {
            let label = t(lang, Key::ServerUrl);
            let message = server_error.map(|key| t(lang, key));
            let changed =
                theme::form_field(ui, label, Some(t(lang, Key::ServerHint)), message, |ui| {
                    let response = ui.add(
                        TextEdit::singleline(server)
                            .id(server_id())
                            .desired_width(ui.available_width())
                            .min_size(vec2(ui.available_width(), 0.0))
                            .margin(theme::pad(theme::space::SM, theme::space::XS)),
                    );
                    theme::name(ui, &response, label);
                    take_focus(&mut state.focus, Field::Server, &response);
                    if let Some(path) = server_path {
                        ui.add(
                            egui::Label::new(
                                RichText::new(path.to_string_lossy())
                                    .size(theme::text::META)
                                    .color(theme::MUTED),
                            )
                            .truncate(),
                        )
                        .on_hover_text(path.to_string_lossy());
                    }
                    response.changed()
                });
            if changed {
                state.errors.server = None;
            }
        } else {
            ui.scope(|ui| server_summary(ui, lang, server.trim(), state));
        }

        let label = t(lang, Key::Username);
        let message = state.errors.username.map(|key| t(lang, key));
        let changed = theme::form_field(ui, label, None, message, |ui| {
            let response = ui.add(
                TextEdit::singleline(username)
                    .id(username_id())
                    .desired_width(ui.available_width())
                    .min_size(vec2(ui.available_width(), 0.0))
                    .margin(theme::pad(theme::space::SM, theme::space::XS)),
            );
            theme::name(ui, &response, label);
            take_focus(&mut state.focus, Field::Username, &response);
            response.changed()
        });
        if changed {
            state.errors.username = None;
        }

        let label = t(lang, Key::Password);
        let credential = remote_for(Target::Password).map(|(key, _)| key);
        let message = state.errors.password.or(credential).map(|key| t(lang, key));
        let changed = theme::form_field(ui, label, None, message, |ui| {
            ui.horizontal(|ui| {
                let width = ui.available_width() - theme::CONTROL - ui.spacing().item_spacing.x;
                let response = ui.add(
                    TextEdit::singleline(password)
                        .id(password_id())
                        .password(!state.reveal)
                        .desired_width(width)
                        .margin(theme::pad(theme::space::SM, theme::space::XS)),
                );
                theme::name(ui, &response, label);
                take_focus(&mut state.focus, Field::Password, &response);
                let (glyph, tip) = if state.reveal {
                    (icons::EYE_SLASH, Key::HidePassword)
                } else {
                    (icons::EYE, Key::ShowPassword)
                };
                if icons::icon_button(ui, glyph, t(lang, tip), true).clicked() {
                    state.reveal = !state.reveal;
                }
                response.changed()
            })
            .inner
        });
        if changed {
            state.errors.password = None;
        }
    });

    ui.add_space(theme::space::XS);
    let mut sign_in = false;
    let mut guest = false;
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = theme::XXL_CONTROL;
        ui.spacing_mut().item_spacing.y = theme::space::SM;
        ui.with_layout(Layout::top_down_justified(Align::Center), |ui| {
            let text = t(
                lang,
                if pending {
                    Key::Connecting
                } else {
                    Key::SignIn
                },
            );
            let button = theme::primary_button(ui, text, enabled);
            if pending {
                let rect = button.rect;
                let spot = egui::Rect::from_center_size(
                    egui::pos2(
                        rect.left() + theme::space::LG + theme::ICON_SM / 2.0,
                        rect.center().y,
                    ),
                    vec2(theme::ICON_SM, theme::ICON_SM),
                );
                let mut overlay = ui.new_child(UiBuilder::new().max_rect(spot));
                theme::spinner(&mut overlay, theme::ICON_SM);
            }
            sign_in = !pending && (button.clicked() || (enter && enabled));
            if guest_available {
                guest = theme::plain_button(ui, t(lang, Key::ContinueAsGuest), enabled && !pending)
                    .clicked();
            } else if allow_guest_button {
                ui.allocate_space(vec2(ui.available_width(), theme::XXL_CONTROL));
            }
        });
    });

    if sign_in {
        let errors = check(server, username, password);
        if let Some(field) = errors.first() {
            state.errors = errors;
            state.focus = Some(field);
            if field == Field::Server {
                state.expanded = true;
            }
            ui.ctx().request_repaint();
            sign_in = false;
        } else {
            state.errors = Errors::default();
        }
    }

    if let Some((key, path, Target::General)) = remote {
        ui.label(icons::label(
            icons::WARNING,
            t(lang, key),
            theme::text::UI,
            theme::ERROR,
        ));
        if let Some(path) = path {
            ui.add(
                egui::Label::new(
                    RichText::new(path.to_string_lossy())
                        .size(theme::text::META)
                        .color(theme::MUTED),
                )
                .truncate(),
            )
            .on_hover_text(path.to_string_lossy());
        }
    }

    if sign_in {
        Some(Submit::SignIn)
    } else if guest {
        Some(Submit::Guest)
    } else {
        None
    }
}

/// "Server: https://host:8443 · Change" while the URL needs no attention.
fn server_summary(ui: &mut Ui, lang: Lang, url: &str, state: &mut State) {
    ui.spacing_mut().button_padding.x = theme::space::XS;
    ui.spacing_mut().item_spacing.x = theme::space::XS;
    let change = t(lang, Key::ChangeServer);
    let width = ui
        .painter()
        .layout_no_wrap(
            change.to_owned(),
            theme::medium(theme::text::UI),
            theme::TEXT,
        )
        .size()
        .x
        + ui.spacing().button_padding.x * 2.0;
    ui.horizontal(|ui| {
        let label = format!("{}: {url} ·", t(lang, Key::ServerLabel));
        ui.scope(|ui| {
            ui.set_max_width((ui.available_width() - width - ui.spacing().item_spacing.x).max(0.0));
            ui.add(
                egui::Label::new(
                    RichText::new(&label)
                        .size(theme::text::UI)
                        .color(theme::MUTED),
                )
                .truncate(),
            )
            .on_hover_text(url);
        });
        let button = ui.add(
            Button::new(RichText::new(change).color(theme::ACCENT))
                .frame(false)
                .min_size(vec2(width, theme::CONTROL_SM)),
        );
        let name = format!("{} {}", change, t(lang, Key::ServerLabel).to_lowercase());
        button.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &name));
        theme::focus_ring(ui, &button, theme::radius::CONTROL);
        if button.clicked() {
            state.expanded = true;
            state.focus = Some(Field::Server);
        }
    });
}

fn take_focus(focus: &mut Option<Field>, field: Field, response: &egui::Response) {
    if *focus == Some(field) {
        response.request_focus();
        *focus = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::tests::labels;
    use eframe::egui::{Event, Modifiers, RawInput, Rect};

    #[derive(Default)]
    struct Form {
        server: String,
        username: String,
        password: String,
        error: Option<Key>,
        focus: bool,
        pending: bool,
    }

    fn enter() -> Event {
        Event::Key {
            key: EguiKey::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    fn frame(
        ctx: &Context,
        form: &mut Form,
        state: &mut State,
        events: Vec<Event>,
    ) -> (Option<Submit>, egui::FullOutput) {
        let mut action = None;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1100.0, 700.0))),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            let view = View {
                server: &mut form.server,
                username: &mut form.username,
                password: &mut form.password,
                error: form.error.map(|key| (key, None)),
                pending: form.pending,
                enabled: true,
                allow_guest_button: false,
                guest_available: false,
                focus: std::mem::take(&mut form.focus),
                icon: None,
            };
            action = action.or(show(ui, Lang::En, view, state));
        });
        output.textures_delta.clear();
        (action, output)
    }

    fn settle(ctx: &Context, form: &mut Form, state: &mut State) -> egui::FullOutput {
        let mut output = egui::FullOutput::default();
        for _ in 0..3 {
            output = frame(ctx, form, state, vec![]).1;
        }
        output
    }

    fn setup() -> Context {
        let ctx = Context::default();
        ctx.enable_accesskit();
        theme::apply(&ctx);
        ctx
    }

    fn buttons(output: &egui::FullOutput) -> Vec<(String, bool)> {
        output
            .platform_output
            .accesskit_update
            .iter()
            .flat_map(|update| update.nodes.iter())
            .filter(|(_, node)| node.role() == egui::accesskit::Role::Button)
            .filter_map(|(_, node)| Some((node.label()?.to_owned(), node.is_disabled())))
            .collect()
    }

    fn has_label(output: &egui::FullOutput, wanted: &str) -> bool {
        labels(output).iter().any(|text| text == wanted)
    }

    fn focused(ctx: &Context) -> Option<Id> {
        ctx.memory(|memory| memory.focused())
    }

    #[test]
    fn sign_in_is_enabled_with_empty_fields() {
        let ctx = setup();
        let (mut form, mut state) = (Form::default(), State::default());
        let output = settle(&ctx, &mut form, &mut state);
        assert!(buttons(&output).contains(&("Sign in".to_owned(), false)));
    }

    #[test]
    fn an_empty_field_gets_a_message_and_focus_on_sign_in() {
        let ctx = setup();
        let mut form = Form {
            server: "https://localhost:8443".into(),
            focus: true,
            ..Form::default()
        };
        let mut state = State::default();
        settle(&ctx, &mut form, &mut state);
        assert_eq!(focused(&ctx), Some(username_id()));

        let (action, _) = frame(&ctx, &mut form, &mut state, vec![enter()]);
        assert!(action.is_none());
        let output = settle(&ctx, &mut form, &mut state);
        assert!(has_label(&output, "Enter your username"));
        assert_eq!(focused(&ctx), Some(username_id()));

        form.username = "ana".into();
        let (action, _) = frame(&ctx, &mut form, &mut state, vec![enter()]);
        assert!(action.is_none());
        let output = settle(&ctx, &mut form, &mut state);
        assert!(has_label(&output, "Enter your password"));
        assert_eq!(focused(&ctx), Some(password_id()));

        form.password = "a long enough password".into();
        let (action, _) = frame(&ctx, &mut form, &mut state, vec![enter()]);
        assert!(matches!(action, Some(Submit::SignIn)));
    }

    #[test]
    fn an_empty_server_opens_its_row_and_takes_focus() {
        let ctx = setup();
        let (mut form, mut state) = (Form::default(), State::default());
        frame(&ctx, &mut form, &mut state, vec![]);
        form.username = "ana".into();
        form.password = "a long enough password".into();
        let (action, _) = frame(&ctx, &mut form, &mut state, vec![enter()]);
        assert!(action.is_none());
        let output = settle(&ctx, &mut form, &mut state);
        assert!(has_label(&output, "Server URL"));
        assert_eq!(focused(&ctx), Some(server_id()));
    }

    #[test]
    fn the_server_row_is_collapsed_until_the_url_or_tls_fails() {
        let ctx = setup();
        let mut form = Form {
            server: "https://localhost:8443".into(),
            ..Form::default()
        };
        let mut state = State::default();
        let output = settle(&ctx, &mut form, &mut state);
        assert!(!has_label(&output, "Server URL"));
        assert!(
            labels(&output)
                .iter()
                .any(|text| text.starts_with("Server: https://localhost:8443")),
            "{:?}",
            labels(&output)
        );
        assert!(
            buttons(&output)
                .iter()
                .any(|(name, _)| name == "Change server")
        );

        form.error = Some(Key::TlsError);
        form.focus = true;
        let output = settle(&ctx, &mut form, &mut state);
        assert!(has_label(&output, "Server URL"));
        assert_eq!(focused(&ctx), Some(server_id()));

        // The row stays open once it was needed.
        form.error = None;
        let output = settle(&ctx, &mut form, &mut state);
        assert!(has_label(&output, "Server URL"));
    }

    #[test]
    fn wrong_credentials_show_under_the_password_and_focus_it() {
        let ctx = setup();
        let mut form = Form {
            server: "https://localhost:8443".into(),
            username: "ana".into(),
            error: Some(Key::InvalidCredentials),
            focus: true,
            ..Form::default()
        };
        let mut state = State::default();
        let output = settle(&ctx, &mut form, &mut state);
        assert!(has_label(&output, "Incorrect username or password."));
        assert_eq!(focused(&ctx), Some(password_id()));
        assert!(!has_label(&output, "Server URL"));
    }

    #[test]
    fn the_password_eye_resets_when_signing_in() {
        let ctx = setup();
        let mut form = Form {
            server: "https://localhost:8443".into(),
            username: "ana".into(),
            password: "a long enough password".into(),
            ..Form::default()
        };
        let mut state = State {
            reveal: true,
            ..State::default()
        };
        let (action, _) = frame(&ctx, &mut form, &mut state, vec![enter()]);
        assert!(matches!(action, Some(Submit::SignIn)));
        assert!(!state.reveal);
    }

    #[test]
    fn the_card_lays_out_at_760_by_480() {
        let ctx = setup();
        let mut form = Form::default();
        let mut state = State::default();
        for _ in 0..3 {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(760.0, 480.0))),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let view = View {
                    server: &mut form.server,
                    username: &mut form.username,
                    password: &mut form.password,
                    error: None,
                    pending: false,
                    enabled: true,
                    allow_guest_button: true,
                    guest_available: true,
                    focus: false,
                    icon: None,
                };
                show(ui, Lang::En, view, &mut state);
            });
            output.textures_delta.clear();
        }
        assert!(state.card_height > 0.0);
    }
}
