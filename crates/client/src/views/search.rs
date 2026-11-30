use eframe::egui::{
    self, Frame, Id, Margin, Rect, RichText, Role, ScrollArea, Sense, Stroke, StrokeKind, TextEdit,
    Ui, WidgetInfo,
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
    pub reload_message: Option<(Key, bool, f32)>,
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
        reload_message,
    } = view;
    egui::Panel::top("search")
        .resizable(false)
        .frame(
            Frame::new()
                .fill(theme::BG)
                .inner_margin(Margin::symmetric(16, 12)),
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
                .corner_radius(6)
                .inner_margin(Margin::symmetric(10, 4))
                .show(ui, |ui| {
                    let field_width = ui.available_width() - 84.0;
                    ui.horizontal(|ui| {
                        ui.label(icons::glyph(icons::SEARCH, 17.0, theme::MUTED));
                        let field = ui.add(
                            TextEdit::singleline(query)
                                .id(input_id())
                                .char_limit(MAX_QUERY_LEN)
                                .hint_text(t(lang, Key::Search))
                                .desired_width(field_width)
                                .min_size(egui::vec2(field_width, 28.0))
                                .frame(Frame::new()),
                        );
                        if focus {
                            field.request_focus();
                        }
                        theme::chip(ui, t(lang, Key::SearchShortcut), theme::MUTED);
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
                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    if staff {
                        actions.new_document = ui
                            .add(icons::action(icons::NEW, t(lang, Key::NewDocument)))
                            .clicked();
                        actions.reload = ui
                            .add_enabled(
                                !reload_pending,
                                icons::action(icons::RELOAD, t(lang, Key::ReloadIndex)),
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
            if let Some((message, error, opacity)) = reload_message {
                ui.scope(|ui| {
                    ui.multiply_opacity(opacity);
                    ui.colored_label(
                        if error { theme::ERROR } else { theme::MUTED },
                        t(lang, message),
                    );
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

pub fn results(
    ui: &mut Ui,
    lang: Lang,
    load: &Load<Vec<ResultRow>>,
    recent: bool,
    selected: Option<usize>,
    scroll_to: Option<usize>,
    pins: &[String],
) -> ListActions {
    let width = (ui.available_width() * 0.38).round();
    egui::Panel::left("results")
        .exact_size(width)
        .resizable(false)
        .frame(
            Frame::new()
                .fill(theme::ELEVATED)
                .inner_margin(Margin::same(12)),
        )
        .show(ui, |ui| {
            ui.set_min_height(ui.available_height());
            ui.label(
                RichText::new(t(lang, if recent { Key::Recent } else { Key::Results }))
                    .font(theme::medium(13.0))
                    .color(theme::MUTED),
            );
            ui.add_space(4.0);
            match load {
                Load::Loading => {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(14.0).color(theme::ACCENT));
                        ui.label(RichText::new(t(lang, Key::Loading)).color(theme::MUTED));
                    });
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
                    rows_view(ui, lang, rows, selected, scroll_to, pins)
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

fn rows_view(
    ui: &mut Ui,
    lang: Lang,
    rows: &[ResultRow],
    selected: Option<usize>,
    scroll_to: Option<usize>,
    pins: &[String],
) -> ListActions {
    let row_height = 88.0;
    let mut area = ScrollArea::vertical()
        .id_salt("rows")
        .auto_shrink([false, false]);
    if let Some(index) = scroll_to {
        let row = index as f32 * (row_height + ui.spacing().item_spacing.y);
        let height = ui.available_height();
        let id = ui.make_persistent_id(egui::IdSalt::new("rows"));
        let offset = egui::scroll_area::State::load(ui.ctx(), id)
            .map_or(0.0, |state| state.clamped_offset().y);
        let target = row.min(offset.max(row + row_height - height));
        if target != offset {
            area = area.vertical_scroll_offset(target);
        }
    }

    area.show_rows(ui, row_height, rows.len(), |ui, range| {
        let mut actions = ListActions::default();
        for index in range {
            let item = &rows[index];
            let pinned = pins.contains(&item.meta.id);
            let response = row(ui, lang, item, selected == Some(index), row_height);
            let rect = Rect::from_min_size(
                response.rect.right_top() + egui::vec2(-31.0, 4.0),
                egui::vec2(27.0, 23.0),
            );
            let pin = ui
                .place(rect, pin_button(pinned))
                .on_hover_text(pin_label(lang, pinned));
            pin.widget_info(|| WidgetInfo::labeled(Role::Button, true, pin_label(lang, pinned)));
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

fn row(ui: &mut Ui, lang: Lang, row: &ResultRow, selected: bool, height: f32) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), height), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &row.meta.title));
    let hover = theme::animated(
        ui,
        response.id.with("hover"),
        response.hovered() || response.has_focus(),
    );
    let selection = theme::animated(ui, response.id.with("selection"), selected);
    let fill = theme::ELEVATED
        .lerp_to_gamma(theme::SECONDARY, hover)
        .lerp_to_gamma(theme::SELECTED, selection);
    let border = theme::BORDER.lerp_to_gamma(theme::SELECTED_BORDER, hover.max(selection));
    let painter = ui.painter();
    painter.rect(rect, 5, fill, Stroke::new(1.0, border), StrokeKind::Inside);
    let start = rect.min + egui::vec2(12.0, 7.0);
    let width = rect.width() - 24.0;
    let title = line(
        ui,
        row.meta.title.clone(),
        theme::medium(14.0),
        theme::TEXT,
        width - 24.0,
        1,
    );
    painter.galley(start, title, theme::TEXT);
    let mut meta_width = width;
    if row.meta.access == AccessLevel::Internal {
        let badge = painter.layout_no_wrap(
            t(lang, Key::Internal).to_owned(),
            theme::medium(10.0),
            theme::MUTED,
        );
        let badge_width = badge.size().x + 12.0;
        let badge_rect = Rect::from_min_size(
            egui::pos2(rect.right() - 12.0 - badge_width, start.y + 20.0),
            egui::vec2(badge_width, 17.0),
        );
        painter.rect(
            badge_rect,
            4,
            theme::SECONDARY,
            Stroke::new(1.0, theme::BORDER),
            StrokeKind::Inside,
        );
        painter.galley(badge_rect.min + egui::vec2(6.0, 1.5), badge, theme::MUTED);
        meta_width -= badge_width + 8.0;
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
    let meta = line(
        ui,
        metadata,
        egui::FontId::proportional(12.0),
        color,
        meta_width,
        1,
    );
    painter.galley(start + egui::vec2(0.0, 21.0), meta, color);
    if let Some(snippet) = row.snippet.as_ref().filter(|text| !text.is_empty()) {
        let snippet = line(
            ui,
            snippet.clone(),
            egui::FontId::proportional(12.0),
            theme::MUTED,
            width,
            2,
        );
        painter.galley(start + egui::vec2(0.0, 42.0), snippet, theme::MUTED);
    }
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

pub fn pin_button(pinned: bool) -> egui::Button<'static> {
    egui::Button::new(icons::glyph(
        icons::STAR,
        16.0,
        if pinned { theme::ACCENT } else { theme::MUTED },
    ))
    .selected(pinned)
}

pub fn pin_label(lang: Lang, pinned: bool) -> &'static str {
    t(lang, if pinned { Key::Unpin } else { Key::Pin })
}
