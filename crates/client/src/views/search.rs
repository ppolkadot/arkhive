use std::time::Duration;

use eframe::egui::{
    self, Frame, Id, Rect, RichText, Role, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui,
    UiBuilder, WidgetInfo,
};
use shared::{AccessLevel, api::MAX_QUERY_LEN};

use crate::i18n::{Key, Lang, date, t};
use crate::net::ResultRow;
use crate::views::Load;
use crate::{icons, theme};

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
                    let field_width = ui.available_width() - 84.0;
                    ui.horizontal(|ui| {
                        ui.label(icons::glyph(icons::SEARCH, theme::ICON_LG, theme::MUTED));
                        let field = ui.add(
                            TextEdit::singleline(query)
                                .id(input_id())
                                .char_limit(MAX_QUERY_LEN)
                                .hint_text(t(lang, Key::Search))
                                .desired_width(field_width)
                                .min_size(egui::vec2(field_width, theme::CONTROL))
                                .frame(Frame::new()),
                        );
                        if focus {
                            field.request_focus();
                        }
                        theme::keycap(ui, t(lang, Key::SearchShortcut));
                        field
                    })
                    .inner
                })
                .inner
                .changed();
            let mut actions = BarActions {
                query_changed,
                ..Default::default()
            };
            if !departments.is_empty() || staff {
                ui.add_space(theme::space::XS);
                ui.horizontal(|ui| {
                    if staff {
                        actions.new_document =
                            icons::action_button(ui, icons::NEW, t(lang, Key::NewDocument), true)
                                .clicked();
                        actions.reload = icons::action_button(
                            ui,
                            icons::RELOAD,
                            t(lang, Key::ReloadIndex),
                            !reload_pending,
                        )
                        .clicked();
                    }
                    ScrollArea::horizontal()
                        .id_salt("departments")
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                if theme::selectable_chip(
                                    ui,
                                    t(lang, Key::AllDepartments),
                                    department.is_none(),
                                )
                                .clicked()
                                    && department.is_some()
                                {
                                    *department = None;
                                    actions.department_changed = true;
                                }
                                for name in departments {
                                    let selected = department.as_ref() == Some(name);
                                    if theme::selectable_chip(ui, name, selected).clicked()
                                        && !selected
                                    {
                                        *department = Some(name.clone());
                                        actions.department_changed = true;
                                    }
                                }
                            });
                        });
                });
            }
            actions
        })
        .inner
}

#[derive(Default)]
pub struct ListActions {
    pub selected: Option<usize>,
    pub pin: Option<String>,
    pub retry: bool,
}

/// How long an empty list waits before it shows the spinner.
const COLD_LOAD_DELAY: Duration = Duration::from_millis(150);
/// Rows kept on screen while a newer request is in flight.
const STALE_OPACITY: f32 = 0.6;
const ROW_HEIGHT: f32 = 88.0;

pub struct Results<'a> {
    pub load: &'a Load<Vec<ResultRow>>,
    pub recent: bool,
    pub selected: Option<usize>,
    pub scroll_to: Option<usize>,
    pub pins: &'a [String],
    /// Time since the request in flight started, if one is running.
    pub waiting: Option<Duration>,
}

pub fn results(ui: &mut Ui, lang: Lang, view: Results<'_>) -> ListActions {
    let Results {
        load,
        recent,
        selected,
        scroll_to,
        pins,
        waiting,
    } = view;
    let stale = waiting.is_some() && matches!(load, Load::Ready(rows) if !rows.is_empty());
    let width = (ui.available_width() * 0.38).round();
    egui::Panel::left("results")
        .exact_size(width)
        .resizable(false)
        .frame(
            Frame::new()
                .fill(theme::ELEVATED)
                .inner_margin(theme::pad_all(theme::space::MD)),
        )
        .show(ui, |ui| {
            ui.set_min_height(ui.available_height());
            header(ui, lang, recent, stale);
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
                        rows_view(ui, lang, rows, selected, scroll_to, pins, !stale)
                    })
                    .inner
                }
                _ => {
                    let key = if recent {
                        Key::NoDocuments
                    } else {
                        Key::NoResults
                    };
                    ui.label(RichText::new(t(lang, key)).color(theme::MUTED));
                    ListActions::default()
                }
            }
        })
        .inner
}

/// Title row. The spinner slot is always reserved so the list does not move.
fn header(ui: &mut Ui, lang: Lang, recent: bool, refreshing: bool) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(t(lang, if recent { Key::Recent } else { Key::Results }))
                .font(theme::medium(theme::text::UI))
                .color(theme::MUTED),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (rect, _) = ui.allocate_exact_size(
                egui::vec2(theme::text::META, theme::text::META),
                Sense::hover(),
            );
            if refreshing {
                ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                    theme::spinner(ui, theme::text::META);
                });
            }
        });
    });
}

fn rows_view(
    ui: &mut Ui,
    lang: Lang,
    rows: &[ResultRow],
    selected: Option<usize>,
    scroll_to: Option<usize>,
    pins: &[String],
    interactive: bool,
) -> ListActions {
    let mut area = ScrollArea::vertical()
        .id_salt("rows")
        .auto_shrink([false, false]);
    if let Some(index) = scroll_to {
        let row = index as f32 * (ROW_HEIGHT + ui.spacing().item_spacing.y);
        let height = ui.available_height();
        let id = ui.make_persistent_id(egui::IdSalt::new("rows"));
        let offset = egui::scroll_area::State::load(ui.ctx(), id)
            .map_or(0.0, |state| state.clamped_offset().y);
        let target = row.min(offset.max(row + ROW_HEIGHT - height));
        if target != offset {
            area = area.vertical_scroll_offset(target);
        }
    }

    area.show_rows(ui, ROW_HEIGHT, rows.len(), |ui, range| {
        let mut actions = ListActions::default();
        for index in range {
            let item = &rows[index];
            let pinned = pins.contains(&item.meta.id);
            let response = row(ui, lang, item, selected == Some(index), interactive);
            if !interactive {
                continue;
            }
            let rect = Rect::from_min_size(
                response.rect.right_top()
                    + egui::vec2(-(theme::CONTROL + theme::space::XS), theme::space::XS),
                egui::vec2(theme::CONTROL, theme::CONTROL),
            );
            let mut slot = ui.new_child(UiBuilder::new().max_rect(rect));
            let pin = pin_button(&mut slot, lang, pinned);
            if pin.clicked() {
                actions.pin = Some(item.meta.id.clone());
            } else if response.clicked() {
                actions.selected = Some(index);
            }
        }
        actions
    })
    .inner
}

fn row(
    ui: &mut Ui,
    lang: Lang,
    row: &ResultRow,
    selected: bool,
    interactive: bool,
) -> egui::Response {
    let sense = if interactive {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_HEIGHT), sense);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, interactive, &row.meta.title));
    let hover = theme::animated(
        ui,
        response.id.with("hover"),
        response.hovered() && interactive,
    );
    let selection = theme::animated(ui, response.id.with("selection"), selected);
    let fill = theme::ELEVATED
        .lerp_to_gamma(theme::HOVER, hover)
        .lerp_to_gamma(theme::SELECTED, selection);
    let border = theme::BORDER.lerp_to_gamma(theme::SELECTED_BORDER, selection);
    let painter = ui.painter();
    painter.rect(
        rect,
        theme::radius::CONTROL,
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    let start = rect.min + egui::vec2(theme::space::MD, theme::space::SM);
    let width = rect.width() - 2.0 * theme::space::MD;
    let title = line(
        ui,
        row.meta.title.clone(),
        theme::medium(theme::text::BODY),
        theme::TEXT,
        width - theme::CONTROL - theme::space::XS,
        1,
    );
    let mut cursor = start.y + title.size().y + theme::space::XS;
    painter.galley(start, title, theme::TEXT);
    let mut meta_width = width;
    let meta_font = egui::FontId::proportional(theme::text::META);
    if row.meta.access == AccessLevel::Internal {
        let badge = painter.layout_no_wrap(
            t(lang, Key::Internal).to_owned(),
            theme::medium(theme::text::META),
            theme::MUTED,
        );
        let padding = egui::vec2(theme::space::SM, theme::space::XS * 0.5);
        let size = badge.size() + 2.0 * padding;
        let badge_rect = Rect::from_min_size(
            egui::pos2(rect.right() - theme::space::MD - size.x, cursor),
            size,
        );
        painter.rect(
            badge_rect,
            theme::radius::TAG,
            theme::SECONDARY,
            Stroke::new(1.0, theme::BORDER),
            StrokeKind::Inside,
        );
        painter.galley(badge_rect.min + padding, badge, theme::MUTED);
        meta_width -= size.x + theme::space::SM;
    }
    let mut metadata = format!("{} · {}", row.meta.department, date(lang, row.meta.updated));
    let mut color = theme::MUTED;
    if let Some(due) = row.meta.review_due {
        let format = match lang {
            Lang::En => "%m/%d/%y",
            Lang::Pt => "%d/%m/%y",
        };
        metadata.push_str(&format!(
            " · {} {}",
            t(lang, Key::Review),
            due.format(format)
        ));
        if row.meta.is_overdue(chrono::Local::now().date_naive()) {
            color = theme::ERROR;
        }
    }
    let meta = line(ui, metadata, meta_font.clone(), color, meta_width, 1);
    let meta_height = meta.size().y;
    painter.galley(egui::pos2(start.x, cursor), meta, color);
    cursor += meta_height + theme::space::XS;
    if let Some(snippet) = row.snippet.as_ref().filter(|text| !text.is_empty()) {
        let snippet = line(ui, snippet.clone(), meta_font, theme::MUTED, width, 2);
        painter.galley(egui::pos2(start.x, cursor), snippet, theme::MUTED);
    }
    theme::focus_ring(ui, &response, theme::radius::CONTROL);
    response
}

fn line(
    ui: &Ui,
    text: String,
    font: egui::FontId,
    color: egui::Color32,
    width: f32,
    rows: usize,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(text, font, color, width.max(1.0));
    job.wrap.max_rows = rows;
    ui.fonts_mut(|fonts| fonts.layout_job(job))
}

pub fn pin_button(ui: &mut Ui, lang: Lang, pinned: bool) -> egui::Response {
    let label = pin_label(lang, pinned);
    let response = ui
        .scope(|ui| {
            ui.spacing_mut().button_padding = egui::vec2(theme::space::XS, theme::space::XS);
            ui.add(
                egui::Button::new(icons::glyph(
                    icons::STAR,
                    theme::ICON_MD,
                    if pinned { theme::ACCENT } else { theme::MUTED },
                ))
                .min_size(egui::vec2(theme::CONTROL, theme::CONTROL))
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
    use crate::theme::tests::{labels, run};
    use shared::DocumentMeta;

    fn row(title: &str) -> ResultRow {
        let meta: DocumentMeta = serde_json::from_value(serde_json::json!({
            "id": title.to_lowercase(),
            "title": title,
            "department": "Operations",
            "tags": [],
            "access": "public",
            "updated": "2026-02-02"
        }))
        .unwrap();
        ResultRow {
            meta,
            snippet: None,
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
                    load,
                    recent: false,
                    selected: None,
                    scroll_to: None,
                    pins: &[],
                    waiting,
                },
            );
        });
        labels(&output)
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
        let output = run(&ctx, vec![], |ui| {
            results(
                ui,
                Lang::En,
                Results {
                    load: &load,
                    recent: false,
                    selected: None,
                    scroll_to: None,
                    pins: &[],
                    waiting: None,
                },
            );
        });
        let bounds = |title: &str| {
            output
                .platform_output
                .accesskit_update
                .iter()
                .flat_map(|update| update.nodes.iter())
                .find(|(_, node)| node.label() == Some(title))
                .and_then(|(_, node)| node.bounds())
                .unwrap()
        };
        let first = bounds("Opening checklist");
        let second = bounds("Closing checklist");
        assert!((first.y1 - first.y0 - ROW_HEIGHT as f64).abs() < 0.5);
        assert!(second.y0 >= first.y1);
    }

    #[test]
    fn empty_list_waits_before_showing_the_spinner() {
        let load = Load::Loading;
        let quick = shown(&load, Some(Duration::from_millis(50)));
        assert!(!quick.iter().any(|label| label == t(Lang::En, Key::Loading)));
        let slow = shown(&load, Some(Duration::from_millis(200)));
        assert!(slow.iter().any(|label| label == t(Lang::En, Key::Loading)));
    }
}
