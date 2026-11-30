use eframe::egui::{self, Frame, Margin, RichText, ScrollArea, Ui};
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use shared::{AccessLevel, Document};

use crate::i18n::{Key, Lang, date, t};
use crate::views::{Load, search};
use crate::{icons, theme};

pub enum Action {
    None,
    Retry,
    Pin,
    Edit,
    Print,
    CopyReference,
}

pub fn show(
    ui: &mut Ui,
    lang: Lang,
    load: &Load<Document>,
    cache: &mut CommonMarkCache,
    version: u64,
    pinned: bool,
    staff: bool,
) -> Action {
    egui::CentralPanel::default()
        .frame(Frame::new().fill(theme::BG))
        .show(ui, |ui| match load {
            Load::Empty => {
                ui.centered_and_justified(|ui| {
                    ui.label(RichText::new(t(lang, Key::SelectDocument)).color(theme::MUTED));
                });
                Action::None
            }
            Load::Loading => {
                ui.centered_and_justified(|ui| {
                    ui.add(egui::Spinner::new().size(20.0).color(theme::ACCENT))
                        .on_hover_text(t(lang, Key::Loading));
                });
                Action::None
            }
            Load::Failed(error) => {
                Frame::new()
                    .inner_margin(Margin::same(24))
                    .show(ui, |ui| {
                        ui.label(RichText::new(t(lang, error.key())).color(theme::ERROR));
                        if ui.button(t(lang, Key::Retry)).clicked() {
                            Action::Retry
                        } else {
                            Action::None
                        }
                    })
                    .inner
            }
            Load::Ready(document) => {
                let mut action = Action::None;
                ScrollArea::vertical()
                    .id_salt(("document-body", version))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        Frame::new().inner_margin(Margin::same(24)).show(ui, |ui| {
                            ui.set_max_width(ui.available_width().min(760.0));
                            ui.horizontal_wrapped(|ui| {
                                let pin = ui
                                    .add(search::pin_button(pinned))
                                    .on_hover_text(search::pin_label(lang, pinned));
                                pin.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::Role::Button,
                                        true,
                                        search::pin_label(lang, pinned),
                                    )
                                });
                                if pin.clicked() {
                                    action = Action::Pin;
                                }
                                if staff
                                    && ui
                                        .add(icons::action(icons::EDIT, t(lang, Key::EditDocument)))
                                        .clicked()
                                {
                                    action = Action::Edit;
                                }
                                if ui.button(t(lang, Key::Print)).clicked() {
                                    action = Action::Print;
                                }
                                if ui.button(t(lang, Key::CopyReference)).clicked() {
                                    action = Action::CopyReference;
                                }
                            });
                            header(ui, lang, document);
                            ui.add_space(12.0);
                            ui.separator();
                            ui.add_space(12.0);
                            CommonMarkViewer::new().show(ui, cache, &document.body);
                        });
                    });
                action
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
    if let Some(due) = meta.review_due {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!("{} {}", t(lang, Key::ReviewDate), date(lang, due)))
                    .size(13.0)
                    .color(theme::MUTED),
            );
            if meta.is_overdue(chrono::Utc::now().date_naive()) {
                theme::chip(ui, t(lang, Key::Overdue), theme::ERROR);
            }
        });
    }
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

pub fn reference(title: &str, id: &str) -> String {
    format!("{title} ({id})")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_includes_title_and_id() {
        assert_eq!(
            reference("Revisão diária", "daily-review"),
            "Revisão diária (daily-review)"
        );
    }
}
