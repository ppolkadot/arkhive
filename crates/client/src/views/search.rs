use std::sync::Arc;
use std::time::Duration;

use chrono::NaiveDate;
use eframe::egui::{
    self, Align, Align2, Frame, Id, Layout, Rect, RichText, Role, ScrollArea, Sense, Stroke,
    StrokeKind, TextEdit, Ui, UiBuilder, WidgetInfo, WidgetText, pos2, vec2,
};
use shared::{AccessLevel, api::MAX_QUERY_LEN};

use crate::i18n::{Key, Lang, short_date, t};
use crate::net::ResultRow;
use crate::views::Load;
use crate::{icons, theme};

/// Results panel width in points: the default and the range the user can drag within.
pub const PANEL_DEFAULT: f32 = 340.0;
pub const PANEL_MIN: f32 = 260.0;
pub const PANEL_MAX: f32 = 480.0;
/// Below this window width the department filter becomes a single menu.
const COMPACT_WIDTH: f32 = 900.0;
/// Share of the hover fill that shows on a selected row.
const HOVER_ON_SELECTED: f32 = 0.5;
/// How long an empty list waits before it shows the spinner.
const COLD_LOAD_DELAY: Duration = Duration::from_millis(150);
/// Rows kept on screen while a newer request is in flight.
const STALE_OPACITY: f32 = 0.6;
const ROW_HEIGHT_COMPACT: f32 = 64.0;
const ROW_HEIGHT_SNIPPET: f32 = 84.0;
const SNIPPET_ROWS: usize = 2;

pub fn input_id() -> Id {
    Id::unique("document-query")
}

pub struct Bar<'a> {
    pub query: &'a mut String,
    pub focus: bool,
    pub departments: &'a [String],
    pub department: &'a mut Option<String>,
    pub staff: bool,
    pub reload_pending: bool,
}

#[derive(Default)]
pub struct BarActions {
    pub query_changed: bool,
    pub department_changed: bool,
    pub reload: bool,
    pub new_document: bool,
}

pub fn bar(ui: &mut Ui, lang: Lang, view: Bar<'_>) -> BarActions {
    let Bar {
        query,
        focus,
        departments,
        department,
        staff,
        reload_pending,
    } = view;
    egui::Panel::top("search")
        .resizable(false)
        .frame(
            Frame::new()
                .fill(theme::BG)
                .inner_margin(theme::pad(theme::space::LG, theme::space::MD)),
        )
        .show(ui, |ui| {
            let focused = focus || ui.ctx().memory(|memory| memory.has_focus(input_id()));
            let query_changed = Frame::new()
                .fill(theme::ELEVATED)
                .stroke(Stroke::new(
                    1.0,
                    if focused {
                        theme::SELECTED_BORDER
                    } else {
                        theme::BORDER
                    },
                ))
                .corner_radius(theme::radius::CONTROL)
                .inner_margin(theme::pad(theme::space::MD, theme::space::XS))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(icons::glyph(icons::SEARCH, theme::ICON_LG, theme::MUTED));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let cleared = if query.is_empty() {
                                theme::keycap(ui, t(lang, Key::SearchShortcut));
                                false
                            } else {
                                clear_button(ui, lang).clicked()
                            };
                            if cleared {
                                query.clear();
                            }
                            let width = ui.available_width();
                            let field = ui.add(
                                TextEdit::singleline(query)
                                    .id(input_id())
                                    .char_limit(MAX_QUERY_LEN)
                                    .hint_text(t(lang, Key::Search))
                                    .desired_width(width)
                                    .min_size(vec2(width, theme::CONTROL))
                                    .frame(Frame::new()),
                            );
                            if focus || cleared {
                                field.request_focus();
                            }
                            field.changed() || cleared
                        })
                        .inner
                    })
                    .inner
                })
                .inner;
            let mut actions = BarActions {
                query_changed,
                ..Default::default()
            };
            if !departments.is_empty() || staff {
                ui.add_space(theme::space::XS);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if staff {
                            actions.new_document = new_document_button(ui, lang);
                            actions.reload = reload_button(ui, lang, reload_pending);
                        }
                        if !departments.is_empty() {
                            if staff {
                                hairline(ui);
                            }
                            let width = ui.available_width();
                            ui.allocate_ui_with_layout(
                                vec2(width, theme::CONTROL),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    department_filter(
                                        ui,
                                        lang,
                                        departments,
                                        department,
                                        &mut actions,
                                    )
                                },
                            );
                        }
                    });
                });
            }
            actions
        })
        .inner
}

fn clear_button(ui: &mut Ui, lang: Lang) -> egui::Response {
    let text = t(lang, Key::ClearSearch);
    let button = egui::Button::new(icons::glyph(icons::X, theme::ICON_SM, theme::MUTED))
        .frame(false)
        .min_size(vec2(theme::CONTROL_SM, theme::CONTROL_SM));
    let response = ui.add(button).on_hover_text(text);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
    theme::focus_ring(ui, &response, theme::radius::CONTROL);
    response
}

fn new_document_button(ui: &mut Ui, lang: Lang) -> bool {
    let text = t(lang, Key::NewDocument);
    let label = icons::label(icons::NEW, text, theme::text::UI, theme::BG);
    let tip = format!("{} ({})", text, t(lang, Key::NewShortcut));
    let response = theme::primary_button(ui, label, true).on_hover_text(tip);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
    response.clicked()
}

/// Icon button that turns into a spinner while the reload runs.
fn reload_button(ui: &mut Ui, lang: Lang, pending: bool) -> bool {
    if pending {
        ui.allocate_ui_with_layout(
            vec2(theme::CONTROL, theme::CONTROL),
            Layout::centered_and_justified(egui::Direction::LeftToRight),
            |ui| theme::spinner(ui, theme::ICON_MD),
        );
        false
    } else {
        icons::icon_button(ui, icons::RELOAD, t(lang, Key::ReloadIndex), true).clicked()
    }
}

/// Vertical hairline between toolbar groups.
fn hairline(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(1.0, theme::CONTROL), Sense::hover());
    ui.painter().vline(
        rect.center().x,
        rect.y_range(),
        Stroke::new(1.0, theme::BORDER),
    );
}

/// Department chips that fit, then a menu for the rest. One menu on narrow windows.
fn department_filter(
    ui: &mut Ui,
    lang: Lang,
    departments: &[String],
    department: &mut Option<String>,
    actions: &mut BarActions,
) {
    let all = t(lang, Key::AllDepartments);
    let more = t(lang, Key::MoreDepartments);
    let gap = ui.spacing().item_spacing.x;
    let width = ui.available_width();
    let all_width = theme::chip_width(ui, all);
    let more_width = theme::chip_width(ui, more) + theme::ICON_LG + theme::space::XL;
    let compact =
        ui.ctx().content_rect().width() < COMPACT_WIDTH || width < all_width + gap + more_width;

    let mut shown = 0;
    if !compact {
        let total = departments.iter().fold(all_width, |sum, name| {
            sum + gap + theme::chip_width(ui, name)
        });
        let reserve = if total <= width {
            0.0
        } else {
            gap + more_width
        };
        let mut used = all_width;
        for name in departments {
            let next = used + gap + theme::chip_width(ui, name);
            if next + reserve > width {
                break;
            }
            used = next;
            shown += 1;
        }
    }

    let mut chosen: Option<Option<String>> = None;
    if !compact {
        if theme::selectable_chip(ui, all, department.is_none()).clicked() && department.is_some() {
            chosen = Some(None);
        }
        for name in &departments[..shown] {
            let selected = department.as_ref() == Some(name);
            if theme::selectable_chip(ui, name, selected).clicked() && !selected {
                chosen = Some(Some(name.clone()));
            }
        }
    }
    if compact || shown < departments.len() {
        let rest = if compact {
            departments
        } else {
            &departments[shown..]
        };
        let current = department.as_ref().filter(|name| rest.contains(name));
        let fallback = if compact { all } else { more };
        let label = current.map_or(fallback, String::as_str);
        let (id, menu_width) = if compact {
            ("department-menu", width.min(PANEL_MAX))
        } else {
            ("department-more", more_width)
        };
        egui::ComboBox::from_id_salt(id)
            .selected_text(RichText::new(label).font(theme::medium(theme::text::META)))
            .width(menu_width)
            .show_ui(ui, |ui| {
                if compact && ui.selectable_label(department.is_none(), all).clicked() {
                    chosen = Some(None);
                }
                for name in rest {
                    let selected = department.as_ref() == Some(name);
                    if ui.selectable_label(selected, name).clicked() {
                        chosen = Some(Some(name.clone()));
                    }
                }
            });
    }
    if let Some(next) = chosen
        && next != *department
    {
        *department = next;
        actions.department_changed = true;
    }
}

#[derive(Default)]
pub struct ListActions {
    pub selected: Option<usize>,
    pub pin: Option<String>,
    pub retry: bool,
    pub clear_search: bool,
    pub all_departments: bool,
    /// Current panel width, for saving.
    pub width: Option<f32>,
}

pub struct Results<'a> {
    pub load: &'a Load<Vec<ResultRow>>,
    pub recent: bool,
    pub selected: Option<usize>,
    pub scroll_to: Option<usize>,
    pub pins: &'a [String],
    /// Time since the request in flight started, if one is running.
    pub waiting: Option<Duration>,
    /// Saved panel width.
    pub width: Option<f32>,
    /// A department filter is active.
    pub filtered: bool,
    pub guest: bool,
}

pub fn results(ui: &mut Ui, lang: Lang, view: Results<'_>) -> ListActions {
    let Results {
        load,
        recent,
        selected,
        scroll_to,
        pins,
        waiting,
        width,
        filtered,
        guest,
    } = view;
    let stale = waiting.is_some() && matches!(load, Load::Ready(rows) if !rows.is_empty());
    let count = match load {
        Load::Ready(rows) if !recent => Some(rows.len()),
        _ => None,
    };
    let panel = egui::Panel::left("results")
        .default_size(width.unwrap_or(PANEL_DEFAULT).clamp(PANEL_MIN, PANEL_MAX))
        .size_range(PANEL_MIN..=PANEL_MAX)
        .resizable(true)
        .frame(
            Frame::new()
                .fill(theme::ELEVATED)
                .inner_margin(theme::pad_all(theme::space::MD)),
        )
        .show(ui, |ui| {
            ui.set_min_height(ui.available_height());
            header(ui, lang, recent, count, stale);
            ui.add_space(theme::space::XS);
            match load {
                Load::Loading => {
                    let waited = waiting.unwrap_or_default();
                    if waited >= COLD_LOAD_DELAY {
                        ui.horizontal(|ui| {
                            theme::spinner(ui, theme::ICON_SM);
                            ui.label(RichText::new(t(lang, Key::Loading)).color(theme::MUTED));
                        });
                    } else {
                        ui.ctx().request_repaint_after(COLD_LOAD_DELAY - waited);
                    }
                    ListActions::default()
                }
                Load::Failed(error) => {
                    ui.label(RichText::new(t(lang, error.key())).color(theme::ERROR));
                    ListActions {
                        retry: ui.button(t(lang, Key::Retry)).clicked(),
                        ..Default::default()
                    }
                }
                Load::Ready(rows) if !rows.is_empty() => {
                    ui.scope(|ui| {
                        if stale {
                            ui.multiply_opacity(STALE_OPACITY);
                        }
                        let view = Rows {
                            rows,
                            recent,
                            selected,
                            scroll_to,
                            pins,
                            interactive: !stale,
                        };
                        rows_view(ui, lang, &view)
                    })
                    .inner
                }
                _ => empty_state(ui, lang, recent, filtered, guest),
            }
        });
    ListActions {
        width: Some(panel.response.rect.width()),
        ..panel.inner
    }
}

fn empty_state(ui: &mut Ui, lang: Lang, recent: bool, filtered: bool, guest: bool) -> ListActions {
    let mut actions = ListActions::default();
    let key = if recent {
        Key::NoDocuments
    } else {
        Key::NoResults
    };
    ui.label(RichText::new(t(lang, key)).color(theme::MUTED));
    if !recent {
        actions.clear_search = text_button(ui, t(lang, Key::ClearSearch)).clicked();
    }
    if filtered {
        actions.all_departments = text_button(ui, t(lang, Key::SearchAllDepartments)).clicked();
    }
    if guest {
        ui.label(
            RichText::new(t(lang, Key::GuestPublicOnly))
                .size(theme::text::META)
                .color(theme::MUTED),
        );
    }
    actions
}

fn text_button(ui: &mut Ui, text: &str) -> egui::Response {
    let response = ui.button(text);
    theme::focus_ring(ui, &response, theme::radius::CONTROL);
    response
}

/// Title row. The spinner slot is always reserved so the list does not move.
fn header(ui: &mut Ui, lang: Lang, recent: bool, count: Option<usize>, refreshing: bool) {
    let title = t(lang, if recent { Key::Recent } else { Key::Results });
    let title = match count {
        Some(count) => format!("{title} \u{b7} {count}"),
        None => title.to_owned(),
    };
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(title)
                .font(theme::medium(theme::text::UI))
                .color(theme::MUTED),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (rect, _) =
                ui.allocate_exact_size(vec2(theme::text::META, theme::text::META), Sense::hover());
            if refreshing {
                ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                    theme::spinner(ui, theme::text::META);
                });
            }
        });
    });
}

fn has_snippet(row: &ResultRow) -> bool {
    row.snippet.as_ref().is_some_and(|text| !text.is_empty())
}

/// 64 for a row without a snippet, 84 with one.
fn row_height(row: &ResultRow) -> f32 {
    if has_snippet(row) {
        ROW_HEIGHT_SNIPPET
    } else {
        ROW_HEIGHT_COMPACT
    }
}

enum Entry {
    Label(Key),
    Row(usize),
}

/// Top edge and height of every group label and row in the scrolled content.
struct Plan {
    entries: Vec<(Entry, f32, f32)>,
    total: f32,
}

impl Plan {
    fn new(rows: &[ResultRow], pins: &[String], grouped: bool, spacing: f32) -> Self {
        let label_height = theme::text::META_LINE + theme::space::XS;
        let mut entries = Vec::new();
        let mut top = 0.0;
        let mut group: Option<bool> = None;
        for (index, row) in rows.iter().enumerate() {
            if grouped {
                let pinned = pins.contains(&row.meta.id);
                if group != Some(pinned) {
                    group = Some(pinned);
                    let key = if pinned {
                        Key::Pinned
                    } else {
                        Key::RecentGroup
                    };
                    entries.push((Entry::Label(key), top, label_height));
                    top += label_height + spacing;
                }
            }
            let height = row_height(row);
            entries.push((Entry::Row(index), top, height));
            top += height + spacing;
        }
        Self {
            entries,
            total: (top - spacing).max(0.0),
        }
    }

    /// Top and bottom of a row. A group label right above it counts as part of it.
    fn span(&self, index: usize) -> Option<(f32, f32)> {
        let position = self
            .entries
            .iter()
            .position(|(entry, ..)| matches!(entry, Entry::Row(row) if *row == index))?;
        let (_, top, height) = &self.entries[position];
        let start = match position.checked_sub(1).map(|before| &self.entries[before]) {
            Some((Entry::Label(_), label_top, _)) => *label_top,
            _ => *top,
        };
        Some((start, top + height))
    }
}

struct Rows<'a> {
    rows: &'a [ResultRow],
    recent: bool,
    selected: Option<usize>,
    scroll_to: Option<usize>,
    pins: &'a [String],
    interactive: bool,
}

fn rows_view(ui: &mut Ui, lang: Lang, view: &Rows<'_>) -> ListActions {
    let Rows {
        rows,
        recent,
        selected,
        scroll_to,
        pins,
        interactive,
    } = *view;
    let grouped = recent && rows.iter().any(|row| pins.contains(&row.meta.id));
    let plan = Plan::new(rows, pins, grouped, ui.spacing().item_spacing.y);
    let mut area = ScrollArea::vertical()
        .id_salt("rows")
        .auto_shrink([false, false]);
    if let Some((top, bottom)) = scroll_to.and_then(|index| plan.span(index)) {
        let height = ui.available_height();
        let id = ui.make_persistent_id(egui::IdSalt::new("rows"));
        let offset = egui::scroll_area::State::load(ui.ctx(), id)
            .map_or(0.0, |state| state.clamped_offset().y);
        let target = top.min(offset.max(bottom - height));
        if target != offset {
            area = area.vertical_scroll_offset(target);
        }
    }

    let today = chrono::Local::now().date_naive();
    area.show_viewport(ui, |ui, viewport| {
        let origin = ui.cursor().min;
        let width = ui.available_width();
        ui.set_height(plan.total);
        let mut actions = ListActions::default();
        for (entry, top, height) in &plan.entries {
            if top + height < viewport.min.y || *top > viewport.max.y {
                continue;
            }
            let rect = Rect::from_min_size(origin + vec2(0.0, *top), vec2(width, *height));
            match entry {
                Entry::Label(key) => group_label(ui, rect, t(lang, *key)),
                Entry::Row(index) => {
                    let item = &rows[*index];
                    let state = RowState {
                        selected: selected == Some(*index),
                        pinned: pins.contains(&item.meta.id),
                        interactive,
                    };
                    let result = row(ui, lang, item, rect, state, today);
                    if result.pin {
                        actions.pin = Some(item.meta.id.clone());
                    } else if result.clicked {
                        actions.selected = Some(*index);
                    }
                }
            }
        }
        actions
    })
    .inner
}

fn group_label(ui: &Ui, rect: Rect, text: &str) {
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        theme::medium(theme::text::META),
        theme::MUTED,
    );
    let at = rect.left_top() + vec2(theme::space::XS, 0.0);
    ui.painter().galley(at, galley, theme::MUTED);
}

#[derive(Clone, Copy)]
struct RowState {
    selected: bool,
    pinned: bool,
    interactive: bool,
}

#[derive(Default)]
struct RowResult {
    clicked: bool,
    pin: bool,
}

/// Draws one row at `rect`. Everything inside is painted or placed in child
/// Uis over the rect, so the parent layout cursor never moves.
fn row(
    ui: &mut Ui,
    lang: Lang,
    row: &ResultRow,
    rect: Rect,
    state: RowState,
    today: NaiveDate,
) -> RowResult {
    let RowState {
        selected,
        pinned,
        interactive,
    } = state;
    let id = ui.make_persistent_id(("row", &row.meta.id));
    let sense = if interactive {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, id, sense);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, interactive, &row.meta.title));
    let over = interactive && response.contains_pointer();
    let hover = theme::animated(ui, id.with("hover"), over);
    let selection = theme::animated(ui, id.with("selection"), selected);
    let resting = theme::ELEVATED.lerp_to_gamma(theme::HOVER, hover);
    let chosen = theme::SELECTED.lerp_to_gamma(theme::HOVER, hover * HOVER_ON_SELECTED);
    let border = theme::BORDER.lerp_to_gamma(theme::SELECTED_BORDER, selection);
    ui.painter().rect(
        rect,
        theme::radius::CONTROL,
        resting.lerp_to_gamma(chosen, selection),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    if selection > 0.0 {
        let bar = Rect::from_min_max(
            rect.left_top() + vec2(0.0, theme::space::SM),
            pos2(
                rect.left() + theme::SELECTION_BAR,
                rect.bottom() - theme::space::SM,
            ),
        );
        ui.painter().rect_filled(
            bar,
            theme::radius::TAG,
            theme::ACCENT.gamma_multiply(selection),
        );
    }

    let left = rect.left() + theme::space::MD;
    let right = rect.right() - theme::space::MD;
    let pin_left = right - theme::XXL_CONTROL;
    let snippet = row.snippet.as_ref().filter(|text| !text.is_empty());
    let snippet_height = snippet.map_or(0.0, |_| SNIPPET_ROWS as f32 * theme::text::META_LINE);
    let content =
        theme::text::BODY_LINE + theme::space::XS + theme::text::META_LINE + snippet_height;
    let top = rect.top() + ((rect.height() - content) * 0.5).max(0.0);

    let internal = row.meta.access == AccessLevel::Internal;
    let tag_width = if internal {
        let galley = internal_tag(lang).into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Small,
        );
        galley.size().x + theme::space::SM
    } else {
        0.0
    };
    let title = title_galley(ui, &row.meta.title, pin_left - left - tag_width);
    ui.painter().galley(pos2(left, top), title, theme::TEXT);
    if internal {
        let tag_rect = Rect::from_min_max(
            pos2(pin_left - tag_width, top),
            pos2(pin_left, top + theme::text::BODY_LINE),
        );
        overlay(ui, tag_rect, Layout::right_to_left(Align::Center), |ui| {
            let tag = theme::meta_tag(ui, internal_tag(lang), theme::MUTED);
            tag.widget_info(|| WidgetInfo::labeled(Role::Label, true, t(lang, Key::Internal)));
        });
    }

    let meta_top = top + theme::text::BODY_LINE + theme::space::XS;
    let meta_rect = Rect::from_min_max(
        pos2(left, meta_top),
        pos2(right, meta_top + theme::text::META_LINE),
    );
    overlay(ui, meta_rect, Layout::right_to_left(Align::Center), |ui| {
        if let Some(due) = row.meta.review_due {
            theme::review_stamp(ui, lang, due, row.meta.is_overdue(today));
        }
        let text = format!(
            "{} \u{b7} {}",
            row.meta.department,
            short_date(lang, row.meta.updated, today)
        );
        let text = RichText::new(text)
            .size(theme::text::META)
            .color(theme::MUTED);
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.add(egui::Label::new(text).truncate().selectable(false));
        });
    });

    if let Some(snippet) = snippet {
        let galley = snippet_galley(ui, snippet, row.highlight, right - left);
        let at = pos2(left, meta_top + theme::text::META_LINE);
        ui.painter().galley(at, galley, theme::MUTED);
    }
    theme::focus_ring(ui, &response, theme::radius::CONTROL);

    let mut result = RowResult::default();
    if interactive {
        let pin_rect = Rect::from_min_size(
            pos2(
                pin_left + (theme::XXL_CONTROL - theme::CONTROL) * 0.5,
                top + (theme::text::BODY_LINE - theme::CONTROL) * 0.5,
            ),
            vec2(theme::CONTROL, theme::CONTROL),
        );
        let show = over || selected || pinned;
        let pin = row_pin(ui, lang, id.with("pin"), pin_rect, pinned, show);
        result.pin = pin.clicked();
        result.clicked = response.clicked();
    }
    result
}

fn internal_tag(lang: Lang) -> WidgetText {
    icons::label(
        icons::LOCK,
        t(lang, Key::Internal),
        theme::text::META,
        theme::MUTED,
    )
}

/// Runs `add` in a child Ui over `rect`. Labels there do not take clicks.
fn overlay(ui: &mut Ui, rect: Rect, layout: Layout, add: impl FnOnce(&mut Ui)) {
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(layout));
    child.style_mut().interaction.selectable_labels = false;
    child.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
    add(&mut child);
}

fn title_galley(ui: &Ui, text: &str, width: f32) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(
        text.to_owned(),
        theme::medium(theme::text::BODY),
        theme::TEXT,
        width.max(1.0),
    );
    job.wrap.max_rows = 1;
    job.sections[0].format.line_height = Some(theme::text::BODY_LINE);
    ui.fonts_mut(|fonts| fonts.layout_job(job))
}

/// Snippet in MUTED. The matched range is ACCENT and medium weight, so it
/// stands out without relying on colour.
fn snippet_galley(
    ui: &Ui,
    text: &str,
    highlight: Option<(u32, u32)>,
    width: f32,
) -> Arc<egui::Galley> {
    ui.fonts_mut(|fonts| fonts.layout_job(snippet_job(text, highlight, width)))
}

fn snippet_job(text: &str, highlight: Option<(u32, u32)>, width: f32) -> egui::text::LayoutJob {
    let byte = |chars: u32| {
        text.char_indices()
            .nth(chars as usize)
            .map_or(text.len(), |(index, _)| index)
    };
    let plain = egui::TextFormat {
        font_id: egui::FontId::proportional(theme::text::META),
        color: theme::MUTED,
        line_height: Some(theme::text::META_LINE),
        ..Default::default()
    };
    let marked = egui::TextFormat {
        font_id: theme::medium(theme::text::META),
        color: theme::ACCENT,
        ..plain.clone()
    };
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width.max(1.0);
    job.wrap.max_rows = SNIPPET_ROWS;
    match highlight.map(|(from, to)| (byte(from), byte(to))) {
        Some((from, to)) if from < to => {
            job.append(&text[..from], 0.0, plain.clone());
            job.append(&text[from..to], 0.0, marked);
            job.append(&text[to..], 0.0, plain);
        }
        _ => job.append(text, 0.0, plain),
    }
    job
}

/// Frameless pin button in a reserved slot. It is always sensed, so a click on
/// it never reaches the row. It is drawn only on row hover, focus, selection,
/// or when the document is pinned.
fn row_pin(
    ui: &mut Ui,
    lang: Lang,
    id: Id,
    rect: Rect,
    pinned: bool,
    show: bool,
) -> egui::Response {
    let response = ui.interact(rect, id, Sense::click());
    let label = pin_label(lang, pinned);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    if show || response.hovered() || response.has_focus() {
        let fill = if response.is_pointer_button_down_on() {
            Some(theme::ACTIVE)
        } else if response.hovered() {
            Some(theme::SECONDARY)
        } else {
            None
        };
        if let Some(fill) = fill {
            ui.painter().rect_filled(rect, theme::radius::CONTROL, fill);
        }
        let color = if pinned {
            theme::ACCENT
        } else if response.hovered() {
            theme::TEXT
        } else {
            theme::MUTED
        };
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            icons::STAR,
            icons::font(theme::ICON_MD),
            color,
        );
    }
    theme::focus_ring(ui, &response, theme::radius::CONTROL);
    let tip = if pinned {
        t(lang, Key::PinnedTip)
    } else {
        label
    };
    response.on_hover_text(tip)
}

pub fn pin_button(ui: &mut Ui, lang: Lang, pinned: bool) -> egui::Response {
    let label = pin_label(lang, pinned);
    let response = ui
        .scope(|ui| {
            ui.spacing_mut().button_padding = vec2(theme::space::XS, theme::space::XS);
            ui.add(
                egui::Button::new(icons::glyph(
                    icons::STAR,
                    theme::ICON_MD,
                    if pinned { theme::ACCENT } else { theme::MUTED },
                ))
                .min_size(vec2(theme::CONTROL, theme::CONTROL))
                .selected(pinned),
            )
        })
        .inner
        .on_hover_text(label);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    theme::focus_ring(ui, &response, theme::radius::CONTROL);
    response
}

pub fn pin_label(lang: Lang, pinned: bool) -> &'static str {
    t(lang, if pinned { Key::Unpin } else { Key::Pin })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::tests::{input, labels, run};
    use eframe::egui::{Event, Modifiers, PointerButton};
    use shared::DocumentMeta;

    fn meta(title: &str) -> DocumentMeta {
        serde_json::from_value(serde_json::json!({
            "id": title.to_lowercase(),
            "title": title,
            "department": "Operations",
            "tags": [],
            "access": "public",
            "updated": "2026-02-02"
        }))
        .unwrap()
    }

    fn row(title: &str) -> ResultRow {
        ResultRow {
            meta: meta(title),
            snippet: None,
            highlight: None,
        }
    }

    fn found(title: &str, snippet: &str, highlight: Option<(u32, u32)>) -> ResultRow {
        ResultRow {
            meta: meta(title),
            snippet: Some(snippet.to_owned()),
            highlight,
        }
    }

    fn view(load: &Load<Vec<ResultRow>>) -> Results<'_> {
        Results {
            load,
            recent: false,
            selected: None,
            scroll_to: None,
            pins: &[],
            waiting: None,
            width: None,
            filtered: false,
            guest: false,
        }
    }

    fn shown(load: &Load<Vec<ResultRow>>, waiting: Option<Duration>) -> Vec<String> {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let output = run(&ctx, vec![], |ui| {
            results(
                ui,
                Lang::En,
                Results {
                    waiting,
                    ..view(load)
                },
            );
        });
        labels(&output)
    }

    fn bounds(output: &egui::FullOutput, label: &str) -> egui::accesskit::Rect {
        output
            .platform_output
            .accesskit_update
            .iter()
            .flat_map(|update| update.nodes.iter())
            .find(|(_, node)| node.label() == Some(label))
            .and_then(|(_, node)| node.bounds())
            .unwrap_or_else(|| panic!("no node {label}"))
    }

    fn frame_with(
        ctx: &egui::Context,
        load: &Load<Vec<ResultRow>>,
        events: Vec<Event>,
    ) -> (egui::FullOutput, ListActions) {
        let mut taken = ListActions::default();
        let output = run(ctx, events, |ui| {
            taken = results(ui, Lang::En, view(load));
        });
        (output, taken)
    }

    #[test]
    fn rows_stay_on_screen_while_a_newer_request_runs() {
        let load = Load::Ready(vec![row("Opening checklist"), row("Closing checklist")]);
        let labels = shown(&load, Some(Duration::from_millis(900)));
        assert!(labels.iter().any(|label| label == "Opening checklist"));
        assert!(labels.iter().any(|label| label == "Closing checklist"));
        assert!(
            !labels
                .iter()
                .any(|label| label == t(Lang::En, Key::Loading))
        );
    }

    #[test]
    fn pin_buttons_do_not_push_rows_together() {
        let load = Load::Ready(vec![row("Opening checklist"), row("Closing checklist")]);
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let (output, _) = frame_with(&ctx, &load, vec![]);
        let first = bounds(&output, "Opening checklist");
        let second = bounds(&output, "Closing checklist");
        assert!((first.y1 - first.y0 - f64::from(ROW_HEIGHT_COMPACT)).abs() < 0.5);
        assert!(second.y0 >= first.y1);
    }

    #[test]
    fn row_height_follows_the_snippet_and_rows_never_overlap() {
        let load = Load::Ready(vec![
            row("Recent one"),
            found("Search two", "wash the equipment", Some((9, 18))),
            row("Recent three"),
        ]);
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let (output, _) = frame_with(&ctx, &load, vec![]);
        let [one, two, three] = ["Recent one", "Search two", "Recent three"].map(|title| {
            let rect = bounds(&output, title);
            (rect.y0, rect.y1)
        });
        assert!((one.1 - one.0 - f64::from(ROW_HEIGHT_COMPACT)).abs() < 0.5);
        assert!((two.1 - two.0 - f64::from(ROW_HEIGHT_SNIPPET)).abs() < 0.5);
        assert!((three.1 - three.0 - f64::from(ROW_HEIGHT_COMPACT)).abs() < 0.5);
        assert!(two.0 >= one.1 && three.0 >= two.1);
    }

    #[test]
    fn overdue_internal_rows_say_so_in_words_and_stay_inside_the_row() {
        let meta: DocumentMeta = serde_json::from_value(serde_json::json!({
            "id": "long",
            "title": "Procedimento de recebimento e conferência de mercadorias refrigeradas",
            "department": "Recursos Humanos e Desenvolvimento",
            "tags": [],
            "access": "internal",
            "updated": "2020-02-02",
            "review_due": "2020-03-04"
        }))
        .unwrap();
        let load = Load::Ready(vec![ResultRow {
            meta,
            snippet: Some("texto do documento com a palavra buscada no meio".to_owned()),
            highlight: Some((33, 40)),
        }]);
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let output = run(&ctx, vec![], |ui| {
            let view = Results {
                width: Some(PANEL_MIN),
                ..view(&load)
            };
            results(ui, Lang::Pt, view);
        });
        let nodes: Vec<_> = output
            .platform_output
            .accesskit_update
            .iter()
            .flat_map(|update| update.nodes.iter())
            .collect();
        let stamp = nodes
            .iter()
            .filter_map(|(_, node)| node.label().or_else(|| node.value()))
            .find(|label| label.contains(t(Lang::Pt, Key::Overdue)))
            .unwrap_or_else(|| panic!("overdue stamp {:?}", labels(&output)));
        assert!(stamp.contains(t(Lang::Pt, Key::Review)));
        assert!(
            !stamp
                .chars()
                .any(|c| ('\u{e000}'..='\u{f8ff}').contains(&c))
        );
        let row = nodes
            .iter()
            .find(|(_, node)| {
                node.label()
                    .is_some_and(|label| label.starts_with("Procedimento"))
            })
            .and_then(|(_, node)| node.bounds())
            .expect("row");
        for (_, node) in &nodes {
            let Some(bounds) = node.bounds() else {
                continue;
            };
            let inside_row = bounds.y0 >= row.y0 && bounds.y1 <= row.y1;
            if inside_row && node.label() != Some(&row_label(&output)) {
                assert!(
                    bounds.x1 <= row.x1 + 0.5,
                    "{:?} {bounds:?} {row:?}",
                    node.label()
                );
            }
        }
    }

    fn row_label(output: &egui::FullOutput) -> String {
        labels(output)
            .into_iter()
            .find(|label| label.starts_with("Procedimento"))
            .unwrap_or_default()
    }

    #[test]
    fn row_content_fits_inside_both_row_heights() {
        let compact = theme::text::BODY_LINE + theme::space::XS + theme::text::META_LINE;
        let with_snippet = compact + SNIPPET_ROWS as f32 * theme::text::META_LINE;
        assert!(compact + 2.0 * theme::space::XS <= ROW_HEIGHT_COMPACT);
        assert!(with_snippet + 2.0 * theme::space::XS <= ROW_HEIGHT_SNIPPET);
    }

    fn pointer(events: &[Event], ctx: &egui::Context, load: &Load<Vec<ResultRow>>) -> ListActions {
        let mut merged = ListActions::default();
        for event in events {
            let (_, actions) = frame_with(ctx, load, vec![event.clone()]);
            merged.selected = merged.selected.or(actions.selected);
            merged.pin = merged.pin.or(actions.pin);
        }
        merged
    }

    fn click_at(position: egui::Pos2) -> [Event; 3] {
        [
            Event::PointerMoved(position),
            Event::PointerButton {
                pos: position,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
            Event::PointerButton {
                pos: position,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ]
    }

    #[test]
    fn a_click_on_the_pin_pins_and_does_not_select_the_row() {
        let load = Load::Ready(vec![row("Opening checklist"), row("Closing checklist")]);
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let (output, _) = frame_with(&ctx, &load, vec![]);
        let pin = bounds(&output, t(Lang::En, Key::Pin));
        let centre = egui::pos2(
            ((pin.x0 + pin.x1) * 0.5) as f32,
            ((pin.y0 + pin.y1) * 0.5) as f32,
        );
        let actions = pointer(&click_at(centre), &ctx, &load);
        assert_eq!(actions.pin.as_deref(), Some("opening checklist"));
        assert_eq!(actions.selected, None);
    }

    #[test]
    fn a_click_beside_the_pin_selects_the_row() {
        let load = Load::Ready(vec![row("Opening checklist"), row("Closing checklist")]);
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let (output, _) = frame_with(&ctx, &load, vec![]);
        let rect = bounds(&output, "Closing checklist");
        let body = egui::pos2(
            (rect.x0 + f64::from(theme::space::XL)) as f32,
            ((rect.y0 + rect.y1) * 0.5) as f32,
        );
        let actions = pointer(&click_at(body), &ctx, &load);
        assert_eq!(actions.selected, Some(1));
        assert_eq!(actions.pin, None);
    }

    #[test]
    fn stale_rows_take_no_clicks() {
        let load = Load::Ready(vec![row("Opening checklist")]);
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut acted = false;
        let waiting = Some(Duration::from_millis(500));
        let output = run(&ctx, vec![], |ui| {
            results(
                ui,
                Lang::En,
                Results {
                    waiting,
                    ..view(&load)
                },
            );
        });
        let rect = bounds(&output, "Opening checklist");
        let body = egui::pos2((rect.x0 + 30.0) as f32, ((rect.y0 + rect.y1) * 0.5) as f32);
        for event in click_at(body) {
            run(&ctx, vec![event], |ui| {
                let actions = results(
                    ui,
                    Lang::En,
                    Results {
                        waiting,
                        ..view(&load)
                    },
                );
                acted |= actions.selected.is_some() || actions.pin.is_some();
            });
        }
        assert!(!acted);
    }

    #[test]
    fn empty_results_offer_clear_search_and_the_other_exits() {
        let load = Load::Ready(Vec::new());
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let output = run(&ctx, vec![], |ui| {
            results(ui, Lang::En, view(&load));
        });
        let names = labels(&output);
        assert!(
            names
                .iter()
                .any(|label| label == t(Lang::En, Key::NoResults))
        );
        assert!(
            names
                .iter()
                .any(|label| label == t(Lang::En, Key::ClearSearch))
        );
        for key in [Key::SearchAllDepartments, Key::GuestPublicOnly] {
            assert!(!names.iter().any(|label| label == t(Lang::En, key)));
        }

        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let output = run(&ctx, vec![], |ui| {
            let view = Results {
                filtered: true,
                guest: true,
                ..view(&load)
            };
            results(ui, Lang::Pt, view);
        });
        let names = labels(&output);
        for key in [
            Key::NoResults,
            Key::ClearSearch,
            Key::SearchAllDepartments,
            Key::GuestPublicOnly,
        ] {
            assert!(
                names.iter().any(|label| label == t(Lang::Pt, key)),
                "{key:?}"
            );
        }
    }

    #[test]
    fn recent_list_has_no_clear_search() {
        let load = Load::Ready(Vec::new());
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let output = run(&ctx, vec![], |ui| {
            results(
                ui,
                Lang::En,
                Results {
                    recent: true,
                    ..view(&load)
                },
            );
        });
        let names = labels(&output);
        assert!(
            names
                .iter()
                .any(|label| label == t(Lang::En, Key::NoDocuments))
        );
        assert!(
            !names
                .iter()
                .any(|label| label == t(Lang::En, Key::ClearSearch))
        );
    }

    #[test]
    fn empty_list_waits_before_showing_the_spinner() {
        let load = Load::Loading;
        let quick = shown(&load, Some(Duration::from_millis(50)));
        assert!(!quick.iter().any(|label| label == t(Lang::En, Key::Loading)));
        let slow = shown(&load, Some(Duration::from_millis(200)));
        assert!(slow.iter().any(|label| label == t(Lang::En, Key::Loading)));
    }

    #[test]
    fn pinned_and_recent_groups_get_labels_only_when_something_is_pinned() {
        let rows = vec![row("A"), row("B"), row("C")];
        let pins = vec!["a".to_owned()];
        let spacing = 8.0;
        let grouped = Plan::new(&rows, &pins, true, spacing);
        let kinds: Vec<_> = grouped
            .entries
            .iter()
            .map(|(entry, ..)| match entry {
                Entry::Label(Key::Pinned) => "pinned".to_owned(),
                Entry::Label(_) => "recent".to_owned(),
                Entry::Row(index) => index.to_string(),
            })
            .collect();
        assert_eq!(kinds, ["pinned", "0", "recent", "1", "2"]);
        let flat = Plan::new(&rows, &[], false, spacing);
        assert_eq!(flat.entries.len(), 3);
        let (top, bottom) = grouped.span(0).unwrap();
        assert_eq!(top, 0.0);
        assert!(bottom > ROW_HEIGHT_COMPACT);
        assert!(grouped.total > flat.total);
    }

    #[test]
    fn snippet_job_marks_only_the_matched_word() {
        let job = snippet_job("Steps \u{b7} Wash the equipment", Some((17, 26)), 200.0);
        let parts: Vec<(&str, egui::Color32)> = job
            .sections
            .iter()
            .map(|section| {
                (
                    &job.text[section.byte_range.start.0..section.byte_range.end.0],
                    section.format.color,
                )
            })
            .collect();
        assert_eq!(
            parts,
            [
                ("Steps \u{b7} Wash the ", theme::MUTED),
                ("equipment", theme::ACCENT),
                ("", theme::MUTED)
            ]
        );
        let plain = snippet_job("no match", None, 200.0);
        assert_eq!(plain.sections.len(), 1);
        let clipped = snippet_job("short", Some((2, 99)), 200.0);
        assert_eq!(&clipped.text, "short");
    }

    #[test]
    fn panel_width_comes_back_unchanged_and_stays_in_range() {
        let load = Load::Ready(vec![row("Opening checklist")]);
        let ctx = egui::Context::default();
        for _ in 0..3 {
            let mut width = 0.0;
            run(&ctx, vec![], |ui| {
                let view = Results {
                    width: Some(300.0),
                    ..view(&load)
                };
                width = results(ui, Lang::En, view).width.unwrap();
            });
            assert!((width - 300.0).abs() < 0.5, "{width}");
        }
        let fresh = egui::Context::default();
        run(&fresh, vec![], |ui| {
            let view = Results {
                width: Some(9000.0),
                ..view(&load)
            };
            let width = results(ui, Lang::En, view).width.unwrap();
            assert!((width - PANEL_MAX).abs() < 0.5, "{width}");
        });
    }

    fn bar_labels_at(size: egui::Vec2, departments: &[String]) -> (Vec<String>, f64) {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut query = String::new();
        let mut department = None;
        let mut raw = input(vec![]);
        raw.screen_rect = Some(Rect::from_min_size(egui::Pos2::ZERO, size));
        let mut output = ctx.run_ui(raw, |ui| {
            bar(
                ui,
                Lang::Pt,
                Bar {
                    query: &mut query,
                    focus: false,
                    departments,
                    department: &mut department,
                    staff: true,
                    reload_pending: false,
                },
            );
        });
        output.textures_delta.clear();
        let right = output
            .platform_output
            .accesskit_update
            .iter()
            .flat_map(|update| update.nodes.iter())
            .filter_map(|(_, node)| node.bounds())
            .map(|rect| rect.x1)
            .fold(0.0, f64::max);
        (labels(&output), right)
    }

    fn many_departments() -> Vec<String> {
        [
            "Produção",
            "Loja",
            "Suprimentos",
            "Recursos Humanos",
            "Tecnologia",
            "Financeiro",
            "Manutenção",
            "Qualidade",
        ]
        .map(str::to_owned)
        .to_vec()
    }

    #[test]
    fn department_filter_never_runs_past_the_right_edge() {
        let departments = many_departments();
        let more = t(Lang::Pt, Key::MoreDepartments);
        for (width, expect_more) in [(1100.0, true), (1920.0, false), (760.0, false)] {
            let (labels, right) = bar_labels_at(vec2(width, 700.0), &departments);
            assert!(right <= f64::from(width), "{width}: {right}");
            assert_eq!(
                labels.iter().any(|label| label == more),
                expect_more,
                "{width}: {labels:?}"
            );
        }
    }

    #[test]
    fn search_field_reserves_room_for_the_key_hint_or_clear_button() {
        let (labels, _) = bar_labels_at(vec2(760.0, 480.0), &[]);
        assert!(
            labels
                .iter()
                .any(|label| label == t(Lang::Pt, Key::SearchShortcut))
        );
        assert!(
            !labels
                .iter()
                .any(|label| label == t(Lang::Pt, Key::ClearSearch))
        );
    }
}
