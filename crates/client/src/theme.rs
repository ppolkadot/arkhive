use chrono::NaiveDate;
use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Id, Margin,
    Response, RichText, Role, Stroke, StrokeKind, TextStyle, Theme, Ui, WidgetInfo, WidgetText,
};

use crate::i18n::{Key, Lang, short_date, t};
use crate::icons;

pub const BG: Color32 = Color32::from_rgb(11, 11, 12);
pub const ELEVATED: Color32 = Color32::from_rgb(17, 18, 20);
pub const SECONDARY: Color32 = Color32::from_rgb(26, 27, 30);
pub const HOVER: Color32 = Color32::from_rgb(33, 35, 39);
pub const ACTIVE: Color32 = Color32::from_rgb(40, 42, 47);
pub const TEXT: Color32 = Color32::from_rgb(245, 245, 245);
pub const MUTED: Color32 = Color32::from_rgb(161, 161, 170);
pub const ACCENT: Color32 = Color32::from_rgb(169, 188, 182);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(185, 203, 197);
pub const ACCENT_ACTIVE: Color32 = Color32::from_rgb(150, 169, 163);
pub const FOCUS: Color32 = ACCENT;
pub const ERROR: Color32 = Color32::from_rgb(225, 153, 148);
pub const ERROR_BG: Color32 = Color32::from_rgb(44, 27, 27);
pub const ERROR_BORDER: Color32 = Color32::from_rgb(156, 92, 88);
pub const WARNING: Color32 = Color32::from_rgb(222, 190, 140);
pub const BORDER: Color32 = Color32::from_rgb(46, 48, 52);
pub const SELECTED: Color32 = Color32::from_rgb(34, 43, 41);
pub const SELECTED_BORDER: Color32 = Color32::from_rgb(92, 120, 111);
pub const ICON: &[u8] = include_bytes!("../../../assets/icon.png");

pub mod space {
    pub const XS: f32 = 4.0;
    pub const SM: f32 = 8.0;
    pub const MD: f32 = 12.0;
    pub const LG: f32 = 16.0;
    pub const XL: f32 = 24.0;
    pub const XXL: f32 = 32.0;
}

pub mod radius {
    pub const TAG: u8 = 4;
    pub const CONTROL: u8 = 6;
    pub const CARD: u8 = 8;
}

pub mod text {
    pub const META: f32 = 12.0;
    /// Line heights for list rows, so two-line snippets fit a fixed row.
    pub const META_LINE: f32 = 15.0;
    pub const BODY_LINE: f32 = 18.0;
    pub const UI: f32 = 13.0;
    pub const BODY: f32 = 14.0;
    pub const READ: f32 = 15.0;
    pub const SUBHEAD: f32 = 16.0;
    pub const H2: f32 = 20.0;
    pub const TITLE: f32 = 28.0;
}

pub const CONTROL: f32 = 28.0;
pub const CONTROL_SM: f32 = 24.0;
/// Accent bar on the edge of a selected row.
pub const SELECTION_BAR: f32 = 3.0;
pub const XXL_CONTROL: f32 = 32.0;
pub const ICON_SM: f32 = 14.0;
pub const ICON_MD: f32 = 16.0;
pub const ICON_LG: f32 = 18.0;

pub fn pad(horizontal: f32, vertical: f32) -> Margin {
    Margin::symmetric(horizontal as i8, vertical as i8)
}

pub fn pad_all(value: f32) -> Margin {
    Margin::same(value as i8)
}

fn medium_family() -> FontFamily {
    FontFamily::Name("Manrope Medium".into())
}

pub fn medium(size: f32) -> FontId {
    FontId::new(size, medium_family())
}

pub fn apply(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "Phosphor".into(),
        FontData::from_static(include_bytes!("../../../assets/fonts/Phosphor-Regular.ttf")).into(),
    );
    fonts
        .families
        .insert(crate::icons::family(), vec!["Phosphor".into()]);
    fonts.font_data.insert(
        "Manrope".into(),
        FontData::from_static(include_bytes!("../../../assets/fonts/Manrope-Regular.ttf")).into(),
    );
    fonts.font_data.insert(
        "Manrope Medium".into(),
        FontData::from_static(include_bytes!("../../../assets/fonts/Manrope-Medium.ttf")).into(),
    );
    if let Some(proportional) = fonts.families.get_mut(&FontFamily::Proportional) {
        proportional.insert(0, "Manrope".into());
        let mut medium = proportional.clone();
        medium[0] = "Manrope Medium".into();
        fonts.families.insert(medium_family(), medium);
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(Theme::Dark);
    ctx.style_mut_of(Theme::Dark, |style| {
        style.spacing.item_spacing = egui::vec2(space::SM, space::SM);
        style.spacing.button_padding = egui::vec2(space::MD, 6.0);
        style.spacing.interact_size.y = CONTROL;
        style.spacing.text_edit_width = 288.0;
        style
            .text_styles
            .insert(TextStyle::Small, FontId::proportional(text::META));
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(text::BODY));
        style
            .text_styles
            .insert(TextStyle::Button, medium(text::UI));
        style
            .text_styles
            .insert(TextStyle::Heading, medium(text::H2));
        style
            .text_styles
            .insert(TextStyle::Monospace, FontId::monospace(text::META));
        let visual = &mut style.visuals;
        visual.panel_fill = BG;
        visual.window_fill = ELEVATED;
        visual.extreme_bg_color = BG;
        visual.faint_bg_color = SECONDARY;
        visual.code_bg_color = SECONDARY;
        visual.override_text_color = Some(TEXT);
        visual.weak_text_color = Some(MUTED);
        visual.hyperlink_color = ACCENT;
        visual.error_fg_color = ERROR;
        visual.selection.bg_fill = SELECTED;
        visual.selection.stroke = Stroke::new(1.0, ACCENT);
        visual.window_stroke = Stroke::new(1.0, BORDER);
        visual.window_shadow = egui::epaint::Shadow::NONE;
        visual.popup_shadow = egui::epaint::Shadow::NONE;
        let widgets = &mut visual.widgets;
        for widget in [
            &mut widgets.noninteractive,
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.active,
            &mut widgets.open,
        ] {
            widget.bg_fill = ELEVATED;
            widget.weak_bg_fill = SECONDARY;
            widget.bg_stroke = Stroke::new(1.0, BORDER);
            widget.fg_stroke = Stroke::new(1.0, TEXT);
            widget.corner_radius = radius::CONTROL.into();
            widget.expansion = 0.0;
        }
        widgets.noninteractive.fg_stroke = Stroke::new(1.0, MUTED);
        widgets.hovered.bg_fill = HOVER;
        widgets.hovered.weak_bg_fill = HOVER;
        widgets.hovered.bg_stroke = Stroke::new(1.0, SELECTED_BORDER);
        widgets.active.bg_fill = ACTIVE;
        widgets.active.weak_bg_fill = ACTIVE;
        widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
        widgets.open.bg_stroke = Stroke::new(1.0, ACCENT);
    });
}

pub fn chip(ui: &mut Ui, text: impl Into<egui::WidgetText>, color: Color32) -> egui::Response {
    Frame::new()
        .fill(SECONDARY)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(radius::TAG)
        .inner_margin(pad(space::SM, 2.0))
        .show(ui, |ui| {
            ui.label(
                text.into()
                    .color(color)
                    .fallback_text_style(TextStyle::Small),
            )
        })
        .response
}

/// Static metadata such as tags and access. No border, so it does not read as a button.
pub fn meta_tag(ui: &mut Ui, text: impl Into<WidgetText>, color: Color32) -> Response {
    ui.label(
        text.into()
            .color(color)
            .fallback_text_style(TextStyle::Small),
    )
}

/// Bordered key hint such as Ctrl+K.
pub fn keycap(ui: &mut Ui, text: &str) -> Response {
    Frame::new()
        .fill(SECONDARY)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(radius::TAG)
        .inner_margin(pad(space::SM - 1.0, 1.0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).font(medium(text::META)).color(MUTED))
        })
        .response
}

pub fn set_motion(ctx: &egui::Context, reduce: bool) {
    ctx.style_mut_of(Theme::Dark, |style| {
        style.animation_time = if reduce { 0.0 } else { 0.15 };
        style.scroll_animation = if reduce {
            egui::style::ScrollAnimation::none()
        } else {
            egui::style::ScrollAnimation::default()
        };
    });
}

pub fn reduced_motion(ui: &Ui) -> bool {
    ui.style().animation_time <= 0.0
}

pub fn animated(ui: &Ui, id: egui::Id, target: bool) -> f32 {
    ui.ctx().animate_bool_with_time_and_easing(
        id,
        target,
        ui.style().animation_time,
        egui::emath::easing::cubic_out,
    )
}

/// Same as [`animated`] with explicit fade times in seconds. Zero under reduced motion.
pub fn animated_for(ui: &Ui, id: egui::Id, target: bool, rise: f32, fall: f32) -> f32 {
    let time = if reduced_motion(ui) {
        0.0
    } else if target {
        rise
    } else {
        fall
    };
    ui.ctx()
        .animate_bool_with_time_and_easing(id, target, time, egui::emath::easing::cubic_out)
}

fn keyboard_id() -> Id {
    Id::unique("keyboard-focus")
}

/// Remembers whether the last input was the keyboard or the pointer.
/// Call once per frame before drawing.
pub fn track_input(ctx: &egui::Context) {
    let last = ctx.input(|input| {
        input.events.iter().fold(None, |last, event| match event {
            egui::Event::Key { pressed: true, .. } => Some(true),
            egui::Event::PointerButton { pressed: true, .. } => Some(false),
            _ => last,
        })
    });
    if let Some(keyboard) = last {
        ctx.data_mut(|data| data.insert_temp(keyboard_id(), keyboard));
    }
}

fn keyboard_active(ctx: &egui::Context) -> bool {
    ctx.data(|data| data.get_temp::<bool>(keyboard_id()))
        .unwrap_or(false)
}

/// Paints the focus ring when a widget has focus from the keyboard.
pub fn focus_ring(ui: &Ui, response: &Response, radius: impl Into<CornerRadius>) {
    if response.has_focus() && keyboard_active(ui.ctx()) {
        ui.painter().rect_stroke(
            response.rect,
            radius,
            Stroke::new(2.0, FOCUS),
            StrokeKind::Inside,
        );
    }
}

fn button_scope<R>(
    ui: &mut Ui,
    fills: [Color32; 3],
    border: Color32,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    ui.scope(|ui| {
        let widgets = &mut ui.style_mut().visuals.widgets;
        for (widget, fill) in [
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.active,
        ]
        .into_iter()
        .zip(fills)
        {
            widget.weak_bg_fill = fill;
            widget.bg_fill = fill;
            widget.bg_stroke = Stroke::new(1.0, border);
        }
        add(ui)
    })
    .inner
}

pub fn primary_button(ui: &mut Ui, text: impl Into<WidgetText>, enabled: bool) -> Response {
    let text = text.into().color(BG);
    let response = button_scope(ui, [ACCENT, ACCENT_HOVER, ACCENT_ACTIVE], ACCENT, |ui| {
        ui.add_enabled(enabled, egui::Button::new(text))
    });
    focus_ring(ui, &response, radius::CONTROL);
    response
}

pub fn danger_button(ui: &mut Ui, text: impl Into<WidgetText>, enabled: bool) -> Response {
    let text = text.into().color(ERROR);
    let hover = Color32::from_rgb(54, 32, 32);
    let active = Color32::from_rgb(66, 38, 38);
    let response = button_scope(ui, [ERROR_BG, hover, active], ERROR_BORDER, |ui| {
        ui.add_enabled(enabled, egui::Button::new(text))
    });
    focus_ring(ui, &response, radius::CONTROL);
    response
}

/// Default button with the keyboard focus ring.
pub fn plain_button(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    let response = ui.add_enabled(enabled, egui::Button::new(text));
    focus_ring(ui, &response, radius::CONTROL);
    response
}

/// Inline bar that replaces a form footer while asking to drop unsaved changes.
/// `Some(true)` discards, `Some(false)` keeps editing. `focus_keep` moves focus to
/// Keep editing once.
pub fn discard_bar(ui: &mut Ui, lang: Lang, focus_keep: &mut bool) -> Option<bool> {
    let mut choice = None;
    Frame::new()
        .fill(ERROR_BG)
        .stroke(Stroke::new(1.0, ERROR_BORDER))
        .corner_radius(radius::CONTROL)
        .inner_margin(pad(space::MD, space::SM))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if danger_button(ui, t(lang, Key::Discard), true).clicked() {
                    choice = Some(true);
                }
                let keep = plain_button(ui, t(lang, Key::KeepEditing), true);
                if std::mem::take(focus_keep) {
                    keep.request_focus();
                }
                if keep.clicked() {
                    choice = Some(false);
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(t(lang, Key::DiscardQuestion)).color(TEXT))
                            .truncate(),
                    );
                });
            });
        });
    choice
}

pub fn modal(id: Id) -> egui::Modal {
    egui::Modal::new(id)
        .backdrop_color(Color32::from_black_alpha(180))
        .frame(
            Frame::new()
                .fill(ELEVATED)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(radius::CARD)
                .inner_margin(pad_all(space::XL)),
        )
}

/// Names a widget for screen readers. The visible label is a plain label above it.
pub fn name(ui: &Ui, response: &Response, label: &str) {
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(label);
    });
}

/// Label above the control, then helper text or an error below it.
/// An error also recolours the control border inside `contents`.
pub fn form_field<R>(
    ui: &mut Ui,
    label: &str,
    helper: Option<&str>,
    error: Option<&str>,
    contents: impl FnOnce(&mut Ui) -> R,
) -> R {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = space::XS;
        ui.label(RichText::new(label).font(medium(text::META)).color(MUTED));
        let result = if error.is_some() {
            ui.scope(|ui| {
                let visuals = &mut ui.style_mut().visuals;
                visuals.selection.stroke = Stroke::new(1.0, ERROR_BORDER);
                for widget in [
                    &mut visuals.widgets.inactive,
                    &mut visuals.widgets.hovered,
                    &mut visuals.widgets.active,
                ] {
                    widget.bg_stroke = Stroke::new(1.0, ERROR_BORDER);
                }
                contents(ui)
            })
            .inner
        } else {
            contents(ui)
        };
        if let Some(error) = error {
            ui.label(RichText::new(error).size(text::META).color(ERROR));
        } else if let Some(helper) = helper {
            ui.label(RichText::new(helper).size(text::META).color(MUTED));
        }
        result
    })
    .inner
}

/// Spinner that turns into a static glyph under reduced motion.
pub fn spinner(ui: &mut Ui, size: f32) -> Response {
    if reduced_motion(ui) {
        ui.label(icons::glyph(icons::SPINNER, size, ACCENT))
    } else {
        ui.add(egui::Spinner::new().size(size).color(ACCENT))
    }
}

/// Review state: glyph, date and, when late, the word Overdue.
pub fn review_stamp(ui: &mut Ui, lang: Lang, due: NaiveDate, overdue: bool) -> Response {
    let (glyph, color) = if overdue {
        (icons::WARNING, ERROR)
    } else {
        (icons::CALENDAR, MUTED)
    };
    let today = chrono::Local::now().date_naive();
    let mut text = format!("{} {}", t(lang, Key::Review), short_date(lang, due, today));
    if overdue {
        text.push_str(" · ");
        text.push_str(t(lang, Key::Overdue));
    }
    let response = ui.label(icons::label(glyph, &text, text::META, color));
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &text));
    response
}

fn chip_label(ui: &Ui, text: &str) -> std::sync::Arc<egui::Galley> {
    ui.painter()
        .layout_no_wrap(text.to_owned(), medium(text::META), TEXT)
}

/// Width [`selectable_chip`] takes for this text.
pub fn chip_width(ui: &Ui, text: &str) -> f32 {
    chip_label(ui, text).size().x + space::LG
}

pub fn selectable_chip(ui: &mut Ui, text: &str, selected: bool) -> egui::Response {
    let content = chip_label(ui, text);
    let size = content.size() + egui::vec2(space::LG, space::SM);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, text));
    let hover = animated(ui, response.id.with("hover"), response.hovered());
    let selection = animated(ui, response.id.with("selection"), selected);
    let fill = ELEVATED
        .lerp_to_gamma(HOVER, hover)
        .lerp_to_gamma(SELECTED, selection);
    let border = BORDER.lerp_to_gamma(SELECTED_BORDER, hover.max(selection));
    ui.painter().rect(
        rect,
        radius::TAG,
        fill,
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );
    ui.painter()
        .galley(rect.center() - content.size() * 0.5, content, TEXT);
    focus_ring(ui, &response, radius::TAG);
    response
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use eframe::egui::epaint::{ClippedShape, Shape};
    use eframe::egui::{Event, Key as EguiKey, Modifiers, RawInput, Rect, Sense, vec2};

    pub(crate) fn input(events: Vec<Event>) -> RawInput {
        RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1100.0, 700.0))),
            events,
            ..Default::default()
        }
    }

    /// One frame with the textures delta cleared, as egui requires before dropping it.
    pub(crate) fn run(
        ctx: &egui::Context,
        events: Vec<Event>,
        add: impl FnMut(&mut Ui),
    ) -> egui::FullOutput {
        let mut output = ctx.run_ui(input(events), add);
        output.textures_delta.clear();
        output
    }

    /// Accessibility labels of every node in the frame's tree update.
    pub(crate) fn labels(output: &egui::FullOutput) -> Vec<String> {
        output
            .platform_output
            .accesskit_update
            .iter()
            .flat_map(|update| update.nodes.iter())
            .filter_map(|(_, node)| node.label().or_else(|| node.value()).map(str::to_owned))
            .collect()
    }

    fn has_ring(shapes: &[ClippedShape]) -> bool {
        fn walk(shape: &Shape) -> bool {
            match shape {
                Shape::Rect(rect) => rect.stroke.color == FOCUS && rect.stroke.width == 2.0,
                Shape::Vec(shapes) => shapes.iter().any(walk),
                _ => false,
            }
        }
        shapes.iter().any(|clipped| walk(&clipped.shape))
    }

    fn key_press(key: EguiKey) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    fn pointer_press() -> Event {
        Event::PointerButton {
            pos: egui::pos2(500.0, 500.0),
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }
    }

    /// Runs one frame with a single focusable widget that asks for focus.
    /// Returns whether it had focus and whether the ring was painted.
    fn frame(ctx: &egui::Context, events: Vec<Event>) -> (bool, bool) {
        let mut focused = false;
        let output = run(ctx, events, |ui| {
            track_input(ui.ctx());
            let response = ui.allocate_response(vec2(60.0, 24.0), Sense::click());
            response.request_focus();
            focus_ring(ui, &response, radius::CONTROL);
            focused = response.has_focus();
        });
        (focused, has_ring(&output.shapes))
    }

    #[test]
    fn focus_ring_shows_for_keyboard_focus_only() {
        let ctx = egui::Context::default();
        frame(&ctx, vec![pointer_press()]);
        frame(&ctx, vec![]);
        let (focused, ring) = frame(&ctx, vec![]);
        assert!(focused, "widget should hold focus");
        assert!(!ring, "no ring after a pointer press");

        let (focused, ring) = frame(&ctx, vec![key_press(EguiKey::ArrowRight)]);
        assert!(focused, "widget should keep focus");
        assert!(ring, "ring after a key press");

        frame(&ctx, vec![pointer_press()]);
        let (_, ring) = frame(&ctx, vec![]);
        assert!(!ring, "ring goes away after the pointer is used again");
    }

    #[test]
    fn tab_focus_stays_inside_the_modal() {
        let ctx = egui::Context::default();
        let frame = |events| {
            let mut ids = Vec::new();
            let mut background = None;
            run(&ctx, events, |ui| {
                background = Some(ui.add(egui::Button::new("Background")).id);
                modal(Id::unique("test-modal")).show(ui.ctx(), |ui| {
                    ids.push(ui.add(egui::Button::new("First")).id);
                    ids.push(ui.add(egui::Button::new("Second")).id);
                });
            });
            (ctx.memory(|memory| memory.focused()), background, ids)
        };

        let (_, background, ids) = frame(vec![]);
        let first = ids[0];
        let second = ids[1];
        assert_ne!(first, background.unwrap());

        let mut seen = Vec::new();
        for _ in 0..5 {
            let (focused, _, _) = frame(vec![key_press(EguiKey::Tab)]);
            if let Some(id) = focused {
                assert!(ids.contains(&id), "focus left the modal: {id:?}");
                seen.push(id);
            }
        }
        assert!(seen.contains(&first) && seen.contains(&second), "{seen:?}");
    }

    #[test]
    fn reduced_motion_zeroes_animation_and_scroll_time() {
        let ctx = egui::Context::default();
        apply(&ctx);
        set_motion(&ctx, true);
        let style = ctx.style_of(Theme::Dark);
        assert_eq!(style.animation_time, 0.0);
        assert_eq!(style.scroll_animation, egui::style::ScrollAnimation::none());
        set_motion(&ctx, false);
        let style = ctx.style_of(Theme::Dark);
        assert!(style.animation_time > 0.0);
        assert_ne!(style.scroll_animation, egui::style::ScrollAnimation::none());
    }
}
