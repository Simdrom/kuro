//! The local comic reader: one open book, paged.
//!
//! Only the page being read and its neighbours are kept. Reading modes
//! (continuous, right to left) and progress can build on [`ReaderView`].

use std::collections::HashMap;
use std::path::PathBuf;

use eframe::egui::{self, TextureHandle, TextureOptions};

use super::*;
use crate::cbz::{self, Book};

/// Pages kept on each side of the current one.
const NEIGHBOURS: usize = 1;

pub enum Slot {
    Loading,
    Ready(TextureHandle),
    Failed,
}

pub struct ReaderView {
    pub book: Book,
    /// Index in `book.pages`.
    pub page: usize,
    pub slots: HashMap<usize, Slot>,
    /// Tells apart the pages of an earlier book that arrive late.
    id: u64,
}

impl ReaderView {
    pub fn new(book: Book, id: u64) -> Self {
        Self { book, page: 0, slots: HashMap::new(), id }
    }

    /// Moves by `delta` pages, stopping at the first and the last.
    pub fn go(&mut self, delta: isize) {
        self.set(self.page.saturating_add_signed(delta));
    }

    pub fn set(&mut self, page: usize) {
        self.page = page.min(self.book.pages.len().saturating_sub(1));
    }

    /// The pages worth having now.
    fn wanted(&self) -> std::ops::RangeInclusive<usize> {
        let last = self.book.pages.len().saturating_sub(1);
        self.page.saturating_sub(NEIGHBOURS)..=(self.page + NEIGHBOURS).min(last)
    }
}

impl App {
    /// Loads the pages around the current one and lets go of the rest.
    pub fn reader_pages(&mut self) {
        let Some(r) = self.reader.as_mut() else { return };
        let wanted = r.wanted();
        r.slots.retain(|i, _| wanted.contains(i));
        for i in wanted {
            if let std::collections::hash_map::Entry::Vacant(v) = r.slots.entry(i) {
                v.insert(Slot::Loading);
                self.bg.comic_page(r.id, r.book.path.clone(), i, r.book.pages[i].clone());
            }
        }
    }

    pub(super) fn open_reader(&mut self, path: PathBuf) {
        self.bg.open_comic(path);
    }

    pub(super) fn reader_opened(&mut self, r: Result<Book, cbz::Error>) {
        match r {
            Ok(book) => {
                self.reader_id += 1;
                self.reader = Some(ReaderView::new(book, self.reader_id));
                self.apply(Act::Push(Route::Reader));
                self.reader_pages();
            }
            Err(e) => self.say_error(reader_error(&e)),
        }
    }

    pub(super) fn reader_page(
        &mut self,
        ctx: &egui::Context,
        id: u64,
        index: usize,
        r: Result<egui::ColorImage, cbz::Error>,
    ) {
        let Some(view) = self.reader.as_mut().filter(|v| v.id == id) else { return };
        // A page that was let go of in the meantime is not wanted any more.
        let Some(slot) = view.slots.get_mut(&index) else { return };
        *slot = match r {
            Ok(image) => {
                let name = format!("reader:{id}:{index}");
                Slot::Ready(ctx.load_texture(name, image, TextureOptions::LINEAR))
            }
            Err(e) => {
                tracing::debug!("comic page failed: {e}");
                Slot::Failed
            }
        };
    }

    /// Closes the book once its view is no longer on the route.
    pub(super) fn reader_closed(&mut self) {
        if !self.routes.contains(&Route::Reader) {
            self.reader = None;
        }
    }
}

pub fn reader_error(e: &cbz::Error) -> String {
    match e {
        cbz::Error::Open(_) | cbz::Error::Page(_) | cbz::Error::OutOfRange => {
            t("This file could not be opened as a comic.").into()
        }
        cbz::Error::TooManyEntries | cbz::Error::TooLarge => t("This comic is too large to open.").into(),
        cbz::Error::Empty => t("This file has no pages.").into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(n: usize) -> ReaderView {
        let book = Book { path: "x.cbz".into(), pages: (0..n).map(|i| format!("{i}.png")).collect() };
        ReaderView::new(book, 1)
    }

    #[test]
    fn paging_stops_at_both_ends() {
        let mut v = view(3);
        v.go(-1);
        assert_eq!(v.page, 0);
        v.go(1);
        v.go(1);
        v.go(1);
        assert_eq!(v.page, 2);
        v.set(99);
        assert_eq!(v.page, 2);
        v.set(0);
        assert_eq!(v.wanted(), 0..=1);
        v.set(2);
        assert_eq!(v.wanted(), 1..=2);
    }
}
