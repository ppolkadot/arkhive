use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin, Stroke, TextStyle,
    Theme, Ui,
};

pub const BG: Color32 = Color32::from_rgb(11, 11, 12);
pub const ELEVATED: Color32 = Color32::from_rgb(17, 18, 20);
pub const SECONDARY: Color32 = Color32::from_rgb(26, 27, 30);
pub const TEXT: Color32 = Color32::from_rgb(245, 245, 245);
pub const MUTED: Color32 = Color32::from_rgb(161, 161, 170);
pub const ACCENT: Color32 = Color32::from_rgb(169, 188, 182);
pub const ERROR: Color32 = Color32::from_rgb(225, 153, 148);
pub const BORDER: Color32 = Color32::from_rgb(46, 48, 52);
pub const SELECTED: Color32 = Color32::from_rgb(34, 43, 41);
pub const SELECTED_BORDER: Color32 = Color32::from_rgb(81, 106, 98);
pub const ICON: &[u8] = include_bytes!("../../../assets/icon.png");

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
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(8.0, 4.0);
        style.spacing.interact_size.y = 28.0;
        style.spacing.text_edit_width = 288.0;
        style
            .text_styles
            .insert(TextStyle::Small, FontId::proportional(12.0));
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(14.0));
        style.text_styles.insert(TextStyle::Button, medium(13.0));
        style.text_styles.insert(TextStyle::Heading, medium(23.0));
        let visual = &mut style.visuals;
        visual.panel_fill = BG;
        visual.window_fill = ELEVATED;
        visual.extreme_bg_color = ELEVATED;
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
            widget.corner_radius = 5.into();
            widget.expansion = 0.0;
        }
        widgets.noninteractive.fg_stroke = Stroke::new(1.0, MUTED);
        widgets.hovered.bg_stroke = Stroke::new(1.0, SELECTED_BORDER);
        widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
        widgets.open.bg_stroke = Stroke::new(1.0, ACCENT);
    });
}

pub fn chip(ui: &mut Ui, text: impl Into<egui::WidgetText>, color: Color32) -> egui::Response {
    Frame::new()
        .fill(SECONDARY)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(4)
        .inner_margin(Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(
                text.into()
                    .color(color)
                    .fallback_text_style(TextStyle::Small),
            )
        })
        .response
}

pub fn set_motion(ctx: &egui::Context, reduce: bool) {
    ctx.style_mut_of(Theme::Dark, |style| {
        style.animation_time = if reduce { 0.0 } else { 0.15 }
    });
}

pub fn animated(ui: &Ui, id: egui::Id, target: bool) -> f32 {
    ui.ctx()
        .animate_bool_with_time(id, target, ui.style().animation_time)
}

pub fn selectable_chip(ui: &mut Ui, text: &str, selected: bool) -> egui::Response {
    let content = ui
        .painter()
        .layout_no_wrap(text.to_owned(), medium(12.0), TEXT);
    let size = content.size() + egui::vec2(16.0, 8.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, text));
    let hover = animated(
        ui,
        response.id.with("hover"),
        response.hovered() || response.has_focus(),
    );
    let selection = animated(ui, response.id.with("selection"), selected);
    let fill = ELEVATED
        .lerp_to_gamma(SECONDARY, hover)
        .lerp_to_gamma(SELECTED, selection);
    let border = BORDER.lerp_to_gamma(SELECTED_BORDER, hover.max(selection));
    ui.painter().rect(
        rect,
        4,
        fill,
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );
    ui.painter()
        .galley(rect.center() - content.size() * 0.5, content, TEXT);
    response
}
