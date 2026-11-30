use eframe::egui::{Align2, Area, Context, Frame, Id, Order, Pos2, RichText, Stroke};

use crate::i18n::{Key, Lang, t};
use crate::{icons, theme};

const WIDTH: f32 = 360.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Info,
    Error,
    Busy,
}

pub struct Toast<'a> {
    pub kind: Kind,
    pub text: &'a str,
    pub opacity: f32,
}

/// Draws the toast with its bottom right corner at `corner`.
/// Returns true when the person dismisses it.
pub fn show(ctx: &Context, lang: Lang, corner: Pos2, toast: Toast<'_>) -> bool {
    let Toast {
        kind,
        text,
        opacity,
    } = toast;
    let (fill, border, color) = match kind {
        Kind::Error => (theme::ERROR_BG, theme::ERROR_BORDER, theme::ERROR),
        _ => (theme::ELEVATED, theme::BORDER, theme::TEXT),
    };
    Area::new(Id::unique("toast"))
        .order(Order::Foreground)
        .pivot(Align2::RIGHT_BOTTOM)
        .fixed_pos(corner)
        .show(ctx, |ui| {
            ui.multiply_opacity(opacity);
            Frame::new()
                .fill(fill)
                .stroke(Stroke::new(1.0, border))
                .corner_radius(theme::radius::CARD)
                .inner_margin(theme::pad(theme::space::MD, theme::space::SM))
                .show(ui, |ui| {
                    ui.set_max_width(WIDTH);
                    ui.horizontal(|ui| {
                        match kind {
                            Kind::Info => {
                                ui.label(icons::glyph(icons::CHECK, theme::ICON_MD, theme::ACCENT));
                            }
                            Kind::Error => {
                                ui.label(icons::glyph(
                                    icons::WARNING,
                                    theme::ICON_MD,
                                    theme::ERROR,
                                ));
                            }
                            Kind::Busy => {
                                theme::spinner(ui, theme::ICON_SM);
                            }
                        }
                        ui.label(RichText::new(text).color(color));
                        kind == Kind::Error
                            && icons::icon_button(ui, icons::X, t(lang, Key::Dismiss), true)
                                .clicked()
                    })
                    .inner
                })
                .inner
        })
        .inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::tests::{labels, run};

    fn shown(kind: Kind) -> Vec<String> {
        let ctx = Context::default();
        ctx.enable_accesskit();
        // The first pass only measures an area that pivots on its size.
        let draw = |ui: &mut eframe::egui::Ui| {
            show(
                ui.ctx(),
                Lang::En,
                Pos2::new(900.0, 600.0),
                Toast {
                    kind,
                    text: "Document saved",
                    opacity: 1.0,
                },
            );
        };
        run(&ctx, vec![], draw);
        labels(&run(&ctx, vec![], draw))
    }

    #[test]
    fn only_errors_get_a_dismiss_button() {
        let dismiss = t(Lang::En, Key::Dismiss);
        assert!(shown(Kind::Error).iter().any(|label| label == dismiss));
        assert!(!shown(Kind::Info).iter().any(|label| label == dismiss));
        assert!(!shown(Kind::Busy).iter().any(|label| label == dismiss));
        assert!(
            shown(Kind::Info)
                .iter()
                .any(|label| label == "Document saved")
        );
    }
}
