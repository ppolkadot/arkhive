use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin, RichText, Stroke,
    TextStyle, Theme, Ui,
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

pub fn chip(ui: &mut Ui, text: &str, color: Color32) -> egui::Response {
    Frame::new()
        .fill(SECONDARY)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(4)
        .inner_margin(Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.0).color(color))
        })
        .response
}
