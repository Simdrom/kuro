//! The local reading library ("My Reading"): the books the user has opened or added.
//!
//! The rows live in the store; this keeps a copy for the screen and what the
//! disk says about each file. Paths in the store are not trusted: a book is
//! only opened after checking it still is what it was.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use kuro_core::library::{self, Book, BookKind, NewBook, Status};

use super::*;
use crate::cbz;

/// Most books shown and checked; a store with more is not a library anyone reads.
const MAX_BOOKS: usize = 5_000;

#[derive(Default)]
pub struct Shelf {
    /// The most recently read first.
    pub books: Vec<Book>,
    /// What the disk said last; a book without an entry has not been checked yet.
    pub status: HashMap<i64, Status>,
    pub checking: bool,
    /// The books changed while a check was running; look again once it is done.
    pub recheck: bool,
}

impl Shelf {
    /// The book "continue reading" opens: the latest one that can be opened.
    pub fn latest(&self) -> Option<&Book> {
        self.books
            .iter()
            .find(|b| matches!(self.status.get(&b.id), None | Some(Status::Present | Status::Unknown)))
    }
}

/// A book as the library stores it, from what the reader opened.
pub fn new_book(book: &cbz::Book) -> Option<NewBook> {
    let path = book.path.clone();
    if !library::usable_path(&path) {
        return None;
    }
    let is_dir = path.is_dir();
    let (kind, title, size) = if is_dir {
        (BookKind::Folder, path.file_name()?.to_string_lossy().into_owned(), None)
    } else {
        (BookKind::Archive, book.title(), std::fs::metadata(&path).ok().map(|m| m.len()))
    };
    Some(NewBook { path, kind, title, pages: u32::try_from(book.pages.len()).ok()?, size })
}

/// Folders worth looking in for a book that is gone: where the books were and are.
fn search_dirs(books: &[Book]) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    for b in books {
        if let Some(parent) = b.path.parent()
            && !dirs.iter().any(|d| d == parent)
        {
            dirs.push(parent.to_owned());
        }
    }
    dirs.truncate(64);
    dirs
}

impl App {
    /// Reads the books from the store, keeping what is known about their files.
    pub fn shelf_load(&mut self) {
        match self.bg.store().books() {
            Ok(mut books) => {
                books.truncate(MAX_BOOKS);
                self.shelf.books = books;
            }
            Err(e) => tracing::warn!("library could not be read: {e}"),
        }
    }

    /// Reloads and checks the files on a thread of their own.
    pub fn shelf_refresh(&mut self) {
        self.shelf_load();
        if self.shelf.books.is_empty() {
            self.shelf.status.clear();
            return;
        }
        // One check at a time: a slow drive must not pile up threads each time the tab opens.
        if self.shelf.checking {
            self.shelf.recheck = true;
            return;
        }
        self.shelf.checking = true;
        let search = search_dirs(&self.shelf.books);
        self.bg.check_library(self.shelf.books.clone(), search);
    }

    pub(super) fn shelf_status(&mut self, report: Vec<(i64, Status)>) {
        self.shelf.checking = false;
        self.shelf.status = report.into_iter().collect();
        if std::mem::take(&mut self.shelf.recheck) {
            self.shelf_refresh();
        }
    }

    /// A book picked to be added, not opened.
    pub(super) fn book_added(&mut self, r: Result<cbz::Book, cbz::Error>) {
        match r {
            Ok(book) => {
                let Some(new) = new_book(&book) else {
                    return self.say_error(t("This file could not be opened as a comic."));
                };
                let added = self.bg.store().add_book(&new, now());
                match added {
                    Ok(_) => {
                        self.say(t("Added to the library"));
                        self.shelf_refresh();
                    }
                    Err(e) => tracing::warn!("book could not be added: {e}"),
                }
            }
            Err(e) => self.say_error(reader_error(&e)),
        }
    }

    pub fn book_remove(&mut self, id: i64) {
        if let Err(e) = self.bg.store().delete_book(id) {
            tracing::warn!("book could not be removed: {e}");
            return;
        }
        self.shelf.books.retain(|b| b.id != id);
        self.shelf.status.remove(&id);
        self.say(t("Removed from the library"));
    }

    /// Points a book at its new place, if that is the same kind of thing.
    pub fn book_move(&mut self, id: i64, path: &Path) {
        let Some(book) = self.shelf.books.iter().find(|b| b.id == id) else { return };
        let kind_ok = path.is_dir() == (book.kind == BookKind::Folder);
        if !library::usable_path(path) || !kind_ok {
            return self.say_error(t("That is not the same kind of book."));
        }
        if self.bg.store().move_book(id, path).is_err() {
            return self.say_error(t("The library already has a book there."));
        }
        self.shelf_refresh();
    }
}
