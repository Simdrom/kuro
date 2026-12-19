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
//! # Limits, measured on paper (not on a real 1000-page book)
//!
//! - A decoded page is at most 4096 px on its long side: up to 64 MB of RGBA
//!   as a texture, so about 190 MB for the 3 pages of the paged modes and
//!   about 380 MB in continuous mode (6 pages). Typical pages are 1/4 of that.
//! - Before decoding, the header must declare at most `cbz::MAX_PIXELS` (80 MP)
//!   and 20 000 px a side; a PNG of 100 bytes declaring 100000 x 100000 is
//!   refused without allocating. A page that passes can still need ~300 MB
//!   transiently while it is decoded, then shrunk.
//! - At most 3 pages are read and decoded at the same time (`backend::files`),
//!   however fast pages are requested; the rest wait without holding memory.
//! - A very long strip (say 1000 x 60000 px) is shrunk to 4096 px tall, so
//!   it is blurry when read at full width. Tiling it is a feature, not a fix.
//! - Displayed sizes are capped at `ui::reader::MAX_SHOWN` points a side; the
//!   continuous scroll is an `f32`, exact to about 16 million points, which a
//!   book of several thousand pages fitted to the width can pass (the position
//!   is then off by a point or two, not wrong).
//!
//! # What is remembered
//!
//! The page and the [`Prefs`] of each book go to the library store, but not on
//! every change: [`App::reader_sync`] writes at most once every [`SAVE_EVERY`]
//! seconds while reading, and always when the book is closed or another opens.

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
/// Seconds between writes to the library while the page or the view keeps changing.
const SAVE_EVERY: f64 = 2.0;

/// How a book is shown. What would be remembered for each book.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Prefs {
    pub mode: ReadMode,
    pub fit: ReadFit,
    pub zoom: f32,
}

impl Prefs {
    /// The text kept in the library for this view; at most `MAX_MODE_LEN` characters.
    pub fn encode(&self) -> String {
        let mode = match self.mode {
            ReadMode::Paged => "ltr",
            ReadMode::PagedRtl => "rtl",
            ReadMode::Continuous => "cont",
        };
        let fit = match self.fit {
            ReadFit::Window => "window",
            ReadFit::Width => "width",
            ReadFit::Height => "height",
            ReadFit::Actual => "actual",
        };
        format!("{mode}/{fit}/{:.2}", self.zoom)
    }

    /// Reads what [`Prefs::encode`] wrote. Anything else, including a text from a
    /// damaged file, gives `None` and the defaults apply.
    pub fn decode(text: &str) -> Option<Self> {
        if text.len() > kuro_core::library::MAX_MODE_LEN {
            return None;
        }
        let mut parts = text.split('/');
        let mode = match parts.next()? {
            "ltr" => ReadMode::Paged,
            "rtl" => ReadMode::PagedRtl,
            "cont" => ReadMode::Continuous,
            _ => return None,
        };
        let fit = match parts.next()? {
            "window" => ReadFit::Window,
            "width" => ReadFit::Width,
            "height" => ReadFit::Height,
            "actual" => ReadFit::Actual,
            _ => return None,
        };
        let zoom: f32 = parts.next()?.parse().ok()?;
        if parts.next().is_some() || !zoom.is_finite() {
            return None;
        }
        Some(Self { mode, fit, zoom: zoom.clamp(ZOOM_MIN, ZOOM_MAX) })
    }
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
    /// The row of this book in the library, when it has one.
    pub book_id: Option<i64>,
    /// The My Manga entry the book is linked to; it may no longer exist.
    pub link: Option<MediaRef>,
    /// Asking to mark the chapter read.
    pub prompt: Option<super::mark::Mark>,
    /// The end of this reading was already dealt with; see `mark`.
    pub ended: bool,
    /// What the library has for this book now.
    saved: (usize, Prefs),
    /// When what is shown first differed from `saved`.
    changed_at: Option<f64>,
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
            book_id: None,
            link: None,
            prompt: None,
            ended: false,
            saved: (0, prefs),
            changed_at: None,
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
                self.reader_unanswered();
                // The book that was open keeps its place.
                self.reader_sync(true);
                self.reader_id += 1;
                let mut prefs = Prefs { mode: self.s.reader_mode, fit: self.s.reader_fit, zoom: 1.0 };
                let stored = super::library::new_book(&book).and_then(|n| {
                    self.bg
                        .store()
                        .add_book(&n, now())
                        .inspect_err(|e| tracing::warn!("book not kept: {e}"))
                        .ok()
                });
                if self.s.reader_remember
                    && let Some(p) = stored.as_ref().and_then(|b| b.mode.as_deref()).and_then(Prefs::decode)
                {
                    prefs = p;
                }
                let mut view = ReaderView::new(book, self.reader_id, prefs);
                if let Some(b) = &stored {
                    view.book_id = Some(b.id);
                    view.set(b.last_page as usize);
                    view.saved = (view.page, view.prefs);
                    view.link = b.link;
                    // Opened where it was finished: that was dealt with then.
                    view.ended = view.book.pages.len() > 1 && view.page + 1 >= view.book.pages.len();
                }
                self.reader = Some(view);
                self.shelf_load();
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

    /// The mode, fit or zoom of the open book changed; it is saved by [`App::reader_sync`].
    pub(super) fn reader_prefs_changed(&mut self) {
        self.reader_pages();
    }

    /// Writes the page and the view of the open book to the library. Without
    /// `force` it waits [`SAVE_EVERY`] seconds after the first change, so
    /// turning pages quickly or pinching to zoom does not write each time.
    /// Returns the seconds left before the pending write, if any.
    pub fn reader_sync(&mut self, force: bool) -> Option<f64> {
        let (now_s, remember) = (self.time, self.s.reader_remember);
        let r = self.reader.as_mut()?;
        let id = r.book_id?;
        let current = (r.page, r.prefs);
        if current == r.saved {
            r.changed_at = None;
            return None;
        }
        let since = *r.changed_at.get_or_insert(now_s);
        let left = SAVE_EVERY - (now_s - since);
        if !force && left > 0.0 {
            return Some(left);
        }
        let store = self.bg.store();
        if current.0 != r.saved.0 {
            let page = u32::try_from(current.0).unwrap_or(u32::MAX);
            if let Err(e) = store.set_book_page(id, page, now()) {
                tracing::warn!("page not saved: {e}");
            }
        }
        if remember && current.1 != r.saved.1 {
            let text = current.1.encode();
            if let Err(e) = store.set_book_mode(id, Some(&text)) {
                tracing::warn!("view not saved: {e}");
            }
        }
        drop(store);
        r.saved = current;
        r.changed_at = None;
        None
    }

    /// A question about marking a chapter that is still open goes away with the
    /// book, and the book is not asked about again, so say what happened.
    fn reader_unanswered(&mut self) {
        if self.reader.as_ref().is_some_and(|r| r.prompt.is_some()) {
            self.say(t("Not marked as read. You can do it from My Manga."));
        }
    }

    /// Closes the book once its view is no longer on the route.
    pub(super) fn reader_closed(&mut self) {
        if !self.routes.contains(&Route::Reader) {
            self.reader_unanswered();
            self.reader_sync(true);
            self.reader = None;
            self.shelf_load();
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
        cbz::Error::Encrypted => t("This file is protected and cannot be opened.").into(),
        cbz::Error::TextOnly => t("This book is text, not pages of images, and cannot be read here.").into(),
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
    fn prefs_survive_a_round_trip_and_bad_text_is_refused() {
        for mode in ReadMode::ALL {
            for fit in ReadFit::ALL {
                let p = Prefs { mode, fit, zoom: 1.25 };
                assert_eq!(Prefs::decode(&p.encode()), Some(p));
                assert!(p.encode().len() <= kuro_core::library::MAX_MODE_LEN);
            }
        }
        assert_eq!(Prefs::decode("rtl/width/99").map(|p| p.zoom), Some(ZOOM_MAX));
        for bad in ["", "rtl", "x/width/1", "rtl/x/1", "rtl/width/NaN", "rtl/width/1/9", "rtl/width/abc"] {
            assert_eq!(Prefs::decode(bad), None, "{bad}");
        }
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
