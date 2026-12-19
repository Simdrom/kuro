//! Tying a book to a My Manga entry and marking what was read.
//!
//! # What gets marked
//!
//! The number comes from the title of the book ([`kuro_core::library::marker`]):
//! "Chapter 12" moves the chapters of the entry up to 12 and "Vol 3" moves its
//! volumes up to 3. Progress only ever goes forward, so a number the list
//! already has is not asked about at all. A title with no number can only be
//! marked by hand: the prompt offers the next chapter and the automatic mode
//! does not act, since a guess would be written to the user's account.
//!
//! Each reading of a book asks, or marks, once ([`ReaderView::ended`]).
//! The change goes through [`App::change`], the same path as the `+1` of My
//! Manga: it is queued for AniList and MAL when signed in, kept when offline,
//! and the toast can undo it.
//!
//! # Dangling links
//!
//! The store keeps a link when the entry is deleted or the user signs out, so
//! every use checks that the entry is still in the list ([`App::link_entry`]);
//! one that is not is shown as broken and does nothing until it is removed or
//! changed.

use std::rc::Rc;

use kuro_core::library::{Marker, marker};

use super::*;

/// What the open book would mark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    pub entry: MediaRef,
    pub marker: Marker,
    /// The number was guessed as the next chapter, not read from the title.
    pub guessed: bool,
}

/// The choice of an entry to link, open in a dialog.
pub struct LinkPick {
    pub book: i64,
    pub text: String,
}

/// What a link points at now.
pub enum LinkState {
    None,
    Entry(Rc<ListEntry>),
    Broken,
}

impl App {
    /// The entry of the list a link points at, if it is still there.
    pub fn link_entry(&self, link: MediaRef) -> Option<Rc<ListEntry>> {
        if link.kind != MediaKind::Manga {
            return None;
        }
        self.entry_at(link).or_else(|| {
            self.library(MediaKind::Manga)
                .iter()
                .find(|e| e.media.id_on(link.service) == Some(link.id))
                .cloned()
        })
    }

    pub fn link_state(&self, link: Option<MediaRef>) -> LinkState {
        match link {
            None => LinkState::None,
            Some(l) => self.link_entry(l).map_or(LinkState::Broken, LinkState::Entry),
        }
    }

    /// Ties the book to an entry, or unties it.
    pub(super) fn book_link(&mut self, id: i64, to: Option<MediaRef>) {
        let saved = self.bg.store().link_book(id, to);
        if let Err(e) = saved {
            tracing::warn!("link not saved: {e}");
            return self.say_error(t("Your change could not be saved."));
        }
        if let Some(b) = self.shelf.books.iter_mut().find(|b| b.id == id) {
            b.link = to;
        }
        if let Some(r) = self.reader.as_mut().filter(|r| r.book_id == Some(id)) {
            r.link = to;
            r.prompt = None;
            // Linked on the last page: it may be worth asking now.
            r.ended = false;
        }
        self.link_pick = None;
        self.say(if to.is_some() { t("Book linked to your list") } else { t("Link removed") });
    }

    /// Asks to mark the chapter, or marks it, when the open book has just reached its last page.
    pub(super) fn reader_end(&mut self) {
        let auto = self.s.reader_auto_mark;
        let Some(r) = self.reader.as_mut() else { return };
        if r.ended || r.page + 1 < r.book.pages.len() {
            return;
        }
        r.ended = true;
        let (Some(link), Some(id)) = (r.link, r.book_id) else { return };
        let title = match self.bg.store().book(id) {
            Ok(Some(b)) => b.title,
            _ => return,
        };
        let Some(entry) = self.link_entry(link) else { return };
        let (marker, guessed) = match marker(&title) {
            Some(m) => (m, false),
            None => (Marker::Chapter(entry.progress.saturating_add(1)), true),
        };
        let behind = match marker {
            Marker::Chapter(n) => n > entry.progress,
            Marker::Volume(n) => n > entry.progress_volumes,
        };
        let finished = entry.status == ListStatus::Completed && !entry.repeating;
        if !behind || (guessed && finished) {
            return;
        }
        let mark = Mark { entry: entry.media.media_ref(), marker, guessed };
        if auto && !guessed {
            self.mark_apply(mark);
        } else if let Some(r) = self.reader.as_mut() {
            r.prompt = Some(mark);
        }
    }

    /// The user's answer to the prompt of the reader.
    pub(super) fn mark_answer(&mut self, yes: bool) {
        let Some(mark) = self.reader.as_mut().and_then(|r| r.prompt.take()) else { return };
        if yes {
            self.mark_apply(mark);
        }
    }

    fn mark_apply(&mut self, mark: Mark) {
        let Some(entry) = self.link_entry(mark.entry) else {
            return self.say_error(t("The linked title is no longer in your list."));
        };
        let next = match mark.marker {
            Marker::Chapter(n) => progress::set_progress(&entry, n, today()),
            Marker::Volume(n) => {
                let delta = i64::from(n) - i64::from(entry.progress_volumes);
                progress::step_volumes(&entry, i32::try_from(delta).unwrap_or(i32::MAX), today())
            }
        };
        self.change(&next);
    }
}
