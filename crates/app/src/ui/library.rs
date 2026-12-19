//! "My Reading": the local books, the latest first, with what became of their files.

use eframe::egui::{self, RichText, Role, Ui};
use kuro_core::library::{Book, Status};

use super::rows;
use crate::app::{Act, App, LinkState, Tab};
use crate::i18n::{t, tf};
use crate::{icons, theme, widgets};

pub fn show(app: &mut App, ui: &mut Ui) {
    let p = app.p;
    ui.horizontal(|ui| {
        ui.set_min_height(36.0);
        rows::trailing(ui, |ui| {
            if widgets::button(ui, &p, icons::BOOKS, t("Add a folder"), false).clicked() {
                app.act(Act::LibraryAdd(true));
            }
            if widgets::button(ui, &p, icons::PLUS, t("Add a file"), true).clicked() {
                app.act(Act::LibraryAdd(false));
            }
            super::heading(ui, &p, super::tab_label(Tab::Library));
        });
    });
    ui.add_space(4.0);
    if app.shelf.books.is_empty() {
        widgets::empty(ui, &p, icons::BOOKS, t("Your library is empty"));
        ui.vertical_centered(|ui| {
            widgets::dim(ui, &p, t("Add a comic file or a folder of images to start reading."));
        });
        return;
    }
    if let Some(book) = app.shelf.latest() {
        let (path, title) = (book.path.clone(), book.title.clone());
        ui.horizontal(|ui| {
            if widgets::button(ui, &p, icons::PLAY, t("Continue reading"), true).clicked() {
                app.act(Act::OpenReaderFile(path));
            }
            ui.add(egui::Label::new(RichText::new(title).color(p.dim)).truncate());
        });
        ui.add_space(6.0);
    }
    if app.shelf.checking {
        widgets::dim(ui, &p, t("Checking files…"));
    }
    let items: Vec<(Book, Option<Status>)> =
        app.shelf.books.iter().map(|b| (b.clone(), app.shelf.status.get(&b.id).cloned())).collect();
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        for (book, status) in items {
            row(app, ui, &book, status);
            ui.add_space(6.0);
        }
    });
}

/// What is shown as the state of a book.
fn state(book: &Book, status: Option<&Status>) -> &'static str {
    match status {
        Some(Status::Missing) => t("Missing"),
        Some(Status::Moved(_)) => t("Moved"),
        Some(Status::Unknown) => t("Not checked"),
        _ if book.finished() => t("Finished"),
        _ if book.last_page == 0 => t("Not started"),
        _ => t("Reading"),
    }
}

fn row(app: &mut App, ui: &mut Ui, book: &Book, status: Option<Status>) {
    let p = app.p;
    let openable = matches!(status, None | Some(Status::Present | Status::Unknown));
    let progress = format!("{} / {}", book.last_page + 1, book.pages);
    let state = state(book, status.as_ref());
    widgets::card(ui, &p, |ui| {
        ui.horizontal(|ui| {
            ui.set_min_height(44.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let name = tf("Remove {} from the library", &[&book.title]);
                if widgets::icon_button(ui, &p, icons::TRASH, &name).clicked() {
                    app.act(Act::LibraryRemove(book.id));
                }
                if book.link.is_some() {
                    let name = tf("Remove the link of {}", &[&book.title]);
                    if widgets::icon_button(ui, &p, icons::X, &name).clicked() {
                        app.act(Act::LinkRemove(book.id));
                    }
                }
                if widgets::icon_button(ui, &p, icons::LINK, &tf("Link {} to My Manga", &[&book.title]))
                    .clicked()
                {
                    app.act(Act::LinkBook(book.id));
                }
                match &status {
                    Some(Status::Moved(to)) => {
                        if widgets::button(ui, &p, icons::PLAY, t("Use the new location"), false).clicked() {
                            app.act(Act::LibraryMove(book.id, to.clone()));
                        }
                    }
                    Some(Status::Missing)
                        if widgets::button(ui, &p, icons::MAGNIFYING_GLASS, t("Locate…"), false)
                            .clicked() =>
                    {
                        app.act(Act::LibraryLocate(book.id));
                    }
                    _ => {}
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.vertical(|ui| {
                        let title = RichText::new(&book.title).font(theme::semibold(15.0)).color(p.text);
                        let r = ui.add_enabled(openable, egui::Button::new(title).frame(false));
                        widgets::label_a11y(&r, Role::Button, &tf("Open book: {}", &[&book.title]));
                        if r.clicked() {
                            app.act(Act::OpenReaderFile(book.path.clone()));
                        }
                        widgets::dim(ui, &p, format!("{progress} · {state}"));
                        match app.link_state(book.link) {
                            LinkState::None => {}
                            LinkState::Entry(e) => {
                                let title = e.media.display_title(app.s.title_language);
                                widgets::dim(ui, &p, tf("Linked to {}", &[&title]));
                            }
                            LinkState::Broken => {
                                let text = t("Broken link: that title is not in your list");
                                ui.label(RichText::new(text).color(p.red).size(12.5));
                            }
                        }
                        if !openable {
                            let place = book.path.display().to_string();
                            ui.add(
                                egui::Label::new(RichText::new(place).color(p.faint).size(12.0)).truncate(),
                            );
                        }
                    });
                });
            });
        });
    });
}
