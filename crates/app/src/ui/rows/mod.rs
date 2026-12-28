//! Titles as cards, posters or table rows, in a grid that follows its width.

use std::rc::Rc;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, Key, Layout, Modifiers, Rect, Response, Role,
    Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2,
};
use kuro_core::list::SortKey;
use kuro_core::settings::{GestureAction, ListLayout, PosterProgress, ScoreDisplay};
use kuro_core::{ListEntry, ListStatus, Media, MediaKind, ReleaseStatus};

use crate::app::{Act, App};
use crate::backend::now;
use crate::i18n::{decimal, number, t, tf};
use crate::theme;
use crate::widgets::{self, paint_text, pill};
use crate::{format, icons};

/// Room kept free on the right for the scroll bar.
mod card;
mod poster;
mod table;

use card::{browse_card, card};
use poster::tile;
#[cfg(test)]
use table::Col;
use table::{table_columns, table_header, table_row, table_row_height};

const BAR: f32 = 12.0;
const GAP: f32 = 12.0;
const WHITE: Color32 = Color32::WHITE;

#[derive(Clone)]
pub struct Item {
    pub media: Rc<Media>,
    pub entry: Option<Rc<ListEntry>>,
    /// Position shown in rankings.
    pub rank: Option<usize>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Style {
    /// Personal list: progress and scores.
    Mine { show_status: bool },
    /// Discovery: format, dates, community numbers and synopsis.
    Browse,
}

// Text

fn progress_text(e: &ListEntry) -> String {
    let total = e.media.total().map_or("?".into(), |n| n.to_string());
    format!("{} / {total}", e.progress)
}

fn volume_text(e: &ListEntry) -> String {
    let total = e.media.volumes.map_or("?".into(), |n| n.to_string());
    format!("{} / {total}", e.progress_volumes)
}

fn my_score(e: &ListEntry) -> Option<String> {
    (e.score > 0).then(|| decimal(e.score10(), usize::from(!e.score.is_multiple_of(10))))
}

fn score_text(app: &App, e: &ListEntry) -> Option<String> {
    let mine = my_score(e);
    let avg = e.media.mean_score.map(|s| decimal(s, 2));
    match app.s.score_display {
        ScoreDisplay::None => None,
        ScoreDisplay::Mine => mine,
        ScoreDisplay::Average => avg,
        ScoreDisplay::Both => match (mine, avg) {
            (Some(m), Some(a)) => Some(format!("{m} · Ø {a}")),
            (Some(m), None) => Some(m),
            (None, Some(a)) => Some(format!("Ø {a}")),
            (None, None) => None,
        },
    }
}

/// `Ep 10 · Thu 17:26`, when an episode is coming.
pub fn airing_text(m: &Media) -> Option<String> {
    let Some(a) = m.next_airing.filter(|a| a.at > now()) else {
        return format::premiere_in(m, now());
    };
    Some(tf("Ep {} · {}", &[&a.episode, &format::airing_time(a.at, now())]))
}

/// Released episodes not watched yet.
pub fn behind(e: &ListEntry) -> Option<u32> {
    if e.media.kind != MediaKind::Anime || e.status != ListStatus::Current {
        return None;
    }
    let released = e.media.next_airing?.episode.saturating_sub(1);
    Some(released.saturating_sub(e.progress)).filter(|n| *n > 0)
}

fn when(m: &Media) -> String {
    match (m.kind, m.release) {
        (MediaKind::Manga, ReleaseStatus::Releasing) => format::release(m.release, m.kind).into(),
        (MediaKind::Anime, _) => match m.season_year() {
            Some(s) => format::season_year(s),
            None => format::release(m.release, m.kind).into(),
        },
        _ => m.start.map(format::month).unwrap_or_else(|| format::release(m.release, m.kind).into()),
    }
}

fn can_add(e: &ListEntry) -> bool {
    e.status != ListStatus::Completed || e.repeating
}

/// What the main button of a title does next.
fn next_label(e: &ListEntry) -> String {
    match e.media.kind {
        MediaKind::Anime => tf("Ep {}", &[&(e.progress + 1)]),
        MediaKind::Manga => tf("Ch {}", &[&(e.progress + 1)]),
    }
}

fn status_fill(app: &App, s: ListStatus) -> Color32 {
    if s == ListStatus::Current { app.p.fill } else { theme::for_white_text(app.p.status(s)) }
}

fn a11y_name(app: &App, item: &Item) -> String {
    let title = item.media.display_title(app.s.title_language);
    match &item.entry {
        Some(e) => format!("{title}, {}, {}", format::status(e.status, item.media.kind), progress_text(e)),
        None => title.to_owned(),
    }
}

// Grid

/// A thin line with a caption, between two groups of titles.
fn divider(ui: &Ui, p: &theme::Palette, x: f32, width: f32, y: f32, label: &str) {
    let g = widgets::galley(ui, label, theme::semibold(13.0), p.dim, width, 1);
    let mid = y;
    let left = x + 4.0;
    ui.painter().galley(pos2(left, mid - g.size().y / 2.0), g.clone(), p.dim);
    let from = left + g.size().x + 12.0;
    let stroke = Stroke::new(1.0, p.line);
    ui.painter().line_segment([pos2(from, mid), pos2(x + width, mid)], stroke);
}

/// Columns of at least `min` points that fill `avail`, and their width.
pub fn columns(avail: f32, min: f32, gap: f32) -> (usize, f32) {
    let n = ((avail + gap) / (min + gap)).floor().max(1.0);
    (n as usize, ((avail - gap * (n - 1.0)) / n).max(1.0))
}

#[derive(Clone, Copy)]
struct Anchor {
    cols: usize,
    step: f32,
    first: usize,
}

/// A virtual grid: only visible cells are laid out, and the first visible
/// title stays in place when the number of columns changes.
struct Grid<'a> {
    id: &'a str,
    count: usize,
    min: f32,
    gap: f32,
    /// First title of a second group, set apart by a labelled line.
    split: Option<(usize, &'a str)>,
}

/// Room taken by the line between the two groups.
const DIVIDER: f32 = 44.0;

impl Grid<'_> {
    fn show(
        self,
        app: &mut App,
        ui: &mut Ui,
        height: impl Fn(f32) -> f32,
        mut cell: impl FnMut(&mut App, &mut Ui, Rect, usize),
        footer: impl FnOnce(&mut App, &mut Ui),
    ) -> bool {
        let avail = (ui.available_width() - BAR).max(1.0);
        let (cols, w) = columns(avail, self.min, self.gap);
        let h = height(w);
        let step = h + self.gap;
        let split = self.split.map(|(at, _)| at).filter(|at| (1..self.count).contains(at));
        let rows = self.count.div_ceil(cols);
        // Where the second group starts, and its first title.
        let (second_y, second_i) = match split {
            Some(at) => (at.div_ceil(cols) as f32 * step + DIVIDER, at),
            None => (f32::INFINITY, self.count),
        };
        let y_of = |i: usize| {
            if i < second_i {
                (i / cols) as f32 * step
            } else {
                second_y + ((i - second_i) / cols) as f32 * step
            }
        };
        let index_at = |y: f32| {
            if y < second_y {
                (((y / step).floor().max(0.0) as usize) * cols).min(second_i)
            } else {
                second_i + ((y - second_y) / step).floor().max(0.0) as usize * cols
            }
        };
        let total = match split {
            Some(_) => second_y + (self.count - second_i).div_ceil(cols) as f32 * step,
            None => rows as f32 * step,
        };
        let key = egui::Id::unique(("grid-anchor", self.id));
        let mut area = egui::ScrollArea::vertical().id_salt(self.id).auto_shrink([false, false]);
        if let Some(a) = ui.data(|d| d.get_temp::<Anchor>(key))
            && (a.cols != cols || (a.step - step).abs() > 0.5)
        {
            area = area.vertical_scroll_offset(y_of(a.first.min(self.count.saturating_sub(1))));
        }
        let out = area.show_viewport(ui, |ui, view| {
            let origin = ui.max_rect().min;
            let first = index_at(view.min.y).min(self.count);
            let last = (index_at(view.max.y) + cols).min(self.count);
            for i in first..last {
                let at = origin
                    + vec2(
                        ((i - if i < second_i { 0 } else { second_i }) % cols) as f32 * (w + self.gap),
                        y_of(i),
                    );
                cell(app, ui, Rect::from_min_size(at, vec2(w, h)), i);
            }
            let body = Rect::from_min_size(origin, vec2(avail, total));
            ui.allocate_rect(body, Sense::hover());
            if let Some((_, label)) = self.split.filter(|_| split.is_some()) {
                let y = origin.y + second_y - DIVIDER / 2.0 - self.gap / 2.0;
                divider(ui, &app.p, origin.x, avail, y, label);
            }
            footer(app, ui);
            ui.add_space(16.0);
        });
        let offset = out.state.clamped_offset().y;
        let anchor = Anchor { cols, step, first: index_at(offset + self.gap) };
        ui.data_mut(|d| d.insert_temp(key, anchor));
        out.content_size.y - offset - out.inner_rect.height() < out.inner_rect.height().max(step * 2.0)
    }
}

/// Draws `items` in the chosen layout. Returns true when the end is near, so
/// more can be loaded.
#[allow(clippy::too_many_arguments)]
pub fn show(
    app: &mut App,
    ui: &mut Ui,
    id: &str,
    items: &[Item],
    layout: ListLayout,
    style: Style,
    split: Option<(usize, &str)>,
    footer: impl FnOnce(&mut App, &mut Ui),
) -> bool {
    let count = items.len();
    let gap = app.p.space(GAP);
    let row_h = table_row_height(&app.p);
    match (layout, style) {
        (ListLayout::Posters, _) => Grid { id, count, min: app.s.poster_width, gap, split }.show(
            app,
            ui,
            |w| w * 1.45 + 40.0,
            |app, ui, rect, i| tile(app, ui, rect, &items[i], style),
            footer,
        ),
        (ListLayout::Cards, Style::Mine { show_status }) => Grid { id, count, min: 310.0, gap, split }.show(
            app,
            ui,
            |_| 164.0,
            |app, ui, rect, i| card(app, ui, rect, &items[i], show_status),
            footer,
        ),
        (ListLayout::Cards, Style::Browse) => Grid { id, count, min: 320.0, gap, split }.show(
            app,
            ui,
            |w| if w < 360.0 { 190.0 } else { 204.0 },
            |app, ui, rect, i| browse_card(app, ui, rect, &items[i]),
            footer,
        ),
        (ListLayout::Table, _) => {
            let avail = (ui.available_width() - BAR).max(1.0);
            let ranked = items.first().is_some_and(|i| i.rank.is_some());
            let kind = items.first().map_or(MediaKind::Anime, |i| i.media.kind);
            let cols = table_columns(avail, style, kind, ranked);
            table_header(app, ui, avail, &cols, matches!(style, Style::Mine { .. }));
            Grid { id, count, min: f32::INFINITY, gap: 0.0, split }.show(
                app,
                ui,
                move |_| row_h,
                |app, ui, rect, i| table_row(app, ui, rect, &items[i], &cols, i),
                footer,
            )
        }
    }
}

// Interaction shared by cards and table rows

fn swipe_color(app: &App, g: GestureAction) -> Color32 {
    match g {
        GestureAction::Drop => app.p.red,
        GestureAction::Pause => app.p.orange,
        GestureAction::Complete => app.p.green,
        _ => app.p.tint,
    }
}

const SWIPE: f32 = 70.0;

/// Handles dragging sideways. Returns how far the content is moved.
fn swipe(app: &mut App, ui: &Ui, rect: Rect, round: CornerRadius, r: &Response, m: &Rc<Media>) -> f32 {
    if !r.dragged() && !r.drag_stopped() {
        return 0.0;
    }
    // The distance is gone on the frame the button is released.
    let key = r.id.with("dx");
    let dx = match r.total_drag_delta() {
        Some(d) => d.x,
        None => ui.data(|d| d.get_temp(key)).unwrap_or(0.0),
    };
    ui.data_mut(|d| d.insert_temp(key, dx));
    let g = if dx > 0.0 { app.s.gestures.swipe_right } else { app.s.gestures.swipe_left };
    if g == GestureAction::None {
        return 0.0;
    }
    if r.drag_stopped() {
        if dx.abs() >= SWIPE {
            app.act(Act::Gesture(g, m.clone()));
        }
        return 0.0;
    }
    let dx = dx.clamp(-130.0, 130.0);
    if dx.abs() > 4.0 {
        let on = dx.abs() >= SWIPE;
        let fill = theme::blend(app.p.card, swipe_color(app, g), if on { 0.9 } else { 0.45 });
        ui.painter().rect_filled(rect, round, fill);
        let x = if dx > 0.0 { rect.left() + 34.0 } else { rect.right() - 34.0 };
        let c = pos2(x, rect.center().y);
        ui.painter().text(
            c,
            Align2::CENTER_CENTER,
            format::gesture_icon(g),
            theme::icon(24.0),
            theme::on(fill),
        );
    }
    dx
}

/// Clicks and the context menu shared by every presentation.
fn finish(app: &mut App, r: &Response, item: &Item, hit_button: bool) {
    let g = app.s.gestures;
    if r.middle_clicked() {
        app.act(Act::Gesture(g.middle_click, item.media.clone()));
    }
    if r.double_clicked() && g.double_click != GestureAction::None {
        app.act(Act::Gesture(g.double_click, item.media.clone()));
    } else if r.clicked() && !hit_button {
        app.act(Act::Open(item.media.clone()));
    }
    let r = if hit_button { r.clone() } else { r.clone().on_hover_cursor(CursorIcon::PointingHand) };
    context_menu(app, &r, item);
}

/// The title's menu, opened by a right-click at the pointer, or by the Menu key or
/// Shift+F10 under the focused title. Opened by keyboard, its first entry takes the
/// focus, arrows move through it, and the focus comes back to the title when it closes.
fn context_menu(app: &mut App, r: &Response, item: &Item) {
    use egui::{Popup, SetOpenCommand};
    let ctx = &r.ctx;
    let by_key_id = Popup::default_response_id(r).with("keyboard");
    let pressed = r.has_focus()
        && ctx.input_mut(|i| {
            i.consume_key(Modifiers::NONE, Key::Menu) || i.consume_key(Modifiers::SHIFT, Key::F10)
        });
    if pressed {
        ctx.data_mut(|d| {
            d.insert_temp(by_key_id, true);
            d.insert_temp(focus_first_id(), true);
        });
    } else if r.secondary_clicked() {
        ctx.data_mut(|d| d.remove::<bool>(by_key_id));
    }
    let by_key = ctx.data(|d| d.get_temp::<bool>(by_key_id)).unwrap_or(false);
    let mut popup = Popup::context_menu(r);
    if pressed {
        popup = popup.open_memory(SetOpenCommand::Bool(true));
    }
    if by_key {
        popup = popup.anchor(r.rect);
    }
    if popup.show(|ui| menu(app, ui, item)).is_none() && by_key {
        ctx.data_mut(|d| d.remove::<bool>(by_key_id));
        r.request_focus();
    }
}

/// Asks a menu to put the focus on its first entry once it is laid out.
fn focus_first_id() -> egui::Id {
    egui::Id::unique("kuro-menu-focus-first")
}

/// Whether `keys` was pressed while a menu is open, once it is laid out.
fn menu_key(ui: &mut Ui, keys: &[Key]) -> bool {
    !ui.is_sizing_pass() && keys.iter().any(|k| ui.input_mut(|i| i.consume_key(Modifiers::NONE, *k)))
}

/// Keys of the statuses, in the order of [`ListStatus::ALL`].
const STATUS_KEYS: [(Key, &str); 5] =
    [(Key::Num1, "1"), (Key::Num2, "2"), (Key::Num3, "3"), (Key::Num4, "4"), (Key::Num5, "5")];

/// What can be done with a title. Every entry shows its key, which works while
/// the menu is open, besides arrows and Enter.
pub fn menu(app: &mut App, ui: &mut Ui, item: &Item) {
    ui.set_min_width(230.0);
    let m = item.media.clone();
    let entry = |app: &mut App, ui: &mut Ui, text: &str, hint: &str, keys: &[Key], a: Act| {
        let r = ui.add(egui::Button::new(text).shortcut_text(hint));
        if r.clicked() || menu_key(ui, keys) {
            app.act(a);
            ui.close();
        }
        r
    };
    let first = item.entry.as_ref().map(|e| {
        let first = entry(app, ui, t("Add one"), "+", &[Key::Plus, Key::Equals], Act::Step(m.clone(), 1));
        if m.kind == MediaKind::Manga {
            entry(app, ui, t("Add one volume"), "V", &[Key::V], Act::StepVolumes(m.clone(), 1));
        }
        entry(app, ui, t("Remove one"), "-", &[Key::Minus], Act::Step(m.clone(), -1));
        if e.status == ListStatus::Completed && !e.repeating {
            let label = if m.kind == MediaKind::Anime { t("Rewatch") } else { t("Reread") };
            entry(app, ui, label, "R", &[Key::R], Act::Repeat(m.clone()));
        }
        ui.separator();
        first
    });
    let current = item.entry.as_ref().map(|e| e.status);
    let status = ui.menu_button(t("Status"), |ui| {
        for (s, (_, hint)) in ListStatus::ALL.into_iter().zip(STATUS_KEYS) {
            let b =
                egui::Button::selectable(current == Some(s), format::status(s, m.kind)).shortcut_text(hint);
            if ui.add(b).clicked() {
                app.act(Act::SetStatus(m.clone(), s));
                ui.close();
            }
        }
    });
    // The statuses' keys work from the menu itself, without opening the submenu.
    for (s, (key, _)) in ListStatus::ALL.into_iter().zip(STATUS_KEYS) {
        if menu_key(ui, &[key]) {
            app.act(Act::SetStatus(m.clone(), s));
            ui.close();
        }
    }
    custom_lists(app, ui, item);
    // Once laid out: the popup's first pass only measures it.
    let first = first.unwrap_or(status.response);
    if !ui.is_sizing_pass() && ui.data_mut(|d| d.remove_temp::<bool>(focus_first_id())).is_some() {
        first.request_focus();
    }
    let edit = if item.entry.is_some() { t("Edit…") } else { t("Add to list…") };
    entry(app, ui, edit, "E", &[Key::E], Act::Edit(m.clone()));
    if item.entry.as_ref().is_some_and(|e| e.status == ListStatus::Current) {
        entry(
            app,
            ui,
            t("Start binge session"),
            "B",
            &[Key::B],
            Act::Gesture(GestureAction::Binge, m.clone()),
        );
    }
    ui.separator();
    if let Some(u) = m.web_url(m.service) {
        entry(app, ui, t("Open in browser"), "W", &[Key::W], Act::Url(u.clone()));
        entry(app, ui, t("Copy link"), "C", &[Key::C], Act::Copy(u));
    }
    if let Some(e) = item.entry.as_ref().filter(|_| app.s.link_actions) {
        let link = kuro_core::links::step_link(e.media.media_ref(), 1);
        entry(app, ui, t("Copy a link that adds one"), "L", &[Key::L], Act::Copy(link));
    }
    if item.entry.is_some() {
        ui.separator();
        entry(app, ui, t("Remove from list…"), t("Del"), &[Key::Delete], Act::AskDelete(m));
    }
}

/// The user's custom lists, each ticked when the title is in it. Ticking one
/// keeps the menu open, so a title can go into several at once.
fn custom_lists(app: &mut App, ui: &mut Ui, item: &Item) {
    let names = app.list_names();
    let label = app.lists_label();
    ui.menu_button(label, |ui| {
        ui.set_min_width(180.0);
        let has = |n: &str| {
            item.entry
                .as_ref()
                .is_some_and(|e| e.lists().iter().any(|x| x.to_lowercase() == n.to_lowercase()))
        };
        for n in names {
            let mut on = has(&n);
            if ui.checkbox(&mut on, n.as_str()).clicked() {
                app.act(Act::ToggleList(item.media.clone(), n));
            }
        }
        ui.separator();
        if ui.button(t("New list…")).clicked() {
            app.act(Act::Go(crate::app::Tab::Lists));
            app.own_lists.naming = Some(crate::app::Naming { from: None, text: String::new() });
            ui.close();
        }
    });
}

/// A round icon button at a fixed place. Returns (clicked, hovered).
fn spot(
    ui: &Ui,
    p: &theme::Palette,
    id: egui::Id,
    c: egui::Pos2,
    icon: &str,
    label: &str,
    title: &str,
) -> (bool, bool) {
    let rect = Rect::from_center_size(c, vec2(30.0, 30.0));
    let b = ui.interact(rect, id.with(icon), Sense::click());
    widgets::label_a11y(&b, Role::Button, &format!("{label}: {title}"));
    if b.hovered() || b.has_focus() {
        ui.painter().circle_filled(c, 14.5, theme::blend(p.tint_soft(), p.tint, 0.2));
    }
    ui.painter().text(c, Align2::CENTER_CENTER, icon, theme::icon(16.0), p.tint);
    let b = b.on_hover_text(label).on_hover_cursor(CursorIcon::PointingHand);
    (b.clicked(), b.hovered())
}

/// A filled button with text at a fixed place, as wide as its text.
#[allow(clippy::too_many_arguments)]
fn solid(
    ui: &Ui,
    p: &theme::Palette,
    id: egui::Id,
    at: egui::Pos2,
    max: f32,
    icon: &str,
    text: &str,
    name: &str,
    strong: bool,
) -> (bool, bool, Rect) {
    let fg = if strong { WHITE } else { p.tint };
    let g = widgets::galley(ui, text, theme::semibold(12.5), fg, (max - 40.0).max(1.0), 1);
    let rect = Rect::from_min_size(at, vec2((g.size().x + 38.0).min(max), 30.0));
    let b = ui.interact(rect, id.with("solid"), Sense::click());
    widgets::label_a11y(&b, Role::Button, name);
    let base = if strong { p.fill } else { p.tint_soft() };
    let bg = if b.hovered() {
        theme::blend(base, if strong { Color32::BLACK } else { p.text }, 0.12)
    } else {
        base
    };
    ui.painter().rect_filled(rect, p.round(8), bg);
    if b.has_focus() {
        let s = Stroke::new(2.0, p.text);
        ui.painter().rect_stroke(rect, p.round(8), s, StrokeKind::Outside);
    }
    let c = pos2(rect.left() + 17.0, rect.center().y);
    ui.painter().text(c, Align2::CENTER_CENTER, icon, theme::icon(15.0), fg);
    ui.painter().galley(pos2(rect.left() + 28.0, rect.center().y - g.size().y / 2.0), g, fg);
    let b = b.on_hover_cursor(CursorIcon::PointingHand);
    (b.clicked(), b.hovered(), rect)
}

/// Background, border and cover that cards share.
fn card_base(app: &mut App, ui: &Ui, rect: Rect, shown: Rect, r: &Response, m: &Media, cover: f32) -> Rect {
    let p = app.p;
    let round = p.round(12);
    let open = super::is_open(app, m.media_ref());
    let fill = if open {
        theme::blend(p.card, p.tint, 0.14)
    } else if r.hovered() || ui.rect_contains_pointer(rect) {
        p.hover
    } else {
        p.card
    };
    let pt = ui.painter_at(rect);
    pt.rect_filled(shown, round, fill);
    let pic = Rect::from_min_size(shown.min, vec2(cover, shown.height()));
    let corner = CornerRadius { nw: p.rad(12), sw: p.rad(12), ne: p.rad(0), se: p.rad(0) };
    app.tex.paint_rounded(ui, &p, &app.bg, m.cover.as_deref(), pic, corner);
    if open || r.has_focus() {
        let s = Stroke::new(2.0, p.tint);
        ui.painter().rect_stroke(shown.shrink(1.0), round, s, StrokeKind::Inside);
    }
    pic
}

// Shelves and the layout switch

/// A small poster with a caption, for horizontal shelves.
pub fn shelf_tile(app: &mut App, ui: &mut Ui, m: &Rc<Media>, caption: &str) {
    let p = app.p;
    let (rect, r) = ui.allocate_exact_size(vec2(104.0, 206.0), Sense::click());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let title = m.display_title(app.s.title_language).to_owned();
    widgets::label_a11y(&r, Role::Button, &format!("{caption} {title}"));
    let poster = Rect::from_min_size(rect.min, vec2(104.0, 148.0));
    app.tex.paint(ui, &p, &app.bg, m.cover.as_deref(), poster, 8);
    if r.has_focus() {
        ui.painter().rect_stroke(poster, p.rad(8), Stroke::new(2.0, p.tint), StrokeKind::Inside);
    }
    let entry = app.entry(m);
    if let Some(e) = &entry {
        let c = status_fill(app, e.status);
        let at = poster.right_top() + vec2(-13.0, 13.0);
        ui.painter().circle_filled(at, 10.0, c);
        let icon = format::status_icon(e.status);
        ui.painter().text(at, Align2::CENTER_CENTER, icon, theme::icon_fill(12.0), WHITE);
    }
    let mut y = poster.bottom() + 4.0;
    if !caption.is_empty() {
        y += paint_text(ui, pos2(rect.left(), y), caption, theme::semibold(10.5), p.tint, 104.0, 1).y;
    }
    paint_text(ui, pos2(rect.left(), y), &title, theme::regular(12.0), p.text, 104.0, 2);
    let item = Item { media: m.clone(), entry, rank: None };
    finish(app, &r, &item, false);
}

/// Cards, posters or table, as one control.
pub fn layout_switch(ui: &mut Ui, p: &theme::Palette, value: &mut ListLayout) {
    let (bar, base) = ui.allocate_exact_size(vec2(34.0 * 3.0 + 4.0, 32.0), Sense::hover());
    ui.painter().rect_filled(bar, p.round(9), p.raised);
    for (i, l) in ListLayout::ALL.into_iter().enumerate() {
        let (icon, label) = match l {
            ListLayout::Cards => (icons::CARDS, t("Cards")),
            ListLayout::Posters => (icons::SQUARES_FOUR, t("Posters")),
            ListLayout::Table => (icons::TABLE, t("Table")),
        };
        let rect = Rect::from_min_size(bar.min + vec2(2.0 + 34.0 * i as f32, 2.0), vec2(34.0, 28.0));
        let r = ui.interact(rect, base.id.with(i), Sense::click());
        let on = *value == l;
        r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, label));
        if on {
            let fill = if p.dark { theme::blend(p.raised, p.text, 0.2) } else { p.card };
            ui.painter().rect_filled(rect, p.round(7), fill);
        }
        if r.has_focus() {
            ui.painter().rect_stroke(rect, p.rad(7), Stroke::new(2.0, p.tint), StrokeKind::Inside);
        }
        let color = if on { p.tint } else { p.dim };
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, icon, theme::icon(17.0), color);
        if r.on_hover_text(label).on_hover_cursor(CursorIcon::PointingHand).clicked() {
            *value = l;
        }
    }
}

/// Lays out a right-aligned group, first item outermost.
pub fn trailing(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.add_space(BAR - 8.0);
        add(ui);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_always_fill_the_width() {
        for avail in (200..4000).step_by(7) {
            let avail = avail as f32;
            let (n, w) = columns(avail, 330.0, GAP);
            assert!((w * n as f32 + GAP * (n as f32 - 1.0) - avail).abs() < 0.1);
            assert!(n == 1 || w >= 330.0);
        }
    }

    #[test]
    fn table_never_exceeds_its_width_and_keeps_the_essentials() {
        for style in [Style::Mine { show_status: true }, Style::Mine { show_status: false }, Style::Browse] {
            for kind in MediaKind::ALL {
                for avail in (280..3000).step_by(13) {
                    let avail = avail as f32;
                    let cols = table_columns(avail, style, kind, true);
                    let total: f32 = cols.iter().map(|c| c.1).sum();
                    assert!(total <= avail, "{style:?} {avail}: {total}", style = cols);
                    assert!(cols.iter().any(|c| c.0 == Col::Title && c.1 >= 60.0));
                    assert!(cols.iter().any(|c| c.0 == Col::Actions));
                }
            }
        }
    }

    #[test]
    fn wider_tables_only_gain_columns() {
        let style = Style::Mine { show_status: true };
        let mut last = 0;
        for avail in 280..2500 {
            let n = table_columns(avail as f32, style, MediaKind::Anime, false).len();
            assert!(n >= last);
            last = n;
        }
        assert_eq!(last, 11);
    }

    #[test]
    fn behind_counts_released_episodes_only() {
        let mut e = ListEntry { status: ListStatus::Current, progress: 7, ..ListEntry::default() };
        assert_eq!(behind(&e), None);
        e.media.next_airing = Some(kuro_core::Airing { episode: 10, at: 0 });
        assert_eq!(behind(&e), Some(2));
        e.progress = 9;
        assert_eq!(behind(&e), None);
    }
}
