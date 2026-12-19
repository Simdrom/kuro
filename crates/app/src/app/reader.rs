//! The local comic reader: one open book, paged or continuous.
//!
//! # Memory policy
//!
//! Decoded pages are textures, up to `cbz::MAX_SIDE` pixels on the long side
//! (tens of MB each), so how many are alive at once is capped, by mode:
//!
//! - Paged (left to right or right to left): the current page and
//!   [`NEIGHBOURS`] on each side, 3 at most.
//! - Continuous: the pages in view plus one on each side, never more than
//!   [`CONTINUOUS_MAX`] (6). If more than that would be in view (absurdly small
//!   pages) the extra ones show a placeholder until scrolled to.
//!
//! Anything outside is dropped on every move ([`ReaderView::wanted`]). Only the
//! size of a page, 8 bytes, is remembered once seen, so the layout of the
//! scroll does not jump when a page comes back; that is bounded by the number
//! of entries `cbz` accepts. The archive is read per page from disk; nothing
//! is extracted.
//!
//! The mode, the fit and the zoom live in [`ReaderView`] only for now. To
//! remember them per book, fill [`Prefs`] from the library store in
//! [`ReaderView::new`] and save it where [`App::reader_prefs_changed`] is called.

use std::collections::HashMap;
use std::path::PathBuf;

use eframe::egui::{self, TextureHandle, TextureOptions, Vec2};
use kuro_core::settings::{ReadFit, ReadMode};

use super::*;
use crate::cbz::{self, Book};

/// Pages kept on each side of the current one.
const NEIGHBOURS: usize = 1;
/// Most pages alive at once in continuous mode.
pub const CONTINUOUS_MAX: usize = 6;
/// Zoom limits, as a multiple of the fitted size.
pub const ZOOM_MIN: f32 = 0.25;
pub const ZOOM_MAX: f32 = 4.0;

/// How a book is shown. What would be remembered for each book.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Prefs {
    pub mode: ReadMode,
    pub fit: ReadFit,
    pub zoom: f32,
}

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
    pub prefs: Prefs,
    /// Pixel size of the pages seen so far, kept after their texture is gone.
    pub sizes: HashMap<usize, Vec2>,
    /// Continuous: the page at the top of the view and the fraction of it
    /// already scrolled past. Stays right while sizes change.
    pub anchor: (usize, f32),
    /// Continuous: horizontal pan of pages wider than the view.
    pub pan: f32,
    /// Continuous: first and last page in view.
    pub visible: (usize, usize),
    /// Tells apart the pages of an earlier book that arrive late.
    id: u64,
}

impl ReaderView {
    pub fn new(book: Book, id: u64, prefs: Prefs) -> Self {
        Self {
            book,
            page: 0,
            slots: HashMap::new(),
            prefs,
            sizes: HashMap::new(),
            anchor: (0, 0.0),
            pan: 0.0,
            visible: (0, 0),
            id,
        }
    }

    fn last(&self) -> usize {
        self.book.pages.len().saturating_sub(1)
    }

    /// Moves by `delta` pages, stopping at the first and the last.
    pub fn go(&mut self, delta: isize) {
        self.set(self.page.saturating_add_signed(delta));
    }

    pub fn set(&mut self, page: usize) {
        self.page = page.min(self.last());
        self.anchor = (self.page, 0.0);
        self.visible = (self.page, self.page);
        self.pan = 0.0;
    }

    pub fn set_mode(&mut self, mode: ReadMode) {
        self.prefs.mode = mode;
        self.set(self.page);
    }

    pub fn set_fit(&mut self, fit: ReadFit) {
        self.prefs.fit = fit;
        self.pan = 0.0;
    }

    /// Multiplies the zoom, keeping it within limits.
    pub fn zoom_by(&mut self, factor: f32) {
        self.prefs.zoom = (self.prefs.zoom * factor).clamp(ZOOM_MIN, ZOOM_MAX);
    }

    /// The pages worth having now; see the memory policy above.
    pub fn wanted(&self) -> std::ops::RangeInclusive<usize> {
        let last = self.last();
        if self.prefs.mode == ReadMode::Continuous {
            let lo = self.visible.0.saturating_sub(1).min(last);
            let hi = (self.visible.1 + 1).min(last).min(lo + CONTINUOUS_MAX - 1).max(lo);
            return lo..=hi;
        }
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
                // Per-book preferences from the library would replace these defaults.
                let prefs = Prefs { mode: self.s.reader_mode, fit: self.s.reader_fit, zoom: 1.0 };
                self.reader = Some(ReaderView::new(book, self.reader_id, prefs));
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
                view.sizes.insert(index, egui::vec2(image.width() as f32, image.height() as f32));
                Slot::Ready(ctx.load_texture(name, image, TextureOptions::LINEAR))
            }
            Err(e) => {
                tracing::debug!("comic page failed: {e}");
                Slot::Failed
            }
        };
    }

    /// Where the mode, fit or zoom of the open book would be saved.
    pub(super) fn reader_prefs_changed(&mut self) {
        self.reader_pages();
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
        ReaderView::new(book, 1, Prefs { mode: ReadMode::Paged, fit: ReadFit::Window, zoom: 1.0 })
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

    #[test]
    fn right_to_left_keeps_the_same_neighbours() {
        let mut v = view(10);
        v.set_mode(ReadMode::PagedRtl);
        v.set(5);
        assert_eq!(v.wanted(), 4..=6);
    }

    #[test]
    fn continuous_keeps_what_is_in_view_and_no_more_than_the_cap() {
        let mut v = view(100);
        v.set_mode(ReadMode::Continuous);
        v.visible = (10, 11);
        assert_eq!(v.wanted(), 9..=12);
        v.visible = (10, 60);
        let w = v.wanted();
        assert_eq!(w, 9..=14);
        assert_eq!(w.count(), CONTINUOUS_MAX);
        v.visible = (0, 0);
        assert_eq!(v.wanted(), 0..=1);
        v.visible = (99, 99);
        assert_eq!(v.wanted(), 98..=99);
    }

    #[test]
    fn changing_mode_keeps_the_page_and_zoom_stays_in_limits() {
        let mut v = view(10);
        v.set(4);
        v.set_mode(ReadMode::Continuous);
        assert_eq!((v.page, v.anchor), (4, (4, 0.0)));
        for _ in 0..30 {
            v.zoom_by(1.25);
        }
        assert_eq!(v.prefs.zoom, ZOOM_MAX);
        for _ in 0..60 {
            v.zoom_by(0.8);
        }
        assert_eq!(v.prefs.zoom, ZOOM_MIN);
    }
}
