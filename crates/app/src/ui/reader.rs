//! The local comic reader: one page at a time, fitted to the window.

use eframe::egui::{self, Color32, CursorIcon, Key, Rect, RichText, Role, Sense, Ui, pos2, vec2};

use super::rows;
use crate::app::{Act, App, ReaderSlot};
use crate::i18n::t;
use crate::{icons, theme, widgets};

pub fn show(app: &mut App, ui: &mut Ui) {
    let p = app.p;
    let Some(view) = &app.reader else { return };
    let (title, page, total) = (view.book.title(), view.page, view.book.pages.len());
    keys(app, ui);
    ui.horizontal(|ui| {
        ui.set_min_height(36.0);
        if widgets::icon_button(ui, &p, icons::CARET_LEFT, t("Close")).clicked() {
            app.act(Act::Back);
        }
        rows::trailing(ui, |ui| {
            if widgets::icon_button(ui, &p, icons::CARET_RIGHT, t("Next page")).clicked() {
                app.act(Act::ReaderMove(1));
            }
            ui.label(
                RichText::new(format!("{} / {total}", page + 1)).font(theme::semibold(13.5)).color(p.text),
            );
            if widgets::icon_button(ui, &p, icons::CARET_LEFT, t("Previous page")).clicked() {
                app.act(Act::ReaderMove(-1));
            }
            if widgets::icon_button(ui, &p, icons::BOOK_OPEN, t("Open a comic…")).clicked() {
                app.act(Act::OpenReader);
            }
            ui.add(egui::Label::new(RichText::new(&title).font(theme::bold(18.0)).color(p.text)).truncate());
        });
    });
    ui.add_space(4.0);
    let area = ui.available_rect_before_wrap();
    let (rect, r) = ui.allocate_exact_size(area.size(), Sense::click());
    widgets::label_a11y(&r, Role::Image, &title);
    let Some(view) = &app.reader else { return };
    match view.slots.get(&page) {
        Some(ReaderSlot::Ready(tex)) => {
            let fit = fitted(tex.resolution_vec2(), rect);
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().image(tex.id(), fit, uv, Color32::WHITE);
        }
        Some(ReaderSlot::Failed) => {
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                widgets::empty(ui, &p, icons::BOOK_OPEN, t("This page could not be read."));
            });
        }
        _ => {
            let spinner = Rect::from_center_size(rect.center(), vec2(28.0, 28.0));
            ui.put(spinner, egui::Spinner::new());
        }
    }
    if let Some(at) = r.hover_pos() {
        let back = at.x < rect.center().x;
        let edge = if back { page == 0 } else { page + 1 >= total };
        ui.ctx().set_cursor_icon(if edge { CursorIcon::Default } else { CursorIcon::PointingHand });
    }
    if r.clicked()
        && let Some(at) = r.interact_pointer_pos()
    {
        app.act(Act::ReaderMove(if at.x < rect.center().x { -1 } else { 1 }));
    }
}

/// The largest size with the page's proportions that fits in `rect`, in its middle.
fn fitted(page: egui::Vec2, rect: Rect) -> Rect {
    if page.x <= 0.0 || page.y <= 0.0 || rect.width() <= 0.0 || rect.height() <= 0.0 {
        return Rect::from_center_size(rect.center(), vec2(0.0, 0.0));
    }
    let scale = (rect.width() / page.x).min(rect.height() / page.y);
    Rect::from_center_size(rect.center(), page * scale)
}

fn keys(app: &mut App, ui: &Ui) {
    let ctx = ui.ctx();
    if ctx.egui_wants_keyboard_input() {
        return;
    }
    let pressed = |k: Key| ctx.input(|i| i.key_pressed(k) && !i.modifiers.any());
    let last = app.reader.as_ref().map_or(0, |v| v.book.pages.len().saturating_sub(1));
    if pressed(Key::ArrowRight) || pressed(Key::PageDown) || pressed(Key::Space) {
        app.act(Act::ReaderMove(1));
    }
    if pressed(Key::ArrowLeft) || pressed(Key::PageUp) {
        app.act(Act::ReaderMove(-1));
    }
    if pressed(Key::Home) {
        app.act(Act::ReaderPage(0));
    }
    if pressed(Key::End) {
        app.act(Act::ReaderPage(last));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_fit_inside_the_window_keeping_their_shape() {
        let window = Rect::from_min_size(pos2(10.0, 10.0), vec2(400.0, 300.0));
        let tall = fitted(vec2(100.0, 400.0), window);
        assert_eq!(tall.height(), 300.0);
        assert_eq!(tall.width(), 75.0);
        assert_eq!(tall.center(), window.center());
        let wide = fitted(vec2(800.0, 100.0), window);
        assert_eq!(wide.width(), 400.0);
        assert!(fitted(vec2(0.0, 0.0), window).width() == 0.0);
    }
}
