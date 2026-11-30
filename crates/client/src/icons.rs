use eframe::egui::{
    self, Color32, FontFamily, FontId, Response, RichText, Role, Ui, WidgetInfo, WidgetText,
};

use crate::theme;

pub const SEARCH: &str = "\u{e30c}";
pub const STAR: &str = "\u{e46a}";
pub const RELOAD: &str = "\u{e094}";
#[allow(dead_code)]
pub const EDIT: &str = "\u{e3b4}";
pub const USER: &str = "\u{e4c2}";
pub const ADMIN: &str = "\u{e270}";
pub const SIGN_OUT: &str = "\u{e42a}";
pub const LANGUAGE: &str = "\u{e4a2}";
pub const TLS: &str = "\u{e40c}";
pub const NEW: &str = "\u{e3d4}";
pub const PRINT: &str = "\u{e3dc}";
pub const COPY: &str = "\u{e1ca}";
pub const PAPERCLIP: &str = "\u{e39a}";
pub const DOWNLOAD: &str = "\u{e20c}";
pub const TRASH: &str = "\u{e4a6}";
pub const FILE: &str = "\u{e230}";
pub const FILE_PDF: &str = "\u{e702}";
pub const FILE_IMAGE: &str = "\u{ea24}";
pub const FILE_TEXT: &str = "\u{e23a}";
pub const LOCK: &str = "\u{e2fa}";
pub const GLOBE: &str = "\u{e288}";
pub const WARNING: &str = "\u{e4e0}";
pub const CHECK: &str = "\u{e182}";
pub const X: &str = "\u{e4f6}";
pub const EYE: &str = "\u{e220}";
pub const EYE_SLASH: &str = "\u{e224}";
// For the display menu in a later phase.
#[allow(dead_code)]
pub const GEAR: &str = "\u{e270}";
pub const CARET_DOWN: &str = "\u{e136}";
pub const CALENDAR: &str = "\u{e10a}";
pub const BACK: &str = "\u{e058}";
pub const SPINNER: &str = "\u{eb44}";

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
    let glyph_size = if size <= theme::text::META {
        theme::ICON_SM
    } else if size <= theme::text::UI {
        theme::ICON_MD
    } else {
        theme::ICON_LG
    };
    job.append(icon, 0.0, egui::TextFormat::simple(font(glyph_size), color));
    job.append(
        text,
        theme::space::XS,
        egui::TextFormat::simple(theme::medium(size), color),
    );
    job.into()
}

pub fn action(icon: &str, text: &str) -> egui::Button<'static> {
    egui::Button::new(label(icon, text, theme::text::UI, Color32::PLACEHOLDER))
}

/// Button with a glyph and a text. The accessibility label holds the text only.
pub fn action_button(ui: &mut Ui, icon: &str, text: &str, enabled: bool) -> Response {
    let response = ui.add_enabled(enabled, action(icon, text));
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, text));
    theme::focus_ring(ui, &response, theme::radius::CONTROL);
    response
}

/// Square button with only a glyph. `text` is the tooltip and the accessibility label.
pub fn icon_button(ui: &mut Ui, icon: &str, text: &str, enabled: bool) -> Response {
    let button = egui::Button::new(glyph(icon, theme::ICON_MD, Color32::PLACEHOLDER))
        .min_size(egui::vec2(theme::CONTROL, theme::CONTROL));
    let response = ui
        .scope(|ui| {
            let inset = (theme::CONTROL - theme::ICON_MD) / 2.0;
            ui.spacing_mut().button_padding = egui::vec2(inset, inset);
            ui.add_enabled(enabled, button)
        })
        .inner
        .on_hover_text(text);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, text));
    theme::focus_ring(ui, &response, theme::radius::CONTROL);
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::tests::{labels, run};

    fn private_use(text: &str) -> bool {
        text.chars().any(|c| ('\u{e000}'..='\u{f8ff}').contains(&c))
    }

    #[test]
    fn icon_buttons_expose_text_without_glyphs() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let output = run(&ctx, vec![], |ui| {
            action_button(ui, NEW, "New document", true);
            icon_button(ui, TRASH, "Delete", true);
        });
        let labels = labels(&output);
        assert!(labels.iter().any(|label| label == "New document"));
        assert!(labels.iter().any(|label| label == "Delete"));
        assert!(labels.iter().all(|label| !private_use(label)), "{labels:?}");
    }
}
