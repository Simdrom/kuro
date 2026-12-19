//! The local comic reader: one page at a time, fitted to the window.

use eframe::egui::{self, Color32, CursorIcon, Key, Rect, RichText, Role, Sense, Ui, pos2, vec2};
use kuro_core::library::Marker;
use kuro_core::settings::{ReadFit, ReadMode};

use crate::app::{Act, App, LinkState, ReaderPrefs as Prefs, ReaderSlot};
use crate::i18n::{t, tf};
use crate::widgets::{card, section, select_row, separator};
use crate::{icons, theme, widgets};

pub fn show(app: &mut App, ui: &mut Ui) {
    let Some(view) = &app.reader else { return };
    let (title, page, total, prefs) = (view.book.title(), view.page, view.book.pages.len(), view.prefs);
    let rtl = prefs.mode == ReadMode::PagedRtl;
    keys(app, ui);
    toolbar(app, ui, &title, page, total, prefs, rtl);
    ui.add_space(4.0);
    link_bar(app, ui);
    let rect = ui.available_rect_before_wrap();
    if ui.rect_contains_pointer(rect) {
        let z = ui.input(|i| i.zoom_delta());
        if (z - 1.0).abs() > 0.001 {
            app.act(Act::ReaderZoom(z));
        }
    }
    if prefs.mode == ReadMode::Continuous {
        continuous(app, ui, rect, &title);
    } else {
        paged(app, ui, rect, &title, rtl);
    }
}

/// The bar above the page. Everything is created from left to right, so the
/// Tab key goes the way the eye does: Close, the view options, zoom, then the pages.
fn toolbar(app: &mut App, ui: &mut Ui, title: &str, page: usize, total: usize, prefs: Prefs, rtl: bool) {
    let p = app.p;
    // How wide the controls were last frame: the title takes what is left.
    let width_id = egui::Id::unique("reader-controls-width");
    ui.horizontal(|ui| {
        ui.set_min_height(36.0);
        if widgets::icon_button(ui, &p, icons::CARET_LEFT, t("Close")).clicked() {
            app.act(Act::Back);
        }
        let known = ui.data(|d| d.get_temp::<f32>(width_id)).unwrap_or(0.0);
        let room = (ui.available_width() - known - ui.spacing().item_spacing.x * 2.0 - 12.0).max(40.0);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        ui.allocate_ui_with_layout(vec2(room, 36.0), layout, |ui| {
            ui.add(egui::Label::new(RichText::new(title).font(theme::bold(18.0)).color(p.text)).truncate());
        });
        let used = ui.horizontal(|ui| controls(app, ui, page, total, prefs, rtl)).response.rect.width();
        if (used - known).abs() > 0.5 {
            ui.data_mut(|d| d.insert_temp(width_id, used));
            ui.ctx().request_repaint();
        }
    });
}

fn controls(app: &mut App, ui: &mut Ui, page: usize, total: usize, prefs: Prefs, rtl: bool) {
    let p = app.p;
    let mut mode = prefs.mode;
    let all = &ReadMode::ALL;
    if widgets::select(ui, "reader-mode", t("Reading mode"), &mut mode, all, |v| mode_name(v).into()) {
        app.act(Act::ReaderMode(mode));
    }
    let mut fit = prefs.fit;
    if widgets::select(ui, "reader-fit", t("Page fit"), &mut fit, &ReadFit::ALL, |v| fit_name(v).into()) {
        app.act(Act::ReaderFit(fit));
    }
    if widgets::icon_button(ui, &p, icons::MINUS, t("Zoom out")).clicked() {
        app.act(Act::ReaderZoom(1.0 / ZOOM_STEP));
    }
    let pct = format!("{} %", (prefs.zoom * 100.0).round());
    let reset =
        ui.add(egui::Button::new(RichText::new(&pct).font(theme::semibold(12.5)).color(p.dim)).frame(false));
    widgets::label_a11y(&reset, Role::Button, &tf("Reset zoom ({})", &[&pct]));
    widgets::focus_ring(ui, &p, &reset, 6);
    if reset.on_hover_text(t("Reset zoom")).clicked() {
        app.act(Act::ReaderZoom(0.0));
    }
    if widgets::icon_button(ui, &p, icons::PLUS, t("Zoom in")).clicked() {
        app.act(Act::ReaderZoom(ZOOM_STEP));
    }
    if widgets::icon_button(ui, &p, icons::BOOK_OPEN, t("Open a comic…")).clicked() {
        app.act(Act::OpenReader);
    }
    // The arrows point where the page goes: right to left turns to the left.
    let (right, left) = if rtl { (-1, 1) } else { (1, -1) };
    let name = |d: isize| if d > 0 { t("Next page") } else { t("Previous page") };
    if widgets::icon_button(ui, &p, icons::CARET_LEFT, name(left)).clicked() {
        app.act(Act::ReaderMove(left));
    }
    let count =
        ui.label(RichText::new(format!("{} / {total}", page + 1)).font(theme::semibold(13.5)).color(p.text));
    count.widget_info(|| {
        egui::WidgetInfo::labeled(Role::Label, true, tf("Page {} of {}", &[&(page + 1), &total]))
    });
    if widgets::icon_button(ui, &p, icons::CARET_RIGHT, name(right)).clicked() {
        app.act(Act::ReaderMove(right));
    }
}

/// Where the book is linked, and the question of marking the chapter read.
fn link_bar(app: &mut App, ui: &mut Ui) {
    let p = app.p;
    let Some(view) = &app.reader else { return };
    let (Some(book), link, prompt) = (view.book_id, view.link, view.prompt.clone()) else { return };
    let lang = app.s.title_language;
    let state = app.link_state(link);
    let name =
        |app: &App, r| app.link_entry(r).map(|e| e.media.display_title(lang).to_owned()).unwrap_or_default();
    if let Some(m) = prompt {
        let what = name(app, m.entry);
        let text = match m.marker {
            Marker::Chapter(n) => tf("Mark chapter {} of {} as read?", &[&n, &what]),
            Marker::Volume(n) => tf("Mark volume {} of {} as read?", &[&n, &what]),
        };
        widgets::card(ui, &p, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(text).color(p.text));
                if widgets::button(ui, &p, icons::CHECK, t("Mark as read"), true).clicked() {
                    app.act(Act::MarkAnswer(true));
                }
                if widgets::button(ui, &p, "", t("Not now"), false).clicked() {
                    app.act(Act::MarkAnswer(false));
                }
            });
        });
        ui.add_space(4.0);
    }
    ui.horizontal(|ui| {
        match state {
            LinkState::None => {}
            LinkState::Entry(e) => {
                let title = e.media.display_title(lang);
                widgets::dim(ui, &p, tf("Linked to {}", &[&title]));
            }
            LinkState::Broken => {
                ui.label(RichText::new(t("Broken link: that title is not in your list")).color(p.red));
            }
        }
        let label = if link.is_some() { t("Change link") } else { t("Link to My Manga…") };
        if widgets::button(ui, &p, icons::LINK, label, false).clicked() {
            app.act(Act::LinkBook(book));
        }
        if link.is_some() && widgets::button(ui, &p, icons::X, t("Remove link"), false).clicked() {
            app.act(Act::LinkRemove(book));
        }
    });
    ui.add_space(4.0);
}

/// The names of the modes and fits, as shown in the reader and in Settings.
pub fn mode_name(v: ReadMode) -> &'static str {
    match v {
        ReadMode::Paged => t("Left to right"),
        ReadMode::PagedRtl => t("Right to left"),
        ReadMode::Continuous => t("Continuous"),
    }
}

pub fn fit_name(v: ReadFit) -> &'static str {
    match v {
        ReadFit::Window => t("Fit to window"),
        ReadFit::Width => t("Fit to width"),
        ReadFit::Height => t("Fit to height"),
        ReadFit::Actual => t("Actual size"),
    }
}

/// Defaults for the comics opened from now on.
pub fn settings(app: &mut App, ui: &mut Ui) {
    let p = app.p;
    let s = &mut app.s;
    section(ui, &p, t("Local comics"));
    card(ui, &p, |ui| {
        let label = t("Default reading mode");
        select_row(ui, &p, icons::BOOK_OPEN, label, &mut s.reader_mode, &ReadMode::ALL, |v| {
            mode_name(v).into()
        });
        separator(ui, &p);
        let label = t("Default page fit");
        select_row(ui, &p, icons::ARROWS_OUT_SIMPLE, label, &mut s.reader_fit, &ReadFit::ALL, |v| {
            fit_name(v).into()
        });
        separator(ui, &p);
        let label = t("Remember the view of each book");
        widgets::toggle_row(ui, &p, icons::ARROWS_OUT_SIMPLE, label, &mut s.reader_remember);
        separator(ui, &p);
        let label = t("Mark chapters as read on the last page");
        widgets::toggle_row(ui, &p, icons::CHECK, label, &mut s.reader_auto_mark);
    });
    section(ui, &p, t("Reader keys"));
    card(ui, &p, |ui| {
        let keys = [
            ("← →", t("Turn the page")),
            ("Space  PgUp  PgDn", t("Turn or scroll the page")),
            ("Home  End", t("First or last page")),
            ("+  -  0", t("Zoom in, out or reset")),
            ("Esc", t("Back")),
        ];
        for (i, (k, v)) in keys.into_iter().enumerate() {
            if i > 0 {
                separator(ui, &p);
            }
            widgets::fact(ui, &p, v, k);
        }
    });
    widgets::note(
        ui,
        &p,
        t("Tab reaches the page; with it focused, the arrow keys turn pages. Pressing Esc goes back."),
    );
    section(ui, &p, t("Library"));
    card(ui, &p, |ui| {
        widgets::fact(ui, &p, t("Books in your library"), &app.shelf.books.len().to_string());
        separator(ui, &p);
        if widgets::nav_row(ui, &p, icons::BOOKS, p.tint, t("Open My Reading"), "", false).clicked() {
            app.act(Act::Go(crate::app::Tab::Library));
        }
    });
}

/// One page, as large as the fit says, scrolling when it is larger than the window.
fn paged(app: &mut App, ui: &mut Ui, rect: Rect, title: &str, rtl: bool) {
    let p = app.p;
    let ppp = ui.ctx().pixels_per_point();
    let Some(view) = &app.reader else { return };
    let (page, total, prefs) = (view.page, view.book.pages.len(), view.prefs);
    let slot = view.slots.get(&page);
    let native = match slot {
        Some(ReaderSlot::Ready(tex)) => Some(tex.resolution_vec2() / ppp),
        _ => None,
    };
    let out = ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        egui::ScrollArea::both().id_salt(("reader-page", page)).auto_shrink([false, false]).show(ui, |ui| {
            let avail = ui.available_size_before_wrap();
            let shown = native.map_or(avail, |n| page_size(n, prefs.fit, prefs.zoom, avail));
            let size = vec2(shown.x.max(avail.x), shown.y.max(avail.y));
            let (content, r) = ui.allocate_exact_size(size, Sense::click());
            surface(ui, &r, title, page, total);
            let at = Rect::from_center_size(content.center(), shown);
            match slot {
                Some(ReaderSlot::Ready(tex)) => {
                    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                    ui.painter().image(tex.id(), at, uv, Color32::WHITE);
                }
                Some(ReaderSlot::Failed) => {
                    ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
                        widgets::empty(ui, &p, icons::BOOK_OPEN, t("This page could not be read."));
                    });
                }
                _ => {
                    ui.put(Rect::from_center_size(content.center(), vec2(28.0, 28.0)), egui::Spinner::new());
                }
            }
            r
        })
    });
    let r = out.inner.inner;
    surface_ring(ui, &p, &r, rect);
    let step = |at: egui::Pos2| {
        let left = at.x < rect.center().x;
        // To the left is back, unless the book reads to the left.
        if left == rtl { 1 } else { -1 }
    };
    if let Some(at) = r.hover_pos() {
        let d = step(at);
        let edge = if d < 0 { page == 0 } else { page + 1 >= total };
        ui.ctx().set_cursor_icon(if edge { CursorIcon::Default } else { CursorIcon::PointingHand });
    }
    if r.clicked()
        && let Some(at) = r.interact_pointer_pos()
    {
        app.act(Act::ReaderMove(step(at)));
    }
}

/// Vertical gap between pages in continuous mode.
const GAP: f32 = 8.0;
/// What a page not seen yet is taken to measure (pixels).
const UNSEEN: egui::Vec2 = vec2(1000.0, 1400.0);
const ZOOM_STEP: f32 = 1.25;

/// The size a page of `native` points is drawn at inside `view`.
pub fn page_size(native: egui::Vec2, fit: ReadFit, zoom: f32, view: egui::Vec2) -> egui::Vec2 {
    if native.x <= 0.0 || native.y <= 0.0 || view.x <= 0.0 || view.y <= 0.0 {
        return vec2(0.0, 0.0);
    }
    let scale = match fit {
        ReadFit::Window => (view.x / native.x).min(view.y / native.y),
        ReadFit::Width => view.x / native.x,
        ReadFit::Height => view.y / native.y,
        ReadFit::Actual => 1.0,
    };
    let size = native * scale * zoom;
    if !size.x.is_finite() || !size.y.is_finite() {
        return vec2(0.0, 0.0);
    }
    // A sliver of a page fitted to the width would be miles tall: keep it a size
    // the scroll can place without losing precision.
    let over = size.x.max(size.y) / MAX_SHOWN;
    if over > 1.0 { size / over } else { size }
}

/// Longest side a page is drawn at, in points.
pub const MAX_SHOWN: f32 = 30_000.0;

/// Where each page starts in a vertical scroll, and where the last one ends.
fn tops(n: usize, size: impl Fn(usize) -> egui::Vec2) -> Vec<f32> {
    let mut tops = Vec::with_capacity(n + 1);
    let mut y = 0.0;
    for i in 0..n {
        tops.push(y);
        y += size(i).y + GAP;
    }
    tops.push((y - GAP).max(0.0));
    tops
}

/// The page that `y` falls in or just above.
fn page_at(tops: &[f32], y: f32) -> usize {
    let n = tops.len().saturating_sub(1);
    tops[..n].partition_point(|&t| t <= y).saturating_sub(1)
}

/// All the pages in one scroll. Only the ones in view are drawn.
fn continuous(app: &mut App, ui: &mut Ui, rect: Rect, title: &str) {
    let p = app.p;
    let ppp = ui.ctx().pixels_per_point();
    let r = ui.allocate_rect(rect, Sense::click_and_drag());
    let (page, total) = app.reader.as_ref().map_or((0, 0), |v| (v.page, v.book.pages.len()));
    surface(ui, &r, title, page, total);
    let Some(view) = app.reader.as_mut() else { return };
    let n = view.book.pages.len();
    if n == 0 {
        return;
    }
    let prefs = view.prefs;
    let fallback = if view.sizes.is_empty() {
        UNSEEN
    } else {
        view.sizes.values().fold(vec2(0.0, 0.0), |a, b| a + *b) / view.sizes.len() as f32
    };
    let disp = |i: usize| {
        let native = view.sizes.get(&i).copied().unwrap_or(fallback) / ppp;
        page_size(native, prefs.fit, prefs.zoom, rect.size())
    };
    let tops = tops(n, disp);
    let height = |i: usize| (tops[i + 1] - tops[i] - GAP).max(0.0);
    let max_scroll = if let Some(&last) = tops.last() { (last - rect.height()).max(0.0) } else { 0.0 };
    // The scroll position follows the anchor, so a page changing size above does not move the view.
    let (a, frac) = (view.anchor.0.min(n - 1), view.anchor.1);
    let mut y = tops[a] + frac * height(a);
    if r.hovered() {
        let d = ui.input(|i| i.smooth_scroll_delta);
        y -= d.y;
        view.pan += d.x;
    }
    let drag = r.drag_delta();
    y -= drag.y;
    view.pan += drag.x;
    let view_h = rect.height();
    let lines = ui.input(|i| {
        let down = |k: Key| i.key_pressed(k) && !i.modifiers.any();
        let mut dy = 0.0;
        if down(Key::ArrowDown) {
            dy += 60.0;
        }
        if down(Key::ArrowUp) {
            dy -= 60.0;
        }
        if down(Key::PageDown) || down(Key::Space) {
            dy += view_h * 0.9;
        }
        if down(Key::PageUp) {
            dy -= view_h * 0.9;
        }
        dy
    });
    if keys_ok(ui.ctx()) {
        y += lines;
    }
    y = y.clamp(0.0, max_scroll);
    let widest = (0..n).map(|i| disp(i).x).fold(0.0, f32::max);
    let limit = ((widest - rect.width()) / 2.0).max(0.0);
    view.pan = view.pan.clamp(-limit, limit);
    let first = page_at(&tops, y);
    let last = page_at(&tops, y + view_h).max(first);
    let h = height(first);
    view.anchor = (first, if h > 0.0 { ((y - tops[first]) / h).clamp(0.0, 1.0) } else { 0.0 });
    view.page = if y >= max_scroll - 1.0 && max_scroll > 0.0 { n - 1 } else { first };
    let seen = view.visible;
    view.visible = (first, last);
    let painter = ui.painter().with_clip_rect(rect);
    for (i, top) in tops.iter().enumerate().take(last + 1).skip(first) {
        let d = disp(i);
        let at = Rect::from_min_size(pos2(rect.center().x - d.x / 2.0 + view.pan, rect.top() + top - y), d);
        match view.slots.get(&i) {
            Some(ReaderSlot::Ready(tex)) => {
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                painter.image(tex.id(), at, uv, Color32::WHITE);
            }
            slot => {
                painter.rect_filled(at, 0.0, p.raised);
                let shown = at.intersect(rect);
                if shown.width() > 0.0 && shown.height() > 0.0 {
                    if matches!(slot, Some(ReaderSlot::Failed)) {
                        ui.scope_builder(egui::UiBuilder::new().max_rect(shown), |ui| {
                            widgets::empty(ui, &p, icons::BOOK_OPEN, t("This page could not be read."));
                        });
                    } else {
                        ui.put(
                            Rect::from_center_size(shown.center(), vec2(28.0, 28.0)),
                            egui::Spinner::new(),
                        );
                    }
                }
            }
        }
    }
    surface_ring(ui, &p, &r, rect);
    if seen != (first, last) {
        app.reader_pages();
    }
}

/// The page is one stop of the Tab key. With it focused, the arrows turn pages
/// instead of moving the focus to the next control.
fn surface(ui: &Ui, r: &egui::Response, title: &str, page: usize, total: usize) {
    let name = format!("{title}, {}", tf("Page {} of {}", &[&(page + 1), &total]));
    widgets::label_a11y(r, Role::Image, &name);
    let ctx = ui.ctx();
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("reader-surface"), r.id));
    if r.has_focus() {
        let filter =
            egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() };
        ctx.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
    }
}

/// The ring around the page while it has the keyboard focus.
fn surface_ring(ui: &Ui, p: &theme::Palette, r: &egui::Response, rect: Rect) {
    if r.has_focus() {
        let ring = rect.shrink(1.0);
        ui.painter().rect_stroke(ring, 0.0, egui::Stroke::new(2.0, p.tint), egui::StrokeKind::Inside);
    }
}

/// Whether the reader's own keys apply: nothing is being typed, and the focus is
/// nowhere or on the page, not on a button that wants Space or an arrow itself.
fn keys_ok(ctx: &egui::Context) -> bool {
    if ctx.text_edit_focused() {
        return false;
    }
    let surface = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::unique("reader-surface")));
    ctx.memory(|m| m.focused()).is_none_or(|f| Some(f) == surface)
}

fn keys(app: &mut App, ui: &Ui) {
    let ctx = ui.ctx();
    if !keys_ok(ctx) {
        return;
    }
    let pressed = |k: Key| ctx.input(|i| i.key_pressed(k) && !i.modifiers.any());
    let Some(view) = &app.reader else { return };
    let last = view.book.pages.len().saturating_sub(1);
    let mode = view.prefs.mode;
    // Where the arrows go: right to left reads towards the left.
    let (right, left) = if mode == ReadMode::PagedRtl { (-1, 1) } else { (1, -1) };
    if pressed(Key::ArrowRight) {
        app.act(Act::ReaderMove(right));
    }
    if pressed(Key::ArrowLeft) {
        app.act(Act::ReaderMove(left));
    }
    // In continuous mode these scroll instead.
    if mode != ReadMode::Continuous {
        if pressed(Key::PageDown) || pressed(Key::Space) {
            app.act(Act::ReaderMove(1));
        }
        if pressed(Key::PageUp) {
            app.act(Act::ReaderMove(-1));
        }
    }
    if pressed(Key::Home) {
        app.act(Act::ReaderPage(0));
    }
    if pressed(Key::End) {
        app.act(Act::ReaderPage(last));
    }
    if pressed(Key::Plus) || pressed(Key::Equals) {
        app.act(Act::ReaderZoom(ZOOM_STEP));
    }
    if pressed(Key::Minus) {
        app.act(Act::ReaderZoom(1.0 / ZOOM_STEP));
    }
    if pressed(Key::Num0) {
        app.act(Act::ReaderZoom(0.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: egui::Vec2 = vec2(400.0, 300.0);

    #[test]
    fn each_fit_sizes_the_page_its_own_way() {
        let tall = vec2(100.0, 400.0);
        assert_eq!(page_size(tall, ReadFit::Window, 1.0, WINDOW), vec2(75.0, 300.0));
        assert_eq!(page_size(tall, ReadFit::Width, 1.0, WINDOW), vec2(400.0, 1600.0));
        assert_eq!(page_size(tall, ReadFit::Height, 1.0, WINDOW), vec2(75.0, 300.0));
        assert_eq!(page_size(tall, ReadFit::Actual, 1.0, WINDOW), tall);
        let wide = vec2(800.0, 100.0);
        assert_eq!(page_size(wide, ReadFit::Window, 1.0, WINDOW), vec2(400.0, 50.0));
        assert_eq!(page_size(wide, ReadFit::Height, 1.0, WINDOW), vec2(2400.0, 300.0));
    }

    #[test]
    fn zoom_scales_the_fitted_size_and_empty_pages_have_none() {
        let tall = vec2(100.0, 400.0);
        assert_eq!(page_size(tall, ReadFit::Window, 2.0, WINDOW), vec2(150.0, 600.0));
        assert_eq!(page_size(tall, ReadFit::Actual, 0.5, WINDOW), vec2(50.0, 200.0));
        assert_eq!(page_size(vec2(0.0, 0.0), ReadFit::Window, 1.0, WINDOW), vec2(0.0, 0.0));
        assert_eq!(page_size(tall, ReadFit::Window, 1.0, vec2(0.0, 0.0)), vec2(0.0, 0.0));
    }

    #[test]
    fn continuous_layout_stacks_pages_with_a_gap() {
        let t = tops(3, |i| vec2(10.0, 100.0 * (i + 1) as f32));
        assert_eq!(t, vec![0.0, 108.0, 316.0, 616.0]);
        assert_eq!(page_at(&t, 0.0), 0);
        assert_eq!(page_at(&t, 107.0), 0);
        assert_eq!(page_at(&t, 108.0), 1);
        assert_eq!(page_at(&t, 400.0), 2);
        assert_eq!(page_at(&t, 99_999.0), 2);
        assert_eq!(page_at(&tops(1, |_| vec2(1.0, 5.0)), 3.0), 0);
    }

    #[test]
    fn reading_names_are_translated() {
        for m in ReadMode::ALL {
            assert!(!mode_name(m).is_empty());
        }
        for f in ReadFit::ALL {
            assert!(!fit_name(f).is_empty());
        }
    }
}
