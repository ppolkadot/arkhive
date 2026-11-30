use eframe::egui::{self, Context, Id, Modal, TextEdit, Ui};
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use shared::api::{
    MAX_DEPARTMENT_NAME, MAX_DOCUMENT_REQUEST_BYTES, MAX_DOCUMENT_TITLE, MAX_TAG_LEN, MAX_TAGS,
};
use shared::{AccessLevel, Document, DocumentDraft, DocumentUpdate, ErrorCode, parse_iso_date};

use crate::i18n::{Key, Lang, t};
use crate::net::{DocumentSave, NetError};
use crate::theme;

pub enum Action {
    Close,
    Exit,
    Reload(String),
    Save(DocumentSave),
}

#[derive(Clone, Copy)]
enum Discard {
    Close,
    Exit,
    Reload,
}

#[derive(Clone, PartialEq, Eq)]
struct Fields {
    title: String,
    department: String,
    tags: String,
    access: AccessLevel,
    review_due: String,
    body: String,
}

pub struct Dialog {
    target: Option<(String, String)>,
    initial: Fields,
    fields: Fields,
    preview: bool,
    cache: CommonMarkCache,
    pending: bool,
    reloading: bool,
    conflict: bool,
    error: Option<Key>,
    discard: Option<Discard>,
}

impl Dialog {
    pub fn new(document: Option<&Document>) -> Self {
        let (target, fields) = match document {
            Some(document) => (
                Some((document.meta.id.clone(), document.revision.clone())),
                Fields {
                    title: document.meta.title.clone(),
                    department: document.meta.department.clone(),
                    tags: document.meta.tags.join("\n"),
                    access: document.meta.access,
                    review_due: document
                        .meta
                        .review_due
                        .map(|date| date.to_string())
                        .unwrap_or_default(),
                    body: document.body.clone(),
                },
            ),
            None => (
                None,
                Fields {
                    title: String::new(),
                    department: String::new(),
                    tags: String::new(),
                    access: AccessLevel::Internal,
                    review_due: String::new(),
                    body: String::new(),
                },
            ),
        };
        Self {
            target,
            initial: fields.clone(),
            fields,
            preview: false,
            cache: CommonMarkCache::default(),
            pending: false,
            reloading: false,
            conflict: false,
            error: None,
            discard: None,
        }
    }

    pub fn dirty(&self) -> bool {
        self.fields != self.initial
    }

    pub fn intercept_exit(&mut self) -> bool {
        if self.pending {
            return true;
        }
        if !self.dirty() {
            return false;
        }
        self.discard = Some(Discard::Exit);
        true
    }

    pub fn reloading(&self) -> bool {
        self.reloading
    }

    pub fn reload_result(&mut self, result: &Result<Document, NetError>) {
        match result {
            Ok(document) => *self = Self::new(Some(document)),
            Err(error) => {
                self.pending = false;
                self.reloading = false;
                self.error = Some(error.key());
            }
        }
    }

    pub fn save_failed(&mut self, error: NetError) {
        self.pending = false;
        self.conflict = error == NetError::Api(ErrorCode::Conflict) && self.target.is_some();
        self.error = Some(match error {
            NetError::Api(ErrorCode::Conflict) if self.conflict => Key::RevisionConflict,
            NetError::Api(ErrorCode::Conflict) => Key::DocumentTaken,
            _ => error.key(),
        });
    }

    pub fn connection_lost(&mut self) {
        self.pending = false;
        self.reloading = false;
        self.conflict = false;
        self.preview = false;
        self.error = Some(Key::DraftOffline);
    }

    pub fn show(&mut self, ctx: &Context, lang: Lang, connected: bool) -> Option<Action> {
        let response = Modal::new(Id::unique("document-editor")).show(ctx, |ui| {
            ui.set_width(
                ctx.content_rect()
                    .width()
                    .mul_add(0.85, 0.0)
                    .clamp(500.0, 780.0),
            );
            ui.heading(t(
                lang,
                if self.target.is_some() {
                    Key::EditDocument
                } else {
                    Key::NewDocument
                },
            ));
            if let Some(discard) = self.discard {
                ui.label(t(lang, Key::DiscardQuestion));
                return ui
                    .horizontal(|ui| {
                        if ui.button(t(lang, Key::KeepEditing)).clicked() {
                            self.discard = None;
                        }
                        if ui.button(t(lang, Key::Discard)).clicked() {
                            self.discard = None;
                            return self.discard_action(discard);
                        }
                        None
                    })
                    .inner;
            }
            ui.add_enabled_ui(!self.pending, |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.preview, false, t(lang, Key::Write));
                    ui.selectable_value(&mut self.preview, true, t(lang, Key::Preview));
                });
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 180.0).max(140.0))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        if self.preview {
                            ui.heading(&self.fields.title);
                            ui.label(&self.fields.department);
                            CommonMarkViewer::new()
                                .explicit_image_uri_scheme(true)
                                .show(ui, &mut self.cache, &self.fields.body);
                        } else {
                            self.write_form(ui, lang);
                        }
                    });
            });
            if let Some(error) = self.error {
                ui.colored_label(theme::ERROR, t(lang, error));
            }
            ui.horizontal(|ui| {
                if self.pending {
                    ui.spinner();
                    return None;
                }
                if ui.button(t(lang, Key::Close)).clicked() {
                    return self.request_discard(Discard::Close);
                }
                if self.conflict && ui.button(t(lang, Key::ReloadDocument)).clicked() {
                    return self.request_discard(Discard::Reload);
                }
                if ui
                    .add_enabled(
                        connected && !self.conflict,
                        egui::Button::new(t(lang, Key::Save)),
                    )
                    .clicked()
                {
                    return self.save();
                }
                None
            })
            .inner
        });
        let dismiss = !self.pending && response.should_close();
        response.inner.or_else(|| {
            if dismiss {
                if self.discard.take().is_some() {
                    return None;
                }
                self.request_discard(Discard::Close)
            } else {
                None
            }
        })
    }

    fn write_form(&mut self, ui: &mut Ui, lang: Lang) {
        let fields = &mut self.fields;
        field(
            ui,
            t(lang, Key::DocumentTitle),
            &mut fields.title,
            MAX_DOCUMENT_TITLE,
        );
        field(
            ui,
            t(lang, Key::Department),
            &mut fields.department,
            MAX_DEPARTMENT_NAME,
        );
        let label = ui.label(t(lang, Key::ReviewDate));
        ui.add(
            TextEdit::singleline(&mut fields.review_due)
                .hint_text("YYYY-MM-DD")
                .desired_width(130.0),
        )
        .labelled_by(label.id);
        let tags = ui.label(t(lang, Key::Tags));
        ui.add(
            TextEdit::multiline(&mut fields.tags)
                .desired_width(f32::INFINITY)
                .desired_rows(2)
                .char_limit(MAX_TAGS * (MAX_TAG_LEN + 1)),
        )
        .labelled_by(tags.id);
        ui.horizontal(|ui| {
            ui.label(t(lang, Key::Access));
            ui.radio_value(
                &mut fields.access,
                AccessLevel::Internal,
                t(lang, Key::Internal),
            );
            ui.radio_value(
                &mut fields.access,
                AccessLevel::Public,
                t(lang, Key::Public),
            );
        });
        if fields.access == AccessLevel::Public {
            ui.label(t(lang, Key::PublicDocument));
        }
        let label = ui.label(t(lang, Key::Markdown));
        ui.add(
            TextEdit::multiline(&mut fields.body)
                .desired_width(f32::INFINITY)
                .desired_rows(9)
                .char_limit(MAX_DOCUMENT_REQUEST_BYTES),
        )
        .labelled_by(label.id);
    }

    fn save(&mut self) -> Option<Action> {
        let fields = &self.fields;
        let tags: Vec<_> = fields
            .tags
            .lines()
            .map(str::trim)
            .filter(|tag| !tag.is_empty())
            .map(str::to_owned)
            .collect();
        if fields.title.trim().is_empty()
            || fields.department.trim().is_empty()
            || tags.len() > MAX_TAGS
            || tags.iter().any(|tag| tag.chars().count() > MAX_TAG_LEN)
        {
            self.error = Some(Key::DocumentFields);
            return None;
        }
        let entered = fields.review_due.trim();
        let review_due = parse_iso_date(entered);
        if !entered.is_empty() && review_due.is_none() {
            self.error = Some(Key::DocumentFields);
            return None;
        }
        let draft = DocumentDraft {
            review_due: Some(review_due),
            title: fields.title.clone(),
            department: fields.department.clone(),
            tags,
            access: fields.access,
            body: fields.body.clone(),
        };
        let save = match &self.target {
            Some((id, revision)) => DocumentSave::Update(
                id.clone(),
                DocumentUpdate {
                    draft,
                    revision: revision.clone(),
                },
            ),
            None => DocumentSave::Create(draft),
        };
        self.error = None;
        self.pending = true;
        Some(Action::Save(save))
    }

    fn request_discard(&mut self, action: Discard) -> Option<Action> {
        if self.dirty() {
            self.discard = Some(action);
            None
        } else {
            self.discard_action(action)
        }
    }

    fn discard_action(&mut self, action: Discard) -> Option<Action> {
        match action {
            Discard::Close => Some(Action::Close),
            Discard::Exit => Some(Action::Exit),
            Discard::Reload => {
                let (id, _) = self.target.as_ref()?;
                self.pending = true;
                self.reloading = true;
                Some(Action::Reload(id.clone()))
            }
        }
    }
}

fn field(ui: &mut Ui, label: &str, value: &mut String, limit: usize) {
    let label = ui.label(label);
    ui.add(
        TextEdit::singleline(value)
            .desired_width(f32::INFINITY)
            .char_limit(limit),
    )
    .labelled_by(label.id);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dirty_editor_asks_before_leaving_and_recovers_from_conflict() {
        let mut editor = Dialog::new(None);
        assert!(!editor.intercept_exit());
        editor.fields.title = "Draft".into();
        assert!(editor.intercept_exit());
        assert!(matches!(editor.discard, Some(Discard::Exit)));
        editor.target = Some(("draft".into(), "old-revision".into()));
        editor.save_failed(NetError::Api(ErrorCode::Conflict));
        assert!(editor.conflict);
        assert!(editor.dirty());
        assert_eq!(editor.fields.title, "Draft");
    }

    #[test]
    fn connection_loss_unlocks_and_keeps_an_unsaved_draft() {
        let mut editor = Dialog::new(None);
        editor.fields.title = "Draft".into();
        editor.fields.department = "Operations".into();
        editor.fields.body = "Unsaved steps".into();
        assert!(matches!(editor.save(), Some(Action::Save(_))));
        assert!(editor.pending);

        editor.connection_lost();

        assert!(!editor.pending);
        assert_eq!(editor.error, Some(Key::DraftOffline));
        assert_eq!(editor.fields.body, "Unsaved steps");
        assert!(editor.intercept_exit());
    }
}
