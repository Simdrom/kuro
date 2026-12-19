#![allow(clippy::unwrap_used)]
//! Reader quality: keyboard, accessible names and combinations of modes.

mod common;

use std::path::{Path, PathBuf};

use common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use kuro_app::app::Route;
use kuro_app::app::{Act, App, ReaderSlot};
use kuro_core::settings::{ReadFit, ReadMode};
use kuro_core::{MediaKind, MediaRef, Service};

type H = Harness<'static, App>;

fn act(h: &mut H, a: Act) {
    h.state_mut().act(a);
    settle(h);
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::new();
    image::RgbaImage::from_pixel(w, h, image::Rgba([10, 20, 30, 255]))
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

fn comic(dir: &Path, name: &str, pages: usize) -> PathBuf {
    use std::io::Write;
    let img = png(4, 6);
    let path = dir.join(format!("{name}.cbz"));
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for i in 1..=pages {
        zip.start_file(format!("{i}.png"), options).unwrap();
        zip.write_all(&img).unwrap();
    }
    zip.finish().unwrap();
    path
}

fn wait(h: &mut H, done: impl Fn(&App) -> bool) {
    for _ in 0..200 {
        settle(h);
        if done(h.state()) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    unreachable!("the reader did not get there");
}

fn open(h: &mut H, path: PathBuf) {
    act(h, Act::OpenReaderFile(path));
    wait(h, |a| {
        a.reader.as_ref().is_some_and(|r| r.slots.values().any(|s| matches!(s, ReaderSlot::Ready(_))))
    });
}

fn focused(h: &H) -> String {
    h.root()
        .children_recursive()
        .find(|n| n.is_focused())
        .map(|n| {
            format!("{:?}: {}", n.accesskit_node().role(), n.accesskit_node().label().unwrap_or_default())
        })
        .unwrap_or_else(|| "(none)".into())
}

fn tab(h: &mut H) -> String {
    h.key_press(egui::Key::Tab);
    settle(h);
    focused(h)
}

/// Presses Tab until `label` has the focus; returns the labels it went through.
fn tab_to(h: &mut H, label: &str) -> Vec<String> {
    let mut seen = Vec::new();
    for _ in 0..60 {
        let now = tab(h);
        let hit = now.ends_with(label);
        seen.push(now);
        if hit {
            return seen;
        }
    }
    unreachable!("Tab never reached {label}: {seen:?}");
}

fn page_of(h: &H) -> usize {
    h.state().reader.as_ref().unwrap().page
}

fn manga(id: u64) -> MediaRef {
    MediaRef { service: Service::AniList, kind: MediaKind::Manga, id }
}

#[test]
fn every_control_of_the_reader_has_a_name_and_the_page_count_reads_aloud() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness();
    open(&mut h, comic(dir.path(), "Ink Chapter 60", 3));
    let unnamed: Vec<_> = h
        .root()
        .children_recursive()
        .filter(|n| {
            use egui::accesskit::Role::*;
            matches!(n.accesskit_node().role(), Button | ComboBox | CheckBox | TextInput | Image)
        })
        .filter(|n| n.accesskit_node().label().is_none_or(|l| l.trim().is_empty()))
        .map(|n| format!("{:?}", n.accesskit_node().role()))
        .collect();
    assert!(unnamed.is_empty(), "controls without a name: {unnamed:?}");
    for name in [
        "Close",
        "Zoom out",
        "Zoom in",
        "Open a comic…",
        "Next page",
        "Previous page",
        "Reset zoom (100 %)",
        "Page 1 of 3",
        "Link to My Manga…",
    ] {
        assert!(h.query_by_label(name).is_some(), "no control called {name}");
    }
    assert!(h.query_by_label_contains("Reading mode: Left to right").is_some());
    assert!(h.query_by_label_contains("Page fit: Fit to window").is_some());
    act(&mut h, Act::ReaderMove(1));
    assert!(h.query_by_label("Page 2 of 3").is_some());
}

#[test]
fn tab_goes_through_the_reader_the_way_the_eye_does() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness();
    open(&mut h, comic(dir.path(), "Ink Chapter 60", 3));
    tab_to(&mut h, "Close");
    let order: Vec<String> = (0..9).map(|_| tab(&mut h)).collect();
    let names: Vec<&str> = order.iter().map(|s| s.split_once(": ").unwrap().1).collect();
    assert!(names[0].starts_with("Reading mode"), "{names:?}");
    assert!(names[1].starts_with("Page fit"), "{names:?}");
    assert_eq!(
        names[2..],
        [
            "Zoom out",
            "Reset zoom (100 %)",
            "Zoom in",
            "Open a comic…",
            "Previous page",
            "Next page",
            "Link to My Manga…"
        ]
    );
    // The page itself comes after the bar and takes the arrows once it has the focus.
    let page = tab(&mut h);
    assert!(page.starts_with("Image"), "{page}");
}

#[test]
fn space_on_a_focused_button_does_not_also_turn_the_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness();
    open(&mut h, comic(dir.path(), "Ink Chapter 60", 5));
    tab_to(&mut h, "Next page");
    h.key_press(egui::Key::Space);
    settle(&mut h);
    assert_eq!(page_of(&h), 1, "the button turned it once and the page key did not turn it again");
    // The arrow keys move the focus along the bar instead of turning pages.
    h.key_press(egui::Key::ArrowLeft);
    settle(&mut h);
    assert_eq!(page_of(&h), 1);
}

#[test]
fn the_page_has_the_arrows_once_focused_and_nothing_focused_also_reads() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness();
    open(&mut h, comic(dir.path(), "Ink Chapter 60", 5));
    // Nothing focused: the keys work as before.
    h.key_press(egui::Key::ArrowRight);
    settle(&mut h);
    h.key_press(egui::Key::PageDown);
    settle(&mut h);
    assert_eq!(page_of(&h), 2);
    h.key_press(egui::Key::End);
    settle(&mut h);
    assert_eq!(page_of(&h), 4);
    h.key_press(egui::Key::Home);
    settle(&mut h);
    assert_eq!(page_of(&h), 0);
    // On the page: the arrows turn it and the focus stays.
    tab_to(&mut h, "Page 1 of 5");
    h.key_press(egui::Key::ArrowRight);
    settle(&mut h);
    assert_eq!(page_of(&h), 1);
    assert!(focused(&h).starts_with("Image"), "{}", focused(&h));
    // Right to left: the right arrow goes back.
    act(&mut h, Act::ReaderMode(ReadMode::PagedRtl));
    tab_to(&mut h, "Page 2 of 5");
    h.key_press(egui::Key::ArrowRight);
    settle(&mut h);
    assert_eq!(page_of(&h), 0);
}

#[test]
fn tab_leaves_the_page_and_the_dialog_does_not_leak_focus() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness();
    open(&mut h, comic(dir.path(), "Ink Chapter 60", 3));
    tab_to(&mut h, "Page 1 of 3");
    // Not a trap: one more Tab goes on, and Shift+Tab comes back.
    let next = tab(&mut h);
    assert!(!next.starts_with("Image"), "{next}");
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Tab);
    settle(&mut h);
    let back = focused(&h);
    assert!(back.starts_with("Image"), "{back}");
}

#[test]
fn the_link_dialog_starts_in_its_search_box_and_escape_closes_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness();
    open(&mut h, comic(dir.path(), "Ink Chapter 60", 3));
    let id = h.state().reader.as_ref().unwrap().book_id.unwrap();
    act(&mut h, Act::LinkBook(id));
    settle(&mut h);
    let now = focused(&h);
    assert!(now.contains("Search your manga"), "{now}");
    h.event(egui::Event::Text("Ember".into()));
    settle(&mut h);
    assert!(h.query_by_label_contains("Ink & Ember").is_some());
    // Tab reaches the titles and the cancel button, and stays inside the dialog.
    let mut seen = Vec::new();
    for _ in 0..8 {
        seen.push(tab(&mut h));
    }
    assert!(seen.iter().any(|s| s.contains("Ink & Ember")), "{seen:?}");
    assert!(seen.iter().any(|s| s.ends_with("Cancel")), "{seen:?}");
    assert!(
        !seen.iter().any(|s| s.ends_with("Close") || s.contains("Tab:")),
        "focus left the dialog: {seen:?}"
    );
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert!(h.state().link_pick.is_none());
    assert_eq!(h.state().routes.last(), Some(&Route::Reader), "Esc closed the dialog, not the reader");
}

#[test]
fn the_question_does_not_take_the_focus_and_leaving_it_unanswered_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness();
    let path = comic(dir.path(), "Ink Chapter 60", 2);
    open(&mut h, path);
    let id = h.state().reader.as_ref().unwrap().book_id.unwrap();
    act(&mut h, Act::LinkChoose(id, manga(20)));
    act(&mut h, Act::ReaderMove(1));
    assert!(h.query_by_label_contains("Mark chapter 60 of Ink & Ember as read?").is_some());
    assert_eq!(focused(&h), "(none)", "the question appeared without stealing the focus");
    // Reachable by keyboard, after the bar.
    tab_to(&mut h, "Mark as read");
    let after = tab(&mut h);
    assert!(after.ends_with("Not now"), "{after}");
    // Leaving with the question open: it is not lost silently.
    act(&mut h, Act::Back);
    assert!(h.state().reader.is_none());
    assert!(h.query_by_label_contains("Not marked as read").is_some());
}

#[test]
fn the_library_row_comes_first_in_tab_order_and_every_action_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness();
    let path = comic(dir.path(), "Ink Chapter 60", 3);
    open(&mut h, path);
    let id = h.state().reader.as_ref().unwrap().book_id.unwrap();
    act(&mut h, Act::LinkChoose(id, manga(20)));
    act(&mut h, Act::Back);
    act(&mut h, Act::Go(kuro_app::app::Tab::Library));
    let seen = tab_to(&mut h, "Open book: Ink Chapter 60");
    assert!(seen.last().unwrap().starts_with("Button"));
    let after: Vec<String> = (0..4).map(|_| tab(&mut h)).collect();
    let names: Vec<&str> = after.iter().map(|s| s.split_once(": ").unwrap().1).collect();
    assert_eq!(
        names,
        [
            "Link Ink Chapter 60 to My Manga",
            "Remove the link of Ink Chapter 60",
            "Remove Ink Chapter 60 from the library",
            // Past the row: the next stop is not another control of the same book.
            names[3],
        ]
    );
    assert!(h.query_by_label("Add a file").is_some() && h.query_by_label("Add a folder").is_some());
    assert!(h.query_by_label_contains("Continue reading").is_some());
}

#[test]
fn the_reader_settings_document_the_keys() {
    let mut h = harness();
    act(&mut h, Act::Push(Route::Settings(kuro_app::app::SettingsPage::Reader)));
    for text in ["Reader keys", "Turn the page", "First or last page"] {
        assert!(h.query_by_label_contains(text).is_some(), "{text}");
    }
}

// Combinations and failures

#[test]
fn continuous_right_to_left_keeps_the_pages_and_the_saved_view() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness();
    open(&mut h, comic(dir.path(), "Ink Chapter 60", 40));
    act(&mut h, Act::ReaderMode(ReadMode::PagedRtl));
    act(&mut h, Act::ReaderMove(3));
    act(&mut h, Act::ReaderMode(ReadMode::Continuous));
    wait(&mut h, |a| {
        a.reader.as_ref().is_some_and(|r| matches!(r.slots.get(&3), Some(ReaderSlot::Ready(_))))
    });
    assert_eq!(page_of(&h), 3);
    // Back to right to left: still page 3, and the arrows go the book's way again.
    act(&mut h, Act::ReaderMode(ReadMode::PagedRtl));
    h.key_press(egui::Key::ArrowLeft);
    settle(&mut h);
    assert_eq!(page_of(&h), 4);
    let r = h.state().reader.as_ref().unwrap();
    assert!(r.slots.len() <= 3, "the paged mode holds three pages at most");
    act(&mut h, Act::ReaderMode(ReadMode::Continuous));
    assert!(h.state().reader.as_ref().unwrap().slots.len() <= kuro_app::app::CONTINUOUS_MAX);
}

#[test]
fn a_book_of_one_page_zooms_pages_and_ends_without_trouble() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness();
    open(&mut h, comic(dir.path(), "One", 1));
    for mode in ReadMode::ALL {
        act(&mut h, Act::ReaderMode(mode));
        for fit in ReadFit::ALL {
            act(&mut h, Act::ReaderFit(fit));
            for _ in 0..12 {
                act(&mut h, Act::ReaderZoom(1.25));
            }
            assert_eq!(h.state().reader.as_ref().unwrap().prefs.zoom, 4.0);
            act(&mut h, Act::ReaderMove(1));
            act(&mut h, Act::ReaderMove(-1));
            act(&mut h, Act::ReaderPage(usize::MAX));
            act(&mut h, Act::ReaderZoom(0.0));
        }
    }
    assert_eq!(page_of(&h), 0);
    assert!(h.query_by_label("Page 1 of 1").is_some());
}

fn comic_with(dir: &Path, name: &str, pages: &[(&str, Vec<u8>)]) -> PathBuf {
    use std::io::Write;
    let path = dir.join(format!("{name}.cbz"));
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (n, data) in pages {
        zip.start_file(*n, options).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap();
    path
}

#[test]
fn a_corrupt_page_shows_a_message_and_the_others_still_read() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness();
    let good = png(4, 6);
    let path = comic_with(
        dir.path(),
        "Broken",
        &[("1.png", good.clone()), ("2.png", b"definitely not a png".to_vec()), ("3.png", good)],
    );
    open(&mut h, path);
    for mode in [ReadMode::Paged, ReadMode::Continuous] {
        act(&mut h, Act::ReaderMode(mode));
        act(&mut h, Act::ReaderPage(1));
        wait(&mut h, |a| {
            a.reader.as_ref().is_some_and(|r| matches!(r.slots.get(&1), Some(ReaderSlot::Failed)))
        });
        assert!(h.query_by_label_contains("This page could not be read.").is_some(), "{mode:?}");
    }
    act(&mut h, Act::ReaderMode(ReadMode::Paged));
    act(&mut h, Act::ReaderPage(2));
    wait(&mut h, |a| {
        a.reader.as_ref().is_some_and(|r| matches!(r.slots.get(&2), Some(ReaderSlot::Ready(_))))
    });
    assert_eq!(page_of(&h), 2);
}

#[test]
fn a_file_deleted_while_reading_fails_the_pages_not_the_reader() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness();
    let path = comic(dir.path(), "Ink Chapter 60", 6);
    open(&mut h, path.clone());
    std::fs::remove_file(&path).unwrap();
    act(&mut h, Act::ReaderPage(4));
    wait(&mut h, |a| a.reader.as_ref().is_some_and(|r| matches!(r.slots.get(&4), Some(ReaderSlot::Failed))));
    assert!(h.query_by_label_contains("This page could not be read.").is_some());
    // The place is still saved, and closing is fine.
    act(&mut h, Act::Back);
    assert!(h.state().reader.is_none());
    let book = h.state().bg.store().book_by_path(&path).unwrap().unwrap();
    assert_eq!(book.last_page, 4);
    // The library then says it is gone, and does not offer to open it.
    act(&mut h, Act::Go(kuro_app::app::Tab::Library));
    wait(&mut h, |a| matches!(a.shelf.status.get(&book.id), Some(kuro_core::library::Status::Missing)));
    assert!(h.query_by_label_contains("Locate…").is_some());
}

#[test]
fn a_hostile_image_is_refused_without_allocating_it() {
    // A PNG header declaring 100000 x 100000 pixels, with no data behind it.
    let mut hostile = png(1, 1);
    hostile[16..20].copy_from_slice(&100_000u32.to_be_bytes());
    hostile[20..24].copy_from_slice(&100_000u32.to_be_bytes());
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness();
    let path = comic_with(dir.path(), "Hostile", &[("1.png", hostile), ("2.png", png(4, 6))]);
    open_any(&mut h, path);
    wait(&mut h, |a| a.reader.as_ref().is_some_and(|r| matches!(r.slots.get(&0), Some(ReaderSlot::Failed))));
    act(&mut h, Act::ReaderMove(1));
    wait(&mut h, |a| {
        a.reader.as_ref().is_some_and(|r| matches!(r.slots.get(&1), Some(ReaderSlot::Ready(_))))
    });
}

fn open_any(h: &mut H, path: PathBuf) {
    act(h, Act::OpenReaderFile(path));
    wait(h, |a| a.reader.is_some());
}

#[test]
fn a_book_with_thousands_of_pages_keeps_few_textures() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness();
    let img = png(2, 3);
    let pages: Vec<(String, Vec<u8>)> = (1..=3000).map(|i| (format!("{i:05}.png"), img.clone())).collect();
    let refs: Vec<(&str, Vec<u8>)> = pages.iter().map(|(n, d)| (n.as_str(), d.clone())).collect();
    let path = comic_with(dir.path(), "Thousands", &refs);
    open(&mut h, path);
    act(&mut h, Act::ReaderMode(ReadMode::Continuous));
    for target in [0, 1500, 2999] {
        act(&mut h, Act::ReaderPage(target));
        wait(&mut h, |a| {
            a.reader.as_ref().is_some_and(|r| r.slots.values().any(|s| matches!(s, ReaderSlot::Ready(_))))
        });
        let r = h.state().reader.as_ref().unwrap();
        assert!(r.slots.len() <= kuro_app::app::CONTINUOUS_MAX, "{} slots", r.slots.len());
        assert!(r.sizes.len() <= 3000);
    }
}

#[test]
fn the_reader_bar_fits_reasonable_windows_and_stays_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness();
    open(&mut h, comic(dir.path(), "A rather long title for a chapter of a comic that goes on", 3));
    for w in [760.0, 1000.0, 1700.0] {
        h.set_size(egui::vec2(w, 700.0));
        settle(&mut h);
        settle(&mut h);
        let mut xs = Vec::new();
        for name in ["Close", "Zoom out", "Zoom in", "Previous page", "Next page"] {
            let r = h.get_by_label(name).rect();
            assert!(r.left() >= -1.0 && r.right() <= w + 1.0, "{name} sticks out at {w}: {r:?}");
            xs.push(r.left());
        }
        // Left to right: Close, then zoom out < zoom in < previous < next.
        assert!(xs.windows(2).all(|p| p[0] < p[1]), "{xs:?} at {w}");
    }
}
