use eframe::egui::{
    self, Align, Align2, Color32, Context, Frame, Id, Layout, Margin, RichText, ScrollArea, Sense,
    Stroke, TextStyle, Ui, vec2,
};
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use shared::{AccessLevel, AttachmentInfo, Document, DocumentMeta};

use crate::i18n::{Key, Lang, date, t};
use crate::net::NetError;
use crate::views::{Load, search};
use crate::{icons, theme};

const READING_WIDTH: f32 = 680.0;
const MAX_INSET: f32 = 96.0;
const INSET_RATIO: f32 = 0.35;
/// Below this column width the header actions move under the title.
const INLINE_ACTIONS_MIN: f32 = 560.0;
const TITLE_ROW: f32 = theme::space::XXL + theme::space::SM;
const BODY_GAP: f32 = 10.0;
const PAGE_FRACTION: f32 = 0.9;
const MODAL_WIDTH: f32 = 340.0;
const HINTS_WIDTH: f32 = 260.0;
const HINT_KEYS_WIDTH: f32 = 80.0;
const STATE_HEIGHT: f32 = 120.0;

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

/// Keyboard scroll requests forwarded from the search field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scroll {
    PageUp,
    PageDown,
    Top,
    Bottom,
}

pub struct ViewState<'a> {
    pub version: u64,
    pub pinned: bool,
    pub staff: bool,
    pub attachments: &'a Load<Vec<AttachmentInfo>>,
    pub busy: bool,
    pub confirm_delete: &'a mut Option<String>,
    pub scroll: Option<Scroll>,
}

#[derive(Clone, Copy)]
enum Tool {
    Edit,
    Pin,
    Copy,
    Print,
    Attach,
}

/// Markdown body at reading size. The editor preview uses the same call.
pub fn render_markdown(ui: &mut Ui, cache: &mut CommonMarkCache, body: &str) {
    ui.scope(|ui| {
        let style = ui.style_mut();
        style.text_styles.insert(
            TextStyle::Body,
            egui::FontId::proportional(theme::text::READ),
        );
        style.spacing.item_spacing.y = BODY_GAP;
        CommonMarkViewer::new()
            .explicit_image_uri_scheme(true)
            .show(ui, cache, body);
    });
}

pub fn show(
    ui: &mut Ui,
    lang: Lang,
    load: &Load<Document>,
    cache: &mut CommonMarkCache,
    mut state: ViewState<'_>,
) -> Action {
    let mut action = egui::CentralPanel::default()
        .frame(Frame::new().fill(theme::BG))
        .show(ui, |ui| match load {
            Load::Empty => {
                empty(ui, lang);
                Action::None
            }
            Load::Loading => {
                loading(ui, lang);
                Action::None
            }
            Load::Failed(error) => failed(ui, lang, *error),
            Load::Ready(document) => ready(ui, lang, document, cache, &mut state),
        })
        .inner;
    if matches!(load, Load::Ready(_))
        && let Some(name) = state.confirm_delete.clone()
        && let Some(confirmed) = delete_modal(ui.ctx(), lang, &name, &mut state)
    {
        action = confirmed;
    }
    action
}

/// Left inset and width of the reading column for a pane of this width.
fn column(avail: f32) -> (f32, f32) {
    let inset = ((avail - READING_WIDTH) * INSET_RATIO).clamp(theme::space::XL, MAX_INSET);
    let width = READING_WIDTH.min(avail - inset - theme::space::XL).max(0.0);
    (inset, width)
}

fn margin(left: f32, right: f32, top: f32, bottom: f32) -> Margin {
    Margin {
        left: left as i8,
        right: right as i8,
        top: top as i8,
        bottom: bottom as i8,
    }
}

/// Glyph drawn without a widget, so screen readers do not see private-use characters.
fn decor_glyph(ui: &mut Ui, icon: &str, size: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        icons::font(size),
        color,
    );
}

pub fn hairline(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        Stroke::new(1.0, theme::BORDER),
    );
}

/// One-line label that truncates. The tooltip shows the full text when it was cut.
fn truncating_label(ui: &mut Ui, text: &str, font: egui::FontId, color: Color32) {
    let full = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), color)
        .size()
        .x;
    let cut = full > ui.available_width();
    let response = ui.add(egui::Label::new(RichText::new(text).font(font).color(color)).truncate());
    if cut {
        response.on_hover_text(text);
    }
}

fn centered_block<R>(ui: &mut Ui, height: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.add_space(((ui.available_height() - height) / 2.0).max(theme::space::XL));
    ui.vertical_centered(add).inner
}

fn empty(ui: &mut Ui, lang: Lang) {
    let hints: [(&[&str], Key); 3] = [
        (&["Ctrl+K"], Key::Search),
        (&["\u{2191}", "\u{2193}"], Key::HintBrowse),
        (&["Enter"], Key::HintOpen),
    ];
    centered_block(ui, STATE_HEIGHT, |ui| {
        decor_glyph(ui, icons::FILE_TEXT, theme::text::TITLE, theme::MUTED);
        ui.add_space(theme::space::SM);
        ui.label(
            RichText::new(t(lang, Key::SelectDocument))
                .font(theme::medium(theme::text::SUBHEAD))
                .color(theme::MUTED),
        );
        ui.add_space(theme::space::MD);
        ui.allocate_ui_with_layout(
            vec2(HINTS_WIDTH, theme::CONTROL_SM * 3.0),
            Layout::top_down(Align::Min),
            |ui| {
                for (keys, label) in hints {
                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(
                            vec2(HINT_KEYS_WIDTH, theme::CONTROL_SM),
                            Layout::right_to_left(Align::Center),
                            |ui| {
                                for key in keys.iter().rev() {
                                    theme::keycap(ui, key);
                                }
                            },
                        );
                        ui.label(RichText::new(t(lang, label)).color(theme::MUTED));
                    });
                }
            },
        );
    });
}

fn loading(ui: &mut Ui, lang: Lang) {
    centered_block(ui, theme::CONTROL * 2.0, |ui| {
        theme::spinner(ui, theme::ICON_LG);
        ui.add_space(theme::space::SM);
        ui.label(RichText::new(t(lang, Key::Loading)).color(theme::MUTED));
    });
}

fn failed(ui: &mut Ui, lang: Lang, error: NetError) -> Action {
    centered_block(ui, STATE_HEIGHT, |ui| {
        decor_glyph(ui, icons::WARNING, theme::text::TITLE, theme::WARNING);
        ui.add_space(theme::space::SM);
        ui.label(RichText::new(t(lang, error.key())).color(theme::ERROR));
        ui.add_space(theme::space::MD);
        if icons::action_button(ui, icons::RELOAD, t(lang, Key::Retry), true).clicked() {
            Action::Retry
        } else {
            Action::None
        }
    })
}

fn ready(
    ui: &mut Ui,
    lang: Lang,
    document: &Document,
    cache: &mut CommonMarkCache,
    state: &mut ViewState<'_>,
) -> Action {
    ui.spacing_mut().item_spacing.y = 0.0;
    let (inset, width) = column(ui.available_width());
    let mut action = header(ui, lang, document, state, inset, width);
    hairline(ui);

    let viewport = ui.available_height();
    let salt = ("document-body", state.version);
    let id = ui.make_persistent_id(egui::IdSalt::new(salt));
    let max_id = id.with("max-offset");
    let mut area = ScrollArea::vertical()
        .id_salt(salt)
        .auto_shrink([false, false]);
    if let Some(scroll) = state.scroll {
        area = area.vertical_scroll_offset(scroll_target(ui.ctx(), id, max_id, scroll, viewport));
    }
    let output = area.show(ui, |ui| {
        Frame::new()
            .inner_margin(margin(
                inset,
                theme::space::XL,
                theme::space::LG,
                theme::space::XL,
            ))
            .show(ui, |ui| {
                ui.set_max_width(width.min(ui.available_width()));
                ui.spacing_mut().item_spacing = vec2(theme::space::SM, theme::space::SM);
                render_markdown(ui, cache, &document.body);
                ui.add_space(theme::space::XL);
                attachments(ui, lang, document.meta.access, state)
            })
            .inner
    });
    let max = (output.content_size.y - output.inner_rect.height()).max(0.0);
    ui.data_mut(|data| data.insert_temp(max_id, max));
    if let Some(selected) = output.inner {
        action = selected;
    }
    action
}

fn scroll_target(ctx: &Context, id: Id, max_id: Id, scroll: Scroll, viewport: f32) -> f32 {
    let offset =
        egui::scroll_area::State::load(ctx, id).map_or(0.0, |state| state.clamped_offset().y);
    let max = ctx.data(|data| data.get_temp::<f32>(max_id)).unwrap_or(0.0);
    let page = viewport * PAGE_FRACTION;
    match scroll {
        Scroll::PageUp => (offset - page).max(0.0),
        Scroll::PageDown => (offset + page).min(max),
        Scroll::Top => 0.0,
        Scroll::Bottom => max,
    }
}

fn header(
    ui: &mut Ui,
    lang: Lang,
    document: &Document,
    state: &mut ViewState<'_>,
    inset: f32,
    width: f32,
) -> Action {
    let meta = &document.meta;
    let mut action = Action::None;
    let tools: Vec<Tool> = [Tool::Edit, Tool::Pin, Tool::Copy, Tool::Print, Tool::Attach]
        .into_iter()
        .filter(|tool| state.staff || !matches!(tool, Tool::Edit | Tool::Attach))
        .collect();
    Frame::new()
        .inner_margin(margin(
            inset,
            theme::space::XL,
            theme::space::LG,
            theme::space::MD,
        ))
        .show(ui, |ui| {
            ui.set_max_width(width.min(ui.available_width()));
            ui.spacing_mut().item_spacing = vec2(theme::space::SM, theme::space::XS);
            let row = vec2(ui.available_width(), TITLE_ROW);
            if width >= INLINE_ACTIONS_MIN {
                ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
                    for tool in tools.iter().rev() {
                        if let Some(chosen) = run_tool(ui, lang, *tool, state) {
                            action = chosen;
                        }
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        title(ui, &meta.title);
                    });
                });
            } else {
                ui.allocate_ui_with_layout(row, Layout::left_to_right(Align::Center), |ui| {
                    title(ui, &meta.title);
                });
                ui.horizontal(|ui| {
                    for tool in &tools {
                        if let Some(chosen) = run_tool(ui, lang, *tool, state) {
                            action = chosen;
                        }
                    }
                });
            }
            meta_block(ui, lang, meta);
        });
    action
}

fn title(ui: &mut Ui, text: &str) {
    truncating_label(ui, text, theme::medium(theme::text::TITLE), theme::TEXT);
}

fn run_tool(ui: &mut Ui, lang: Lang, tool: Tool, state: &ViewState<'_>) -> Option<Action> {
    match tool {
        Tool::Edit => {
            let tip = format!(
                "{} ({})",
                t(lang, Key::EditDocument),
                t(lang, Key::EditShortcut)
            );
            theme::primary_button(ui, t(lang, Key::Edit), true)
                .on_hover_text(tip)
                .clicked()
                .then_some(Action::Edit)
        }
        Tool::Pin => search::pin_button(ui, lang, state.pinned)
            .clicked()
            .then_some(Action::Pin),
        Tool::Copy => icons::icon_button(ui, icons::COPY, t(lang, Key::CopyReference), true)
            .clicked()
            .then_some(Action::CopyReference),
        Tool::Print => icons::icon_button(ui, icons::PRINT, t(lang, Key::Print), true)
            .clicked()
            .then_some(Action::Print),
        Tool::Attach => icons::icon_button(ui, icons::PAPERCLIP, t(lang, Key::Attach), !state.busy)
            .clicked()
            .then_some(Action::Attach),
    }
}

/// Title and meta lines for a document that is not saved yet, as the editor preview shows it.
pub fn preview_header(ui: &mut Ui, lang: Lang, meta: &DocumentMeta) {
    ui.spacing_mut().item_spacing = vec2(theme::space::SM, theme::space::XS);
    title(ui, &meta.title);
    meta_block(ui, lang, meta);
}

fn meta_block(ui: &mut Ui, lang: Lang, meta: &DocumentMeta) {
    let updated = format!("{} {}", t(lang, Key::Updated), date(lang, meta.updated));
    let line = if meta.department.is_empty() {
        updated
    } else {
        format!("{} \u{b7} {updated}", meta.department)
    };
    ui.label(
        RichText::new(line)
            .size(theme::text::UI)
            .color(theme::MUTED),
    );
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(theme::space::MD, theme::space::XS);
        ui.spacing_mut().interact_size.y = theme::text::BODY_LINE;
        if let Some(due) = meta.review_due {
            let overdue = meta.is_overdue(chrono::Local::now().date_naive());
            theme::review_stamp(ui, lang, due, overdue);
        }
        let (glyph, key) = match meta.access {
            AccessLevel::Public => (icons::GLOBE, Key::Public),
            AccessLevel::Internal => (icons::LOCK, Key::Internal),
        };
        let text = t(lang, key);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = theme::space::XS;
            decor_glyph(ui, glyph, theme::ICON_SM, theme::MUTED);
            theme::meta_tag(ui, text, theme::MUTED);
        });
        for tag in &meta.tags {
            theme::meta_tag(ui, format!("#{tag}"), theme::MUTED);
        }
    });
}

fn attachments(
    ui: &mut Ui,
    lang: Lang,
    access: AccessLevel,
    state: &mut ViewState<'_>,
) -> Option<Action> {
    let list = state.attachments;
    let mut action = None;
    Frame::new()
        .fill(theme::ELEVATED)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .corner_radius(theme::radius::CARD)
        .inner_margin(theme::pad_all(theme::space::LG))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let title = match list {
                Load::Ready(files) => format!("{} \u{b7} {}", t(lang, Key::Files), files.len()),
                _ => t(lang, Key::Files).to_owned(),
            };
            ui.label(
                RichText::new(title)
                    .font(theme::medium(theme::text::SUBHEAD))
                    .color(theme::MUTED),
            );
            if state.staff && access == AccessLevel::Public {
                ui.label(
                    RichText::new(t(lang, Key::PublicAttachments))
                        .size(theme::text::META)
                        .color(theme::MUTED),
                );
            }
            match list {
                Load::Empty | Load::Loading => {
                    ui.horizontal(|ui| {
                        theme::spinner(ui, theme::ICON_SM);
                        ui.label(RichText::new(t(lang, Key::Loading)).color(theme::MUTED));
                    });
                }
                Load::Failed(error) => {
                    ui.label(RichText::new(t(lang, error.key())).color(theme::ERROR));
                    if icons::action_button(ui, icons::RELOAD, t(lang, Key::Retry), true).clicked()
                    {
                        action = Some(Action::RetryAttachments);
                    }
                }
                Load::Ready(files) if files.is_empty() => {
                    ui.label(RichText::new(t(lang, Key::EmptyFiles)).color(theme::MUTED));
                    if state.staff
                        && icons::action_button(
                            ui,
                            icons::PAPERCLIP,
                            t(lang, Key::Attach),
                            !state.busy,
                        )
                        .clicked()
                    {
                        action = Some(Action::Attach);
                    }
                }
                Load::Ready(files) => {
                    for file in files {
                        if let Some(chosen) = file_row(ui, lang, file, state) {
                            action = Some(chosen);
                        }
                    }
                }
            }
        });
    action
}

fn file_icon(name: &str) -> &'static str {
    let extension = name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase());
    match extension.as_deref() {
        Some("pdf") => icons::FILE_PDF,
        Some("png" | "jpg" | "jpeg") => icons::FILE_IMAGE,
        Some("txt" | "csv") => icons::FILE_TEXT,
        _ => icons::FILE,
    }
}

fn file_row(
    ui: &mut Ui,
    lang: Lang,
    file: &AttachmentInfo,
    state: &mut ViewState<'_>,
) -> Option<Action> {
    let mut action = None;
    let busy = state.busy;
    ui.push_id(&file.name, |ui| {
        let row = vec2(ui.available_width(), theme::CONTROL);
        ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
            if state.staff
                && icons::icon_button(ui, icons::TRASH, t(lang, Key::DeleteAttachment), !busy)
                    .clicked()
            {
                *state.confirm_delete = Some(file.name.clone());
            }
            if icons::icon_button(ui, icons::DOWNLOAD, t(lang, Key::SaveAttachment), !busy)
                .clicked()
            {
                action = Some(Action::SaveAttachment(file.name.clone()));
            }
            ui.label(
                RichText::new(file_size(lang, file.size))
                    .size(theme::text::UI)
                    .color(theme::MUTED),
            );
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                decor_glyph(ui, file_icon(&file.name), theme::ICON_MD, theme::MUTED);
                truncating_label(
                    ui,
                    &file.name,
                    egui::FontId::proportional(theme::text::BODY),
                    theme::TEXT,
                );
            });
        });
    });
    action
}

fn delete_modal(
    ctx: &Context,
    lang: Lang,
    name: &str,
    state: &mut ViewState<'_>,
) -> Option<Action> {
    let id = Id::unique("delete-attachment");
    let first_frame = ctx.data(|data| data.get_temp::<String>(id).as_deref() != Some(name));
    let busy = state.busy;
    let mut action = None;
    let mut cancelled = false;
    let response = theme::modal(id).show(ctx, |ui| {
        ui.set_width(MODAL_WIDTH);
        ui.spacing_mut().item_spacing.y = theme::space::SM;
        ui.label(
            RichText::new(format!("{} {name}?", t(lang, Key::DeleteAttachment)))
                .font(theme::medium(theme::text::SUBHEAD)),
        );
        ui.label(RichText::new(t(lang, Key::DeleteAttachmentNote)).color(theme::MUTED));
        ui.add_space(theme::space::SM);
        ui.horizontal(|ui| {
            let cancel = ui.add(egui::Button::new(t(lang, Key::Cancel)));
            theme::focus_ring(ui, &cancel, theme::radius::CONTROL);
            if first_frame {
                cancel.request_focus();
            }
            cancelled = cancel.clicked();
            if theme::danger_button(ui, t(lang, Key::DeleteAttachment), !busy).clicked() {
                action = Some(Action::DeleteAttachment(name.to_owned()));
            }
        });
    });
    if action.is_some() || cancelled || response.should_close() {
        *state.confirm_delete = None;
        ctx.data_mut(|data| data.remove::<String>(id));
    } else if first_frame {
        ctx.data_mut(|data| data.insert_temp(id, name.to_owned()));
    }
    action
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
    use crate::theme::tests::{input, labels};
    use eframe::egui::{Event, Modifiers, PointerButton, pos2};

    fn document(lines: usize) -> Document {
        let body = (0..lines)
            .map(|line| {
                if line == 0 {
                    "TOP MARKER".to_owned()
                } else {
                    format!("Paragraph {line} of the procedure.")
                }
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        serde_json::from_value(serde_json::json!({
            "meta": {
                "id": "guide", "title": "Hand washing", "department": "Production",
                "tags": ["hygiene"], "access": "internal", "updated": "2026-02-02",
                "review_due": "2030-01-01"
            },
            "body": body,
        }))
        .unwrap()
    }

    fn files(names: &[&str]) -> Load<Vec<AttachmentInfo>> {
        Load::Ready(
            names
                .iter()
                .map(|name| AttachmentInfo {
                    name: (*name).to_owned(),
                    size: 2048,
                })
                .collect(),
        )
    }

    struct Harness {
        ctx: Context,
        cache: CommonMarkCache,
        confirm: Option<String>,
    }

    struct Run {
        action: Action,
        output: egui::FullOutput,
    }

    impl Harness {
        fn new() -> Self {
            let ctx = Context::default();
            ctx.enable_accesskit();
            theme::apply(&ctx);
            Self {
                ctx,
                cache: CommonMarkCache::default(),
                confirm: None,
            }
        }

        fn frame(
            &mut self,
            events: Vec<Event>,
            load: &Load<Document>,
            attachments: &Load<Vec<AttachmentInfo>>,
            staff: bool,
            scroll: Option<Scroll>,
        ) -> Run {
            let mut action = Action::None;
            let confirm = &mut self.confirm;
            let cache = &mut self.cache;
            let mut output = self.ctx.run_ui(input(events), |ui| {
                action = show(
                    ui,
                    Lang::En,
                    load,
                    cache,
                    ViewState {
                        version: 1,
                        pinned: false,
                        staff,
                        attachments,
                        busy: false,
                        confirm_delete: confirm,
                        scroll,
                    },
                );
            });
            output.textures_delta.clear();
            Run { action, output }
        }

        /// Moves, presses and releases the primary button over the widget
        /// carrying `label`. Returns the action of the release frame.
        fn click(
            &mut self,
            label: &str,
            widest: bool,
            load: &Load<Document>,
            attachments: &Load<Vec<AttachmentInfo>>,
            staff: bool,
        ) -> Action {
            let centre = bounds(
                &self.frame(vec![], load, attachments, staff, None).output,
                label,
                widest,
            )
            .map(|(x0, y0, x1, y1)| pos2(((x0 + x1) / 2.0) as f32, ((y0 + y1) / 2.0) as f32))
            .unwrap_or_else(|| panic!("no widget labelled {label}"));
            let button = |pressed| Event::PointerButton {
                pos: centre,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            self.frame(
                vec![Event::PointerMoved(centre)],
                load,
                attachments,
                staff,
                None,
            );
            self.frame(vec![button(true)], load, attachments, staff, None);
            self.frame(vec![button(false)], load, attachments, staff, None)
                .action
        }
    }

    /// Bounds of the node with this label. With `widest`, the widest such node.
    fn bounds(
        output: &egui::FullOutput,
        label: &str,
        widest: bool,
    ) -> Option<(f64, f64, f64, f64)> {
        let mut found: Vec<_> = output
            .platform_output
            .accesskit_update
            .iter()
            .flat_map(|update| update.nodes.iter())
            .filter(|(_, node)| node.label() == Some(label))
            .filter_map(|(_, node)| node.bounds())
            .map(|rect| (rect.x0, rect.y0, rect.x1, rect.y1))
            .collect();
        found.sort_by(|a, b| (a.2 - a.0).total_cmp(&(b.2 - b.0)));
        if widest {
            found.pop()
        } else {
            found.into_iter().next()
        }
    }

    /// Top edge of the first painted text containing `needle`. Text scrolled out of view is not painted.
    fn text_top(output: &egui::FullOutput, needle: &str) -> Option<f32> {
        fn walk(shape: &egui::epaint::Shape, needle: &str) -> Option<f32> {
            match shape {
                egui::epaint::Shape::Text(text) => {
                    text.galley.text().contains(needle).then_some(text.pos.y)
                }
                egui::epaint::Shape::Vec(shapes) => {
                    shapes.iter().find_map(|shape| walk(shape, needle))
                }
                _ => None,
            }
        }
        output
            .shapes
            .iter()
            .find_map(|clipped| walk(&clipped.shape, needle))
    }

    fn has(output: &egui::FullOutput, label: &str) -> bool {
        labels(output).iter().any(|text| text == label)
    }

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

    #[test]
    fn reading_column_is_capped_and_inset_is_clamped() {
        assert_eq!(column(400.0), (24.0, 352.0));
        let (inset, width) = column(760.0);
        assert!((inset - 28.0).abs() < 0.01 && width == 680.0);
        assert_eq!(column(1600.0), (96.0, 680.0));
    }

    #[test]
    fn file_icons_follow_the_extension() {
        assert_eq!(file_icon("a.PDF"), icons::FILE_PDF);
        assert_eq!(file_icon("a.jpeg"), icons::FILE_IMAGE);
        assert_eq!(file_icon("a.csv"), icons::FILE_TEXT);
        assert_eq!(file_icon("a.bin"), icons::FILE);
        assert_eq!(file_icon("noext"), icons::FILE);
    }

    #[test]
    fn header_actions_stay_visible_after_body_scroll() {
        let mut harness = Harness::new();
        let load = Load::Ready(document(120));
        let list = files(&["a.txt"]);
        harness.frame(vec![], &load, &list, true, None);
        let before = harness.frame(vec![], &load, &list, true, None).output;
        let edit = bounds(&before, "Edit", false).expect("edit button");
        let top = text_top(&before, "TOP MARKER").expect("first body line");

        harness.frame(vec![], &load, &list, true, Some(Scroll::Bottom));
        let after = harness.frame(vec![], &load, &list, true, None).output;
        let moved = text_top(&after, "TOP MARKER");
        assert!(
            moved.is_none_or(|y| y < top - 100.0),
            "body should have scrolled: {top:?} -> {moved:?}"
        );
        assert_eq!(bounds(&after, "Edit", false), Some(edit));
        for label in ["Print", "Copy reference", "Attach file"] {
            assert!(bounds(&after, label, false).is_some(), "{label}");
        }
    }

    #[test]
    fn page_keys_scroll_down_and_back_up() {
        let mut harness = Harness::new();
        let load = Load::Ready(document(120));
        let list = files(&[]);
        harness.frame(vec![], &load, &list, false, None);
        let start = harness.frame(vec![], &load, &list, false, None).output;
        let top = text_top(&start, "TOP MARKER").expect("first body line");

        harness.frame(vec![], &load, &list, false, Some(Scroll::PageDown));
        let down = harness.frame(vec![], &load, &list, false, None).output;
        let moved = text_top(&down, "TOP MARKER");
        assert!(moved.is_none_or(|y| y < top - 100.0), "{top} -> {moved:?}");

        harness.frame(vec![], &load, &list, false, Some(Scroll::Top));
        let home = harness.frame(vec![], &load, &list, false, None).output;
        assert_eq!(text_top(&home, "TOP MARKER"), Some(top));
    }

    #[test]
    fn deleting_an_attachment_asks_first_and_cancel_keeps_it() {
        let mut harness = Harness::new();
        let load = Load::Ready(document(2));
        let list = files(&["shift-checklist.txt"]);
        harness.frame(vec![], &load, &list, true, None);

        let action = harness.click("Delete", false, &load, &list, true);
        assert!(matches!(action, Action::None));
        assert_eq!(harness.confirm.as_deref(), Some("shift-checklist.txt"));
        let asking = harness.frame(vec![], &load, &list, true, None).output;
        assert!(has(&asking, "Delete shift-checklist.txt?"));

        let action = harness.click("Cancel", false, &load, &list, true);
        assert!(matches!(action, Action::None), "cancel must not delete");
        assert_eq!(harness.confirm, None);
        let after = harness.frame(vec![], &load, &list, true, None).output;
        assert!(!has(&after, "Delete shift-checklist.txt?"));
        assert!(has(&after, "shift-checklist.txt"));
    }

    #[test]
    fn confirming_the_modal_deletes_the_named_file() {
        let mut harness = Harness::new();
        let load = Load::Ready(document(2));
        let list = files(&["shift-checklist.txt"]);
        harness.confirm = Some("shift-checklist.txt".to_owned());
        harness.frame(vec![], &load, &list, true, None);
        // The text button in the modal is wider than the icon button in the row.
        let action = harness.click("Delete", true, &load, &list, true);
        assert!(matches!(
            action,
            Action::DeleteAttachment(name) if name == "shift-checklist.txt"
        ));
        assert_eq!(harness.confirm, None);
    }

    #[test]
    fn empty_viewer_shows_hints() {
        let mut harness = Harness::new();
        let output = harness
            .frame(vec![], &Load::Empty, &Load::Empty, false, None)
            .output;
        for label in ["Select a document", "Ctrl+K", "Enter", "Browse results"] {
            assert!(has(&output, label), "{label}: {:?}", labels(&output));
        }
    }

    #[test]
    fn failed_load_shows_retry_and_returns_it() {
        let mut harness = Harness::new();
        let load = Load::Failed(NetError::Timeout);
        let output = harness
            .frame(vec![], &load, &Load::Empty, false, None)
            .output;
        assert!(has(&output, "Retry"));
        assert!(has(&output, t(Lang::En, Key::Timeout)));
        let action = harness.click("Retry", false, &load, &Load::Empty, false);
        assert!(matches!(action, Action::Retry));
    }

    #[test]
    fn loading_shows_a_label() {
        let mut harness = Harness::new();
        let output = harness
            .frame(vec![], &Load::Loading, &Load::Empty, false, None)
            .output;
        assert!(has(&output, "Loading…"));
    }

    #[test]
    fn readers_without_staff_role_see_no_edit_or_attach() {
        let mut harness = Harness::new();
        let load = Load::Ready(document(2));
        let empty = files(&[]);
        for staff in [false, true] {
            let output = harness.frame(vec![], &load, &empty, staff, None).output;
            assert_eq!(has(&output, "Edit"), staff, "staff={staff}");
            // Header icon plus the inline button of the empty card.
            let attach = labels(&output)
                .iter()
                .filter(|label| *label == "Attach file")
                .count();
            assert_eq!(attach, if staff { 2 } else { 0 }, "staff={staff}");
            assert!(has(&output, "Print"));
        }
    }

    #[test]
    fn header_shows_review_stamp_access_and_tags() {
        let mut harness = Harness::new();
        let load = Load::Ready(document(2));
        let list = files(&["a.pdf"]);
        let output = harness.frame(vec![], &load, &list, true, None).output;
        let all = labels(&output);
        assert!(
            all.iter().any(|label| label.starts_with("Review ")),
            "{all:?}"
        );
        assert!(has(&output, "Internal"));
        assert!(has(&output, "#hygiene"));
        assert!(has(&output, "Attachments · 1"));
        assert!(
            all.iter()
                .filter(|label| label.contains("Internal"))
                .all(|label| !label
                    .chars()
                    .any(|c| ('\u{e000}'..='\u{f8ff}').contains(&c))),
            "{all:?}"
        );
    }
}
