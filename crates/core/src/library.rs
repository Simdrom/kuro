//! The local reading library ("Mi lectura"): books kept on disk by the user.
//!
//! This is the data model and the checks that need no UI. The rows live in
//! [`crate::store`]. Paths come from the user's disk and are never trusted to
//! still exist: [`report`] tells which books were moved or deleted.

use std::path::{Path, PathBuf};

use crate::model::MediaRef;

/// Longest reading-mode key stored for a book (the modes are defined by the reader).
pub const MAX_MODE_LEN: usize = 32;
/// Most directory entries looked at when searching for a moved book.
const MAX_SCANNED: usize = 20_000;

/// How a book is laid out on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BookKind {
    /// One file: CBZ today, other containers later.
    Archive,
    /// A folder of page images.
    Folder,
}

impl BookKind {
    pub fn key(self) -> &'static str {
        match self {
            Self::Archive => "archive",
            Self::Folder => "folder",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        [Self::Archive, Self::Folder].into_iter().find(|k| k.key() == key)
    }
}

/// A book as the reader opened it, before it is in the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewBook {
    pub path: PathBuf,
    pub kind: BookKind,
    pub title: String,
    pub pages: u32,
    /// Size of the file, to recognise it after a move. `None` for folders.
    pub size: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Book {
    pub id: i64,
    pub path: PathBuf,
    pub kind: BookKind,
    pub title: String,
    pub pages: u32,
    /// Zero-based index of the last page read, always below `pages`.
    pub last_page: u32,
    /// Reading mode chosen for this book; `None` follows the default.
    pub mode: Option<String>,
    /// The My Manga entry this book belongs to, once the user links them.
    pub link: Option<MediaRef>,
    pub size: Option<u64>,
    pub added_at: i64,
    /// When the book was last opened or its page changed; orders "continue reading".
    pub opened_at: i64,
}

impl Book {
    /// Reading has reached the last page.
    pub fn finished(&self) -> bool {
        self.pages > 0 && self.last_page + 1 >= self.pages
    }
}

/// What is known about a book's file right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Present,
    /// Gone from its path, but a matching file or folder is in one of the searched folders.
    Moved(PathBuf),
    /// Gone from its path and not found.
    Missing,
    /// Could not be checked (permissions, a drive that is not ready); do not treat as deleted.
    Unknown,
}

/// Checks every book. `search` lists folders where a moved book may have gone.
///
/// Each of those folders is listed once however many books are missing: a drive
/// that is gone makes every book of it missing at once, and listing the folders
/// again for each one would keep the disk busy for minutes.
pub fn report(books: &[Book], search: &[PathBuf]) -> Vec<(i64, Status)> {
    let mut listing: Option<Vec<Candidate>> = None;
    books
        .iter()
        .map(|b| (b.id, check(b, || listing.get_or_insert_with(|| scan(search)).as_slice())))
        .collect()
}

pub fn status(book: &Book, search: &[PathBuf]) -> Status {
    check(book, || scan(search))
}

fn check<L: AsRef<[Candidate]>>(book: &Book, listing: impl FnOnce() -> L) -> Status {
    match std::fs::metadata(&book.path) {
        Ok(m) if matches_kind(book.kind, m.is_dir()) => return Status::Present,
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Status::Unknown,
    }
    match find_in(book, listing().as_ref()) {
        Some(p) => Status::Moved(p),
        None => Status::Missing,
    }
}

fn matches_kind(kind: BookKind, is_dir: bool) -> bool {
    is_dir == (kind == BookKind::Folder)
}

/// What was found in a folder where a moved book may be.
struct Candidate {
    path: PathBuf,
    /// The file name, lowercase.
    name: String,
    is_dir: bool,
    len: u64,
}

/// Lists `dirs`, at most [`MAX_SCANNED`] entries each.
fn scan(dirs: &[PathBuf]) -> Vec<Candidate> {
    let mut out = Vec::new();
    for dir in dirs {
        let Ok(read) = std::fs::read_dir(dir) else { continue };
        for entry in read.flatten().take(MAX_SCANNED) {
            let Some(name) = entry.file_name().to_str().map(str::to_lowercase) else { continue };
            let Ok(meta) = entry.metadata() else { continue };
            out.push(Candidate { path: entry.path(), name, is_dir: meta.is_dir(), len: meta.len() });
        }
    }
    out
}

/// A file or folder with the book's name directly inside one of `dirs`. The size
/// must match when it is known. Only a single candidate counts: a guess between
/// two would silently open the wrong book.
pub fn find_moved(book: &Book, dirs: &[PathBuf]) -> Option<PathBuf> {
    find_in(book, &scan(dirs))
}

fn find_in(book: &Book, listing: &[Candidate]) -> Option<PathBuf> {
    let name = book.path.file_name()?.to_str()?.to_lowercase();
    let mut found: Option<&PathBuf> = None;
    for c in listing {
        if c.name != name || !matches_kind(book.kind, c.is_dir) {
            continue;
        }
        if let (Some(want), false) = (book.size, c.is_dir)
            && c.len != want
        {
            continue;
        }
        if c.path == book.path || found == Some(&c.path) {
            continue;
        }
        if found.is_some() {
            return None;
        }
        found = Some(&c.path);
    }
    found.cloned()
}

/// Whether `path` is a plausible place to keep a book: absolute, no `..`.
pub fn usable_path(path: &Path) -> bool {
    path.is_absolute() && !path.components().any(|c| matches!(c, std::path::Component::ParentDir))
}

/// What a book stands for in a My Manga entry: one chapter or one volume.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Marker {
    Chapter(u32),
    Volume(u32),
}

/// Reads "chapter 12", "ch. 12", "cap 12" (a chapter) or "vol 3", "volume 3",
/// "tomo 3", "v3" (a volume) from the title of a book. A title with both
/// ("Vol 2 Ch 14") counts as the chapter. `None` when no number follows a
/// keyword: a bare number in a title could be a year or a series name.
pub fn marker(title: &str) -> Option<Marker> {
    const CHAPTER: [&str; 7] = ["chapter", "cap", "capitulo", "capítulo", "chapitre", "kapitel", "ch"];
    const VOLUME: [&str; 7] = ["volume", "volumen", "vol", "tomo", "tome", "band", "v"];
    let lower = title.to_lowercase();
    let chars: Vec<char> = lower.chars().collect();
    let (mut chapter, mut volume) = (None, None);
    let mut i = 0;
    while i < chars.len() {
        let start_ok = i == 0 || !chars[i - 1].is_alphanumeric();
        if start_ok && chars[i].is_alphabetic() {
            let mut j = i;
            while j < chars.len() && chars[j].is_alphabetic() {
                j += 1;
            }
            let word: String = chars[i..j].iter().collect();
            let mut k = j;
            while k < chars.len() && matches!(chars[k], ' ' | '.' | '#' | '_' | '-') {
                k += 1;
            }
            let mut end = k;
            while end < chars.len() && chars[end].is_ascii_digit() {
                end += 1;
            }
            if end > k && end - k <= 5 {
                let n: u32 = chars[k..end].iter().collect::<String>().parse().unwrap_or(0);
                if n > 0 {
                    if CHAPTER.contains(&word.as_str()) {
                        chapter = chapter.or(Some(n));
                    } else if VOLUME.contains(&word.as_str()) {
                        volume = volume.or(Some(n));
                    }
                }
            }
            i = j;
        } else {
            i += 1;
        }
    }
    chapter.map(Marker::Chapter).or(volume.map(Marker::Volume))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(path: &Path, kind: BookKind, size: Option<u64>) -> Book {
        Book {
            id: 1,
            path: path.to_owned(),
            kind,
            title: "t".into(),
            pages: 10,
            last_page: 3,
            mode: None,
            link: None,
            size,
            added_at: 0,
            opened_at: 0,
        }
    }

    #[test]
    fn present_missing_and_moved_files_are_told_apart() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("a"), dir.path().join("b"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        let file = old.join("Vol1.cbz");
        std::fs::write(&file, b"12345").unwrap();
        let b = book(&file, BookKind::Archive, Some(5));
        assert_eq!(status(&b, &[]), Status::Present);

        std::fs::rename(&file, new.join("vol1.CBZ")).unwrap();
        assert_eq!(status(&b, &[]), Status::Missing);
        assert_eq!(status(&b, std::slice::from_ref(&new)), Status::Moved(new.join("vol1.CBZ")));
        // The same name with another size is another file.
        assert_eq!(status(&book(&file, BookKind::Archive, Some(9)), &[new]), Status::Missing);
    }

    #[test]
    fn an_ambiguous_move_is_not_guessed() {
        let dir = tempfile::tempdir().unwrap();
        let (x, y) = (dir.path().join("x"), dir.path().join("y"));
        for d in [&x, &y] {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(d.join("v.cbz"), b"1").unwrap();
        }
        let b = book(&dir.path().join("v.cbz"), BookKind::Archive, None);
        assert_eq!(status(&b, &[x.clone(), y]), Status::Missing);
        assert_eq!(status(&b, &[x.clone(), x.clone()]), Status::Moved(x.join("v.cbz")));
    }

    #[test]
    fn folders_and_files_do_not_stand_in_for_each_other() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("v");
        std::fs::write(&p, b"x").unwrap();
        assert_eq!(status(&book(&p, BookKind::Folder, None), &[]), Status::Missing);
        std::fs::remove_file(&p).unwrap();
        std::fs::create_dir(&p).unwrap();
        assert_eq!(status(&book(&p, BookKind::Folder, None), &[]), Status::Present);
        assert_eq!(status(&book(&p, BookKind::Archive, None), &[]), Status::Missing);
    }

    #[test]
    fn report_lists_every_book() {
        let dir = tempfile::tempdir().unwrap();
        let mut gone = book(&dir.path().join("none.cbz"), BookKind::Archive, None);
        gone.id = 2;
        let r = report(&[book(dir.path(), BookKind::Folder, None), gone], &[]);
        assert_eq!(r, [(1, Status::Present), (2, Status::Missing)]);
    }

    #[test]
    fn many_missing_books_are_all_found_in_one_listing() {
        let old = tempfile::tempdir().unwrap();
        let new = tempfile::tempdir().unwrap();
        let mut books = Vec::new();
        for i in 0..300 {
            std::fs::write(new.path().join(format!("b{i}.cbz")), b"x").unwrap();
            let mut b = book(&old.path().join(format!("b{i}.cbz")), BookKind::Archive, Some(1));
            b.id = i + 1;
            books.push(b);
        }
        // One that is nowhere, and a name that two folders share is not guessed.
        let mut lost = book(&old.path().join("lost.cbz"), BookKind::Archive, None);
        lost.id = 999;
        books.push(lost);
        let r = report(&books, &[new.path().to_owned(), old.path().to_owned()]);
        assert_eq!(r.len(), 301);
        for (id, status) in &r[..300] {
            assert_eq!(*status, Status::Moved(new.path().join(format!("b{}.cbz", id - 1))));
        }
        assert_eq!(r[300].1, Status::Missing);
    }

    #[test]
    fn finished_and_paths() {
        let mut b = book(Path::new("/x"), BookKind::Archive, None);
        assert!(!b.finished());
        b.last_page = 9;
        assert!(b.finished());
        assert!(!usable_path(Path::new("rel/a.cbz")));
        assert!(!usable_path(&std::env::temp_dir().join("..").join("a")));
        assert!(usable_path(&std::env::temp_dir().join("a.cbz")));
        assert_eq!(BookKind::from_key("folder"), Some(BookKind::Folder));
        assert_eq!(BookKind::from_key("x"), None);
    }

    #[test]
    fn titles_say_which_chapter_or_volume_they_are() {
        use Marker::{Chapter, Volume};
        for (t, m) in [
            ("Saltmarsh Chapter 12", Some(Chapter(12))),
            ("Saltmarsh - Ch. 7", Some(Chapter(7))),
            ("Saltmarsh Cap 003", Some(Chapter(3))),
            ("Saltmarsh vol 1", Some(Volume(1))),
            ("Saltmarsh Tomo 04", Some(Volume(4))),
            ("Saltmarsh v02", Some(Volume(2))),
            ("Saltmarsh Vol 2 Ch 14", Some(Chapter(14))),
            ("Saltmarsh 2024", None),
            ("Saltmarsh", None),
            ("Chapter", None),
            ("Chapter 0", None),
            ("Reverse 5", None),
            ("Chapter 123456", None),
        ] {
            assert_eq!(marker(t), m, "{t}");
        }
    }
}
