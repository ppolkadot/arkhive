use eframe::egui::{self, Color32, FontFamily, FontId, RichText, WidgetText};

pub const SEARCH: &str = "\u{e30c}";
pub const STAR: &str = "\u{e46a}";
pub const RELOAD: &str = "\u{e094}";
pub const EDIT: &str = "\u{e3b4}";
pub const USER: &str = "\u{e4c2}";
pub const ADMIN: &str = "\u{e270}";
pub const SIGN_OUT: &str = "\u{e42a}";
pub const LANGUAGE: &str = "\u{e4a2}";
pub const TLS: &str = "\u{e40c}";
pub const NEW: &str = "\u{e3d4}";

pub fn family() -> FontFamily {
    FontFamily::Name("Phosphor".into())
}

pub fn font(size: f32) -> FontId {
    FontId::new(size, family())
}

pub fn glyph(icon: &str, size: f32, color: Color32) -> RichText {
    RichText::new(icon).font(font(size)).color(color)
}

pub fn label(icon: &str, text: &str, size: f32, color: Color32) -> WidgetText {
    let mut job = egui::text::LayoutJob::default();
    job.append(icon, 0.0, egui::TextFormat::simple(font(size + 3.0), color));
    job.append(
        text,
        5.0,
        egui::TextFormat::simple(crate::theme::medium(size), color),
    );
    job.into()
}

pub fn action(icon: &str, text: &str) -> egui::Button<'static> {
    egui::Button::new(label(icon, text, 13.0, Color32::PLACEHOLDER))
}
