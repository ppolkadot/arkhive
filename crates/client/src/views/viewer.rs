use eframe::egui::{self, Frame, Margin, RichText, ScrollArea, Ui};
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use shared::{AccessLevel, Document};

use crate::i18n::{Key, Lang, date, t};
use crate::theme;
use crate::views::Load;

pub fn show(
    ui: &mut Ui,
    lang: Lang,
    load: &Load<Document>,
    cache: &mut CommonMarkCache,
    version: u64,
) -> bool {
    egui::CentralPanel::default()
        .frame(Frame::new().fill(theme::BG))
        .show(ui, |ui| match load {
            Load::Empty => {
                ui.centered_and_justified(|ui| {
                    ui.label(RichText::new(t(lang, Key::SelectDocument)).color(theme::MUTED));
                });
                false
            }
            Load::Loading => {
                ui.centered_and_justified(|ui| {
                    ui.add(egui::Spinner::new().size(20.0).color(theme::ACCENT))
                        .on_hover_text(t(lang, Key::Loading));
                });
                false
            }
            Load::Failed(error) => {
                Frame::new()
                    .inner_margin(Margin::same(24))
                    .show(ui, |ui| {
                        ui.label(RichText::new(t(lang, error.key())).color(theme::ERROR));
                        ui.button(t(lang, Key::Retry)).clicked()
                    })
                    .inner
            }
            Load::Ready(document) => {
                ScrollArea::vertical()
                    .id_salt(("document-body", version))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        Frame::new().inner_margin(Margin::same(24)).show(ui, |ui| {
                            ui.set_max_width(ui.available_width().min(760.0));
                            header(ui, lang, document);
                            ui.add_space(12.0);
                            ui.separator();
                            ui.add_space(12.0);
                            CommonMarkViewer::new().show(ui, cache, &document.body);
                        });
                    });
                false
            }
        })
        .inner
}

fn header(ui: &mut Ui, lang: Lang, document: &Document) {
    let meta = &document.meta;
    ui.heading(RichText::new(&meta.title).font(theme::medium(28.0)));
    ui.label(
        RichText::new(format!(
            "{} · {} {}",
            meta.department,
            t(lang, Key::Updated),
            date(lang, meta.updated),
        ))
        .size(13.0)
        .color(theme::MUTED),
    );
    ui.horizontal_wrapped(|ui| {
        let access = match meta.access {
            AccessLevel::Public => Key::Public,
            AccessLevel::Internal => Key::Internal,
        };
        theme::chip(ui, t(lang, access), theme::TEXT);
        for tag in &meta.tags {
            theme::chip(ui, tag, theme::MUTED);
        }
    });
}
