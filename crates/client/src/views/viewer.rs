use eframe::egui::{self, Frame, Margin, RichText, ScrollArea, Ui};
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use shared::{AccessLevel, AttachmentInfo, Document};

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
    Attach,
    SaveAttachment(String),
    DeleteAttachment(String),
    RetryAttachments,
}

pub struct ViewState<'a> {
    pub version: u64,
    pub pinned: bool,
    pub staff: bool,
    pub attachments: &'a Load<Vec<AttachmentInfo>>,
    pub busy: bool,
    pub transferring: bool,
    pub confirm_delete: &'a mut Option<String>,
}

pub fn show(
    ui: &mut Ui,
    lang: Lang,
    load: &Load<Document>,
    cache: &mut CommonMarkCache,
    mut state: ViewState<'_>,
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
                    .id_salt(("document-body", state.version))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        Frame::new().inner_margin(Margin::same(24)).show(ui, |ui| {
                            ui.set_max_width(ui.available_width().min(760.0));
                            ui.horizontal_wrapped(|ui| {
                                let pin = ui
                                    .add(search::pin_button(state.pinned))
                                    .on_hover_text(search::pin_label(lang, state.pinned));
                                pin.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::Role::Button,
                                        true,
                                        search::pin_label(lang, state.pinned),
                                    )
                                });
                                if pin.clicked() {
                                    action = Action::Pin;
                                }
                                if state.staff
                                    && ui
                                        .add(icons::action(icons::EDIT, t(lang, Key::EditDocument)))
                                        .clicked()
                                {
                                    action = Action::Edit;
                                }
                                if state.staff
                                    && ui
                                        .add_enabled(
                                            !state.busy,
                                            egui::Button::new(t(lang, Key::Attach)),
                                        )
                                        .clicked()
                                {
                                    action = Action::Attach;
                                }
                                if ui.button(t(lang, Key::Print)).clicked() {
                                    action = Action::Print;
                                }
                                if ui.button(t(lang, Key::CopyReference)).clicked() {
                                    action = Action::CopyReference;
                                }
                                if state.transferring {
                                    ui.spinner().on_hover_text(t(lang, Key::Loading));
                                }
                            });
                            header(ui, lang, document);
                            ui.add_space(12.0);
                            ui.separator();
                            ui.add_space(12.0);
                            CommonMarkViewer::new().show(ui, cache, &document.body);
                            if let Some(selected) =
                                attachment_list(ui, lang, document.meta.access, &mut state)
                            {
                                action = selected;
                            }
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
            if meta.is_overdue(chrono::Local::now().date_naive()) {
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

fn attachment_list(
    ui: &mut Ui,
    lang: Lang,
    access: AccessLevel,
    state: &mut ViewState<'_>,
) -> Option<Action> {
    ui.add_space(16.0);
    ui.separator();
    ui.add_space(8.0);
    ui.heading(t(lang, Key::Files));
    if state.staff && access == AccessLevel::Public {
        ui.colored_label(theme::MUTED, t(lang, Key::PublicAttachments));
    }
    match state.attachments {
        Load::Empty | Load::Loading => {
            ui.spinner().on_hover_text(t(lang, Key::Loading));
        }
        Load::Failed(error) => {
            ui.colored_label(theme::ERROR, t(lang, error.key()));
            if ui.button(t(lang, Key::Retry)).clicked() {
                return Some(Action::RetryAttachments);
            }
        }
        Load::Ready(files) if files.is_empty() => {
            ui.colored_label(theme::MUTED, t(lang, Key::EmptyFiles));
        }
        Load::Ready(files) => {
            for file in files {
                let action = ui
                    .push_id(&file.name, |ui| {
                        ui.add(egui::Label::new(&file.name).truncate())
                            .on_hover_text(&file.name);
                        ui.horizontal_wrapped(|ui| {
                            ui.colored_label(theme::MUTED, file_size(lang, file.size));
                            if ui
                                .add_enabled(
                                    !state.busy,
                                    egui::Button::new(t(lang, Key::SaveAttachment)),
                                )
                                .clicked()
                            {
                                return Some(Action::SaveAttachment(file.name.clone()));
                            }
                            if state.staff {
                                let confirming =
                                    state.confirm_delete.as_deref() == Some(file.name.as_str());
                                let label = if confirming {
                                    Key::ConfirmDeleteAttachment
                                } else {
                                    Key::DeleteAttachment
                                };
                                if ui
                                    .add_enabled(!state.busy, egui::Button::new(t(lang, label)))
                                    .clicked()
                                {
                                    if confirming {
                                        *state.confirm_delete = None;
                                        return Some(Action::DeleteAttachment(file.name.clone()));
                                    }
                                    *state.confirm_delete = Some(file.name.clone());
                                }
                                if confirming && ui.button(t(lang, Key::Cancel)).clicked() {
                                    *state.confirm_delete = None;
                                }
                            }
                            None
                        })
                        .inner
                    })
                    .inner;
                if action.is_some() {
                    return action;
                }
            }
        }
    }
    None
}

fn file_size(lang: Lang, bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = KIB * KIB;
    let (amount, unit) = match bytes {
        0..KIB => return format!("{bytes} B"),
        KIB..MIB => (bytes as f64 / KIB as f64, "KiB"),
        _ => (bytes as f64 / MIB as f64, "MiB"),
    };
    let value = format!("{amount:.1}");
    let value = match lang {
        Lang::En => value,
        Lang::Pt => value.replace('.', ","),
    };
    format!("{value} {unit}")
}

pub fn reference(title: &str, id: &str) -> String {
    format!("{title} ({id})")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_use_binary_units_and_locale_decimal_separator() {
        assert_eq!(file_size(Lang::En, 128), "128 B");
        assert_eq!(file_size(Lang::En, 1536), "1.5 KiB");
        assert_eq!(file_size(Lang::Pt, 2 * 1024 * 1024), "2,0 MiB");
    }

    #[test]
    fn reference_includes_title_and_id() {
        assert_eq!(
            reference("Revisão diária", "daily-review"),
            "Revisão diária (daily-review)"
        );
    }
}
