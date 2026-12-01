use chrono::NaiveDate;
use eframe::egui::{
    self, Align, Context, Frame, Id, Layout, Modifiers, Response, RichText, ScrollArea, Sense,
    Stroke, TextEdit, TextStyle, Ui, vec2,
};
use egui_commonmark::CommonMarkCache;
use shared::api::{
    MAX_DEPARTMENT_NAME, MAX_DOCUMENT_REQUEST_BYTES, MAX_DOCUMENT_TITLE, MAX_TAG_LEN, MAX_TAGS,
};
use shared::{
    AccessLevel, Document, DocumentDraft, DocumentMeta, DocumentUpdate, ErrorCode, parse_iso_date,
};

use crate::i18n::{Key, Lang, date, t};
use crate::net::{DocumentSave, NetError};
use crate::theme::{name, plain_button};
use crate::views::viewer;
use crate::{icons, theme};

/// Window width from which Write and Preview sit side by side.
const SIDE_BY_SIDE_MIN: f32 = 1000.0;
const MODAL_MIN_WIDTH: f32 = 560.0;
const MODAL_MAX_WIDTH: f32 = 1100.0;
const MODAL_FRACTION: f32 = 0.9;
const BODY_MIN_ROWS: f32 = 6.0;
/// Keeps float rounding from making the column scroll by a pixel.
const BODY_SLACK: f32 = 1.0;
const TAG_ROWS: usize = 2;

fn body_id() -> Id {
    Id::unique("editor-body-text")
}
/// Access and Tags share a row when the write column is at least this wide.
const ACCESS_MIN_WIDTH: f32 = 176.0;
const TAGS_MIN_WIDTH: f32 = 200.0;
const ACCESS_SHARE: f32 = 0.4;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Title,
    Department,
    ReviewDue,
    Tags,
}

impl Field {
    fn id(self) -> Id {
        Id::unique(("document-editor-field", self as u8))
    }
}

/// One message per field. Shown under the field until it is edited.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct FieldErrors {
    title: Option<Key>,
    department: Option<Key>,
    review_due: Option<Key>,
    tags: Option<Key>,
}

impl FieldErrors {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// First invalid field in the order the form shows them.
    fn first(&self) -> Option<Field> {
        [
            (Field::Title, self.title),
            (Field::Department, self.department),
            (Field::ReviewDue, self.review_due),
            (Field::Tags, self.tags),
        ]
        .into_iter()
        .find_map(|(field, error)| error.map(|_| field))
    }

    /// Drops the message of every field that differs from what was checked.
    fn clear_edited(&mut self, checked: &Fields, now: &Fields) {
        if checked.title != now.title {
            self.title = None;
        }
        if checked.department != now.department {
            self.department = None;
        }
        if checked.review_due != now.review_due {
            self.review_due = None;
        }
        if checked.tags != now.tags {
            self.tags = None;
        }
    }
}

struct Checked {
    tags: Vec<String>,
    review_due: Option<NaiveDate>,
}

fn split_tags(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .map(str::to_owned)
        .collect()
}

/// YYYY-MM-DD or DD/MM/YYYY.
fn parse_review_date(value: &str) -> Option<NaiveDate> {
    let value = value.trim();
    if let Some(date) = parse_iso_date(value) {
        return Some(date);
    }
    let mut parts = value.split('/');
    let (day, month, year) = (parts.next()?, parts.next()?, parts.next()?);
    let digits = |part: &str, len: std::ops::RangeInclusive<usize>| {
        len.contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit())
    };
    if parts.next().is_some()
        || !digits(day, 1..=2)
        || !digits(month, 1..=2)
        || !digits(year, 4..=4)
    {
        return None;
    }
    NaiveDate::from_ymd_opt(year.parse().ok()?, month.parse().ok()?, day.parse().ok()?)
}

fn validate(fields: &Fields) -> Result<Checked, FieldErrors> {
    let mut errors = FieldErrors::default();
    if fields.title.trim().is_empty() {
        errors.title = Some(Key::TitleRequired);
    }
    if fields.department.trim().is_empty() {
        errors.department = Some(Key::DepartmentRequired);
    }
    let entered = fields.review_due.trim();
    let review_due = parse_review_date(entered);
    if !entered.is_empty() && review_due.is_none() {
        errors.review_due = Some(Key::DateInvalid);
    }
    let tags = split_tags(&fields.tags);
    if tags.len() > MAX_TAGS {
        errors.tags = Some(Key::TooManyTags);
    } else if tags.iter().any(|tag| tag.chars().count() > MAX_TAG_LEN) {
        errors.tags = Some(Key::TagTooLong);
    }
    if errors.is_empty() {
        Ok(Checked { tags, review_due })
    } else {
        Err(errors)
    }
}

/// Known departments, plus the document's own when the list does not have it.
fn department_options(known: &[String], current: &str) -> Vec<String> {
    let mut options = known.to_vec();
    let current = current.trim();
    if !current.is_empty() && !options.iter().any(|name| name == current) {
        options.push(current.to_owned());
    }
    options
}

fn side_by_side(window_width: f32) -> bool {
    window_width >= SIDE_BY_SIDE_MIN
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
    /// Message from the server or the connection, shown by the buttons.
    error: Option<Key>,
    errors: FieldErrors,
    /// Fields as they were when `errors` was set.
    checked: Fields,
    focus: Option<Field>,
    discard: Option<Discard>,
    keep_focus: bool,
    department_new: bool,
    mono: bool,
    opener: Option<Id>,
    opener_seen: bool,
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
            checked: fields.clone(),
            fields,
            preview: false,
            cache: CommonMarkCache::default(),
            pending: false,
            reloading: false,
            conflict: false,
            error: None,
            errors: FieldErrors::default(),
            focus: Some(Field::Title),
            discard: None,
            keep_focus: false,
            department_new: false,
            mono: false,
            opener: None,
            opener_seen: false,
        }
    }

    pub fn dirty(&self) -> bool {
        self.fields != self.initial
    }

    /// Widget that had focus when the editor opened.
    pub fn opener(&self) -> Option<Id> {
        self.opener
    }

    pub fn intercept_exit(&mut self) -> bool {
        if self.pending {
            return true;
        }
        if !self.dirty() {
            return false;
        }
        self.begin_discard(Discard::Exit);
        true
    }

    pub fn reloading(&self) -> bool {
        self.reloading
    }

    pub fn reload_result(&mut self, result: &Result<Document, NetError>) {
        match result {
            Ok(document) => {
                let (opener, seen) = (self.opener, self.opener_seen);
                *self = Self::new(Some(document));
                self.opener = opener;
                self.opener_seen = seen;
            }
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

    pub fn show(
        &mut self,
        ctx: &Context,
        lang: Lang,
        connected: bool,
        departments: &[String],
    ) -> Option<Action> {
        if !self.opener_seen {
            self.opener = ctx.memory(|memory| memory.focused());
            self.opener_seen = true;
        }
        // Consumed whether or not a save can start, so it never reaches the page below.
        let shortcut = ctx.input_mut(|input| input.consume_key(Modifiers::CTRL, egui::Key::S));
        self.errors.clear_edited(&self.checked, &self.fields);
        let window = ctx.content_rect().size();
        let side = side_by_side(window.x);
        let width = (window.x * MODAL_FRACTION)
            .clamp(MODAL_MIN_WIDTH, MODAL_MAX_WIDTH)
            .min(window.x);
        let height = (window.y * MODAL_FRACTION).min(window.y);
        let margin = theme::space::XL * 2.0;

        let response = theme::modal(Id::unique("document-editor")).show(ctx, |ui| {
            ui.set_width(width - margin);
            ui.set_height(height - margin);
            ui.spacing_mut().item_spacing.y = theme::space::SM;
            ui.horizontal(|ui| {
                ui.heading(t(
                    lang,
                    if self.target.is_some() {
                        Key::EditDocument
                    } else {
                        Key::NewDocument
                    },
                ));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(t(lang, Key::RequiredHint))
                            .size(theme::text::META)
                            .color(theme::MUTED),
                    );
                });
            });
            ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                let mut action = self.footer(ui, lang, connected);
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    self.body(ui, lang, side, departments);
                });
                if shortcut && action.is_none() && self.can_save(connected) {
                    action = self.save();
                }
                action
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

    fn can_save(&self, connected: bool) -> bool {
        connected && !self.conflict && !self.pending && self.discard.is_none()
    }

    fn footer(&mut self, ui: &mut Ui, lang: Lang, connected: bool) -> Option<Action> {
        let action = if let Some(discard) = self.discard {
            self.discard_bar(ui, lang, discard)
        } else {
            self.buttons(ui, lang, connected)
        };
        if let Some(error) = self.error {
            ui.label(icons::label(
                icons::WARNING,
                t(lang, error),
                theme::text::UI,
                theme::ERROR,
            ));
        }
        viewer::hairline(ui);
        action
    }

    fn buttons(&mut self, ui: &mut Ui, lang: Lang, connected: bool) -> Option<Action> {
        let mut action = None;
        let row = vec2(ui.available_width(), theme::CONTROL);
        ui.allocate_ui_with_layout(row, Layout::left_to_right(Align::Center), |ui| {
            if plain_button(ui, t(lang, Key::Close), !self.pending).clicked() {
                action = self.request_discard(Discard::Close);
            }
            if self.conflict
                && plain_button(ui, t(lang, Key::ReloadDocument), !self.pending).clicked()
            {
                action = self.request_discard(Discard::Reload);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = if self.pending {
                    Key::SavingFile
                } else {
                    Key::Save
                };
                let tip = format!("{} ({})", t(lang, Key::Save), t(lang, Key::SaveShortcut));
                let save = theme::primary_button(ui, t(lang, label), self.can_save(connected))
                    .on_hover_text(tip);
                if save.clicked() {
                    action = self.save();
                }
                if self.pending {
                    theme::spinner(ui, theme::ICON_MD);
                }
            });
        });
        action
    }

    /// Replaces the buttons while the form stays visible but disabled.
    fn discard_bar(&mut self, ui: &mut Ui, lang: Lang, discard: Discard) -> Option<Action> {
        match theme::discard_bar(ui, lang, &mut self.keep_focus) {
            Some(true) => {
                self.discard = None;
                self.discard_action(discard)
            }
            Some(false) => {
                self.discard = None;
                None
            }
            None => None,
        }
    }

    fn body(&mut self, ui: &mut Ui, lang: Lang, side: bool, departments: &[String]) {
        let enabled = !self.pending && self.discard.is_none();
        ui.add_enabled_ui(enabled, |ui| {
            if side {
                let size = vec2(ui.available_width(), ui.available_height());
                let gap = theme::space::XL;
                let column = vec2((size.x - gap) / 2.0, size.y);
                ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.allocate_ui_with_layout(column, Layout::top_down(Align::Min), |ui| {
                        pane_label(ui, t(lang, Key::Write));
                        self.write_form(ui, lang, departments);
                    });
                    let (rect, _) = ui.allocate_exact_size(vec2(gap, size.y), Sense::hover());
                    ui.painter().vline(
                        rect.center().x,
                        rect.y_range(),
                        Stroke::new(1.0, theme::BORDER),
                    );
                    ui.allocate_ui_with_layout(column, Layout::top_down(Align::Min), |ui| {
                        pane_label(ui, t(lang, Key::Preview));
                        self.preview_pane(ui, lang);
                    });
                });
            } else {
                ui.horizontal(|ui| {
                    if theme::selectable_chip(ui, t(lang, Key::Write), !self.preview).clicked() {
                        self.preview = false;
                    }
                    if theme::selectable_chip(ui, t(lang, Key::Preview), self.preview).clicked() {
                        self.preview = true;
                    }
                });
                if self.preview {
                    self.preview_pane(ui, lang);
                } else {
                    self.write_form(ui, lang, departments);
                }
            }
        });
    }

    fn preview_pane(&mut self, ui: &mut Ui, lang: Lang) {
        let fields = &self.fields;
        let meta = DocumentMeta {
            id: String::new(),
            title: if fields.title.trim().is_empty() {
                t(lang, Key::Untitled).to_owned()
            } else {
                fields.title.trim().to_owned()
            },
            department: fields.department.trim().to_owned(),
            tags: split_tags(&fields.tags),
            access: fields.access,
            updated: chrono::Local::now().date_naive(),
            review_due: parse_review_date(&fields.review_due),
        };
        viewer::preview_header(ui, lang, &meta);
        ui.add_space(theme::space::SM);
        viewer::hairline(ui);
        ScrollArea::vertical()
            .id_salt("editor-preview")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(theme::space::SM);
                viewer::render_markdown(ui, &mut self.cache, &fields.body);
            });
    }

    fn write_form(&mut self, ui: &mut Ui, lang: Lang, departments: &[String]) {
        let viewport = ui.available_height();
        let Self {
            fields,
            errors,
            focus,
            department_new,
            mono,
            ..
        } = self;
        let errors = *errors;
        let message = |error: Option<Key>| error.map(|key| t(lang, key));
        ScrollArea::vertical()
            .id_salt("editor-write")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(theme::space::MD, theme::space::SM);
                let label = t(lang, Key::DocumentTitle);
                theme::form_field(ui, &required(label), None, message(errors.title), |ui| {
                    let edit = TextEdit::singleline(&mut fields.title)
                        .id(Field::Title.id())
                        .desired_width(f32::INFINITY)
                        .char_limit(MAX_DOCUMENT_TITLE);
                    let response = ui.add(edit);
                    name(ui, &response, label);
                    take_focus(focus, Field::Title, &response);
                });

                ui.columns(2, |columns| {
                    let label = t(lang, Key::Department);
                    theme::form_field(
                        &mut columns[0],
                        &required(label),
                        None,
                        message(errors.department),
                        |ui| {
                            department_field(ui, lang, fields, department_new, focus, departments);
                        },
                    );
                    let parsed = parse_review_date(&fields.review_due);
                    let helper = parsed.map_or_else(
                        || t(lang, Key::DateHelp).to_owned(),
                        |parsed| date(lang, parsed),
                    );
                    let label = t(lang, Key::ReviewDate);
                    theme::form_field(
                        &mut columns[1],
                        label,
                        Some(&helper),
                        message(errors.review_due),
                        |ui| {
                            let edit = TextEdit::singleline(&mut fields.review_due)
                                .id(Field::ReviewDue.id())
                                .hint_text(match lang {
                                    Lang::En => "YYYY-MM-DD",
                                    Lang::Pt => "DD/MM/AAAA",
                                })
                                .desired_width(f32::INFINITY);
                            let response = ui.add(edit);
                            name(ui, &response, label);
                            take_focus(focus, Field::ReviewDue, &response);
                        },
                    );
                });

                let width = ui.available_width();
                if access_beside_tags(width) {
                    let gap = ui.spacing().item_spacing.x;
                    let access = ((width - gap) * ACCESS_SHARE).max(ACCESS_MIN_WIDTH);
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui_with_layout(
                            vec2(access, 0.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_min_width(access);
                                access_field(ui, lang, fields);
                            },
                        );
                        let rest = width - gap - access;
                        ui.allocate_ui_with_layout(
                            vec2(rest, 0.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_min_width(rest);
                                tags_field(ui, lang, fields, message(errors.tags), focus);
                            },
                        );
                    });
                } else {
                    access_field(ui, lang, fields);
                    tags_field(ui, lang, fields, message(errors.tags), focus);
                }

                let label = t(lang, Key::Markdown);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(label)
                            .font(theme::medium(theme::text::META))
                            .color(theme::MUTED),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.checkbox(mono, t(lang, Key::Monospace));
                    });
                });
                let font = if *mono {
                    egui::FontId::monospace(theme::text::BODY)
                } else {
                    TextStyle::Body.resolve(ui.style())
                };
                // Fill what is left of the column with a fixed frame. Long text scrolls
                // inside it, so the frame never runs under the footer.
                let row = ui.fonts_mut(|fonts| fonts.row_height(&font));
                let margin = ui.spacing().button_padding.y;
                let shortest = BODY_MIN_ROWS * row + 2.0 * margin;
                let stroke_width = ui.visuals().widgets.inactive.bg_stroke.width;
                let left = viewport - ui.min_rect().height() - theme::space::SM - BODY_SLACK;
                let height = (left - 2.0 * stroke_width - theme::space::XS).max(shortest);
                let id = body_id();
                let focused = ui.memory(|memory| memory.has_focus(id));
                let stroke = if focused {
                    ui.visuals().selection.stroke
                } else {
                    ui.visuals().widgets.inactive.bg_stroke
                };
                Frame::new()
                    .fill(ui.visuals().extreme_bg_color)
                    .stroke(stroke)
                    .corner_radius(theme::radius::CONTROL)
                    .show(ui, |ui| {
                        ui.set_height(height);
                        ScrollArea::vertical()
                            .id_salt("editor-body")
                            .max_height(height)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let edit = TextEdit::multiline(&mut fields.body)
                                    .id(id)
                                    .font(font)
                                    .frame(Frame::new().inner_margin(theme::pad(
                                        theme::space::SM,
                                        theme::space::XS,
                                    )))
                                    .desired_width(f32::INFINITY)
                                    .min_size(ui.available_size())
                                    .char_limit(MAX_DOCUMENT_REQUEST_BYTES);
                                let response = ui.add(edit);
                                name(ui, &response, label);
                            });
                    });
            });
    }

    fn save(&mut self) -> Option<Action> {
        let Checked { tags, review_due } = match validate(&self.fields) {
            Ok(checked) => checked,
            Err(errors) => {
                self.focus = errors.first();
                self.errors = errors;
                self.checked = self.fields.clone();
                self.preview = false;
                return None;
            }
        };
        let fields = &self.fields;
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
        self.errors = FieldErrors::default();
        self.pending = true;
        Some(Action::Save(save))
    }

    fn begin_discard(&mut self, action: Discard) {
        self.discard = Some(action);
        self.keep_focus = true;
    }

    fn request_discard(&mut self, action: Discard) -> Option<Action> {
        if self.dirty() {
            self.begin_discard(action);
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

fn access_beside_tags(width: f32) -> bool {
    width >= ACCESS_MIN_WIDTH + TAGS_MIN_WIDTH + theme::space::MD
}

fn access_field(ui: &mut Ui, lang: Lang, fields: &mut Fields) {
    let caption = match fields.access {
        AccessLevel::Internal => Key::InternalDocument,
        AccessLevel::Public => Key::PublicDocument,
    };
    theme::form_field(
        ui,
        t(lang, Key::Access),
        Some(t(lang, caption)),
        None,
        |ui| {
            ui.horizontal(|ui| {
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
        },
    );
}

fn tags_field(
    ui: &mut Ui,
    lang: Lang,
    fields: &mut Fields,
    error: Option<&str>,
    focus: &mut Option<Field>,
) {
    let label = t(lang, Key::Tags);
    theme::form_field(ui, label, None, error, |ui| {
        let edit = TextEdit::multiline(&mut fields.tags)
            .id(Field::Tags.id())
            .desired_width(f32::INFINITY)
            .desired_rows(TAG_ROWS)
            .char_limit(MAX_TAGS * (MAX_TAG_LEN + 1));
        let response = ui.add(edit);
        name(ui, &response, label);
        take_focus(focus, Field::Tags, &response);
        let count = split_tags(&fields.tags).len();
        let color = if count > MAX_TAGS {
            theme::ERROR
        } else {
            theme::MUTED
        };
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            ui.label(
                RichText::new(format!("{count} / {MAX_TAGS}"))
                    .size(theme::text::META)
                    .color(color),
            );
        });
    });
}

fn required(label: &str) -> String {
    format!("{label} *")
}

fn pane_label(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .font(theme::medium(theme::text::META))
            .color(theme::MUTED),
    );
}

fn take_focus(focus: &mut Option<Field>, field: Field, response: &Response) {
    if *focus == Some(field) {
        response.request_focus();
        *focus = None;
    }
}

fn department_field(
    ui: &mut Ui,
    lang: Lang,
    fields: &mut Fields,
    new: &mut bool,
    focus: &mut Option<Field>,
    known: &[String],
) {
    let options = department_options(known, if *new { "" } else { &fields.department });
    if options.is_empty() {
        *new = true;
    }
    let label = t(lang, Key::Department);
    let selected = if *new {
        RichText::new(t(lang, Key::NewDepartment))
    } else if fields.department.is_empty() {
        RichText::new(t(lang, Key::SelectDepartment)).color(theme::MUTED)
    } else {
        RichText::new(fields.department.clone())
    };
    let combo = egui::ComboBox::from_id_salt("document-editor-department")
        .selected_text(selected)
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            for option in &options {
                let current = !*new && fields.department == *option;
                if ui.selectable_label(current, option).clicked() {
                    fields.department.clone_from(option);
                    *new = false;
                }
            }
            if !options.is_empty() {
                ui.separator();
            }
            if ui
                .selectable_label(*new, t(lang, Key::NewDepartment))
                .clicked()
                && !*new
            {
                *new = true;
                fields.department.clear();
                *focus = Some(Field::Department);
            }
        });
    name(ui, &combo.response, label);
    if *new {
        let edit = TextEdit::singleline(&mut fields.department)
            .id(Field::Department.id())
            .hint_text(t(lang, Key::DepartmentName))
            .desired_width(f32::INFINITY)
            .char_limit(MAX_DEPARTMENT_NAME);
        let response = ui.add(edit);
        name(ui, &response, t(lang, Key::DepartmentName));
        take_focus(focus, Field::Department, &response);
    } else {
        take_focus(focus, Field::Department, &combo.response);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::tests::run;
    use eframe::egui::{Event, Key as EguiKey, RawInput, Rect};

    fn ready(fields: &mut Fields) {
        fields.title = "Draft".into();
        fields.department = "Operations".into();
    }

    fn ctrl_s() -> Event {
        Event::Key {
            key: EguiKey::S,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::CTRL,
        }
    }

    fn sized(width: f32, events: Vec<Event>) -> RawInput {
        RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 700.0))),
            events,
            ..Default::default()
        }
    }

    /// Runs frames until the modal has been measured and drawn.
    fn frames(
        ctx: &Context,
        editor: &mut Dialog,
        width: f32,
        events: Vec<Event>,
    ) -> (Option<Action>, egui::FullOutput) {
        let mut result = None;
        let mut output = egui::FullOutput::default();
        let mut events = Some(events);
        for _ in 0..3 {
            output = ctx.run_ui(sized(width, events.take().unwrap_or_default()), |ui| {
                if let Some(action) = editor.show(ui.ctx(), Lang::En, true, &[]) {
                    result = Some(action);
                }
            });
            output.textures_delta.clear();
        }
        (result, output)
    }

    fn node_labels(output: &egui::FullOutput, role: egui::accesskit::Role) -> Vec<(String, bool)> {
        output
            .platform_output
            .accesskit_update
            .iter()
            .flat_map(|update| update.nodes.iter())
            .filter(|(_, node)| node.role() == role)
            .filter_map(|(_, node)| Some((node.label()?.to_owned(), node.is_disabled())))
            .collect()
    }

    fn frames_at(ctx: &Context, editor: &mut Dialog, size: egui::Vec2) -> egui::FullOutput {
        let mut output = egui::FullOutput::default();
        for _ in 0..3 {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            output = ctx.run_ui(input, |ui| {
                editor.show(ui.ctx(), Lang::En, true, &[]);
            });
            output.textures_delta.clear();
        }
        output
    }

    fn bounds(output: &egui::FullOutput, label: &str) -> Option<Rect> {
        output
            .platform_output
            .accesskit_update
            .iter()
            .flat_map(|update| update.nodes.iter())
            .find(|(_, node)| node.label() == Some(label))
            .and_then(|(_, node)| node.bounds())
            .map(|b| {
                Rect::from_min_max(
                    egui::pos2(b.x0 as f32, b.y0 as f32),
                    egui::pos2(b.x1 as f32, b.y1 as f32),
                )
            })
    }

    struct Body {
        rows: f32,
        rect: Rect,
        painted: Rect,
        clip: Rect,
        footer: Rect,
    }

    /// The body field as drawn: its response rect, the rect painted for its frame
    /// with the clip it was painted under, and the footer buttons.
    fn measure_body(size: egui::Vec2) -> Body {
        use eframe::egui::epaint::Shape;
        let ctx = Context::default();
        ctx.enable_accesskit();
        theme::apply(&ctx);
        let mut editor = Dialog::new(None);
        let output = frames_at(&ctx, &mut editor, size);
        let rect = bounds(&output, "Markdown body").expect("body field");
        let footer = bounds(&output, "Save").expect("save button");
        let (painted, clip) = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                Shape::Rect(shape)
                    if (shape.rect.min - rect.min).length() < 0.5
                        && (shape.rect.max - rect.max).length() < 0.5 =>
                {
                    Some((shape.rect, clipped.clip_rect))
                }
                _ => None,
            })
            .expect("painted body frame");
        let mut line = 0.0;
        let mut measured = ctx.run_ui(RawInput::default(), |ui| {
            let font = TextStyle::Body.resolve(ui.style());
            line = ui.fonts_mut(|fonts| fonts.row_height(&font))
                + ui.spacing().extra_text_line_spacing;
        });
        measured.textures_delta.clear();
        Body {
            rows: rect.height() / line,
            rect,
            painted,
            clip,
            footer,
        }
    }

    #[test]
    fn the_body_shows_six_rows_at_1100_by_700() {
        let body = measure_body(vec2(1100.0, 700.0));
        assert!(body.rows >= BODY_MIN_ROWS, "{} rows", body.rows);
        assert!(
            body.painted.bottom() <= body.clip.bottom(),
            "body is cut by the column: {:?} under {:?}",
            body.painted,
            body.clip
        );
        assert!(
            body.rect.bottom() < body.footer.top(),
            "body runs under the footer: {:?} {:?}",
            body.rect,
            body.footer
        );
    }

    #[test]
    fn the_body_is_never_cut_while_it_has_room_for_six_rows() {
        for height in (660..=900).step_by(20) {
            let body = measure_body(vec2(1100.0, height as f32));
            assert!(body.rows >= BODY_MIN_ROWS, "{height}: {} rows", body.rows);
            assert!(
                body.painted.bottom() <= body.clip.bottom(),
                "{height}: {:?} under {:?}",
                body.painted,
                body.clip
            );
        }
    }

    #[test]
    fn the_body_keeps_six_rows_at_760_by_480_and_may_scroll() {
        let body = measure_body(vec2(760.0, 480.0));
        assert!(body.rows >= BODY_MIN_ROWS, "{} rows", body.rows);
    }

    #[test]
    fn access_and_tags_share_a_row_only_when_the_column_is_wide_enough() {
        assert!(access_beside_tags(414.0));
        assert!(access_beside_tags(459.0));
        assert!(!access_beside_tags(380.0));
    }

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

    #[test]
    fn each_field_gets_its_own_error() {
        let mut editor = Dialog::new(None);
        let errors = validate(&editor.fields).err().unwrap();
        assert_eq!(errors.title, Some(Key::TitleRequired));
        assert_eq!(errors.department, Some(Key::DepartmentRequired));
        assert_eq!(errors.review_due, None);
        assert_eq!(errors.tags, None);

        ready(&mut editor.fields);
        editor.fields.review_due = "31/02/2026".into();
        editor.fields.tags = (0..=MAX_TAGS).map(|n| format!("t{n}\n")).collect();
        let errors = validate(&editor.fields).err().unwrap();
        assert_eq!(errors.title, None);
        assert_eq!(errors.review_due, Some(Key::DateInvalid));
        assert_eq!(errors.tags, Some(Key::TooManyTags));

        editor.fields.tags = "x".repeat(MAX_TAG_LEN + 1);
        let errors = validate(&editor.fields).err().unwrap();
        assert_eq!(errors.tags, Some(Key::TagTooLong));
    }

    #[test]
    fn a_field_error_clears_when_that_field_is_edited() {
        let mut editor = Dialog::new(None);
        assert!(editor.save().is_none());
        assert_eq!(editor.errors.title, Some(Key::TitleRequired));
        assert_eq!(editor.errors.department, Some(Key::DepartmentRequired));

        editor.fields.title = "Draft".into();
        editor.errors.clear_edited(&editor.checked, &editor.fields);
        assert_eq!(editor.errors.title, None);
        assert_eq!(editor.errors.department, Some(Key::DepartmentRequired));
        assert_eq!(editor.errors.first(), Some(Field::Department));
    }

    #[test]
    fn a_failed_save_focuses_the_first_invalid_field() {
        let ctx = Context::default();
        let mut editor = Dialog::new(None);
        frames(&ctx, &mut editor, 1100.0, vec![]);
        assert_eq!(
            ctx.memory(|memory| memory.focused()),
            Some(Field::Title.id())
        );

        ready(&mut editor.fields);
        editor.fields.review_due = "not a date".into();
        editor.fields.tags = "ok".into();
        let (action, _) = frames(&ctx, &mut editor, 1100.0, vec![ctrl_s()]);
        assert!(action.is_none());
        assert_eq!(editor.errors.first(), Some(Field::ReviewDue));
        assert_eq!(
            ctx.memory(|memory| memory.focused()),
            Some(Field::ReviewDue.id())
        );

        editor.fields.review_due.clear();
        editor.fields.title.clear();
        let (action, _) = frames(&ctx, &mut editor, 1100.0, vec![ctrl_s()]);
        assert!(action.is_none());
        assert_eq!(
            ctx.memory(|memory| memory.focused()),
            Some(Field::Title.id())
        );
    }

    #[test]
    fn both_date_formats_parse_and_a_bad_date_does_not() {
        let expected = NaiveDate::from_ymd_opt(2026, 9, 14);
        assert_eq!(parse_review_date("2026-09-14"), expected);
        assert_eq!(parse_review_date("14/09/2026"), expected);
        assert_eq!(parse_review_date(" 14/9/2026 "), expected);
        assert_eq!(parse_review_date("2026/09/14"), None);
        assert_eq!(parse_review_date("31/02/2026"), None);
        assert_eq!(parse_review_date("14/09/26"), None);
        assert_eq!(parse_review_date("14/09/2026/1"), None);
        assert_eq!(parse_review_date("soon"), None);
        assert_eq!(parse_review_date(""), None);

        let mut fields = Dialog::new(None).fields;
        ready(&mut fields);
        fields.review_due = "14/09/2026".into();
        assert_eq!(validate(&fields).ok().unwrap().review_due, expected);
        fields.review_due = String::new();
        assert_eq!(validate(&fields).ok().unwrap().review_due, None);
        fields.review_due = "14-09-2026".into();
        assert_eq!(
            validate(&fields).err().unwrap().review_due,
            Some(Key::DateInvalid)
        );
    }

    #[test]
    fn departments_list_keeps_the_document_own_value() {
        let known = vec!["Production".to_owned(), "Produção".to_owned()];
        assert_eq!(department_options(&known, "Retail").len(), 3);
        assert_eq!(department_options(&known, "Production"), known);
        assert_eq!(department_options(&known, ""), known);
        assert!(department_options(&[], "").is_empty());
    }

    #[test]
    fn ctrl_s_saves_only_while_the_editor_is_open() {
        let ctx = Context::default();
        let mut editor = Dialog::new(None);
        ready(&mut editor.fields);
        let (action, _) = frames(&ctx, &mut editor, 1100.0, vec![ctrl_s()]);
        assert!(matches!(action, Some(Action::Save(_))));
        assert!(editor.pending);

        // Nothing consumes the key when no editor is shown.
        let mut leaked = false;
        run(&ctx, vec![ctrl_s()], |ui| {
            leaked = ui
                .ctx()
                .input_mut(|input| input.consume_key(Modifiers::CTRL, EguiKey::S));
        });
        assert!(leaked);

        // An open editor swallows it even when it cannot save.
        let mut open = Dialog::new(None);
        let mut left = true;
        let mut output = ctx.run_ui(sized(1100.0, vec![ctrl_s()]), |ui| {
            assert!(open.show(ui.ctx(), Lang::En, true, &[]).is_none());
            left = ui
                .ctx()
                .input_mut(|input| input.consume_key(Modifiers::CTRL, EguiKey::S));
        });
        output.textures_delta.clear();
        assert!(!left);
    }

    #[test]
    fn panes_sit_side_by_side_from_1000_px_and_become_tabs_below() {
        assert!(side_by_side(1000.0));
        assert!(!side_by_side(999.0));

        let tabs = |width: f32| {
            let ctx = Context::default();
            ctx.enable_accesskit();
            let mut editor = Dialog::new(None);
            let (_, output) = frames(&ctx, &mut editor, width, vec![]);
            let buttons = node_labels(&output, egui::accesskit::Role::Button);
            buttons.iter().any(|(label, _)| label == "Write")
                && buttons.iter().any(|(label, _)| label == "Preview")
        };
        assert!(!tabs(1100.0));
        assert!(tabs(800.0));
    }

    #[test]
    fn save_stays_visible_and_disabled_while_saving() {
        let ctx = Context::default();
        ctx.enable_accesskit();
        let mut editor = Dialog::new(None);
        ready(&mut editor.fields);
        let (action, _) = frames(&ctx, &mut editor, 1100.0, vec![ctrl_s()]);
        assert!(matches!(action, Some(Action::Save(_))));
        let (_, output) = frames(&ctx, &mut editor, 1100.0, vec![]);
        let buttons = node_labels(&output, egui::accesskit::Role::Button);
        assert!(
            buttons.contains(&("Saving".to_owned(), true)),
            "{buttons:?}"
        );
        assert!(buttons.iter().all(|(label, _)| label != "Save"));
    }

    #[test]
    fn closing_a_dirty_editor_shows_the_discard_bar() {
        let ctx = Context::default();
        ctx.enable_accesskit();
        let mut editor = Dialog::new(None);
        assert!(matches!(
            editor.request_discard(Discard::Close),
            Some(Action::Close)
        ));

        frames(&ctx, &mut editor, 1100.0, vec![]);
        editor.fields.title = "Draft".into();
        assert!(editor.request_discard(Discard::Close).is_none());
        let (_, output) = frames(&ctx, &mut editor, 1100.0, vec![]);
        let buttons = node_labels(&output, egui::accesskit::Role::Button);
        assert!(buttons.iter().any(|(label, _)| label == "Discard changes"));
        assert!(buttons.iter().any(|(label, _)| label == "Keep editing"));
        assert!(buttons.iter().all(|(label, _)| label != "Save"));
        assert!(
            ctx.memory(|memory| memory.focused()).is_some(),
            "keep editing takes focus"
        );

        editor.discard = None;
        let (_, output) = frames(&ctx, &mut editor, 1100.0, vec![]);
        let buttons = node_labels(&output, egui::accesskit::Role::Button);
        assert!(buttons.iter().any(|(label, _)| label == "Save"));
    }
}
