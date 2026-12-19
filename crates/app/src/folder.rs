//! Reading a folder of page images as a book.
//!
//! Same shape as [`crate::cbz`]: a [`Book`] with page names in reading order and a
//! way to read one page. The folder is untrusted: only plain image files directly
//! inside it count (no subfolders, links or hidden files), and the counts and
//! sizes are limited like in an archive.

use std::path::Path;

use crate::cbz::{self, Book, Error, MAX_ENTRIES, MAX_PAGE_BYTES, MAX_TOTAL_BYTES};

const IMAGE_EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];

/// A plain file name that is an image: no separators, not hidden.
fn is_page_name(name: &str) -> bool {
    if name.is_empty() || name.starts_with('.') || name.contains(['/', '\\', '\0']) {
        return false;
    }
    name.rsplit_once('.').is_some_and(|(_, e)| IMAGE_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Lists the pages of the folder at `path`.
pub fn open(path: &Path) -> Result<Book, Error> {
    let read = std::fs::read_dir(path).map_err(|e| Error::Open(e.to_string()))?;
    let mut pages = Vec::new();
    let mut total = 0u64;
    for (seen, entry) in read.flatten().enumerate() {
        if seen >= MAX_ENTRIES {
            return Err(Error::TooManyEntries);
        }
        let Ok(name) = entry.file_name().into_string() else { continue };
        // `DirEntry::metadata` does not follow links, so a link is not a file here.
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() || !is_page_name(&name) {
            continue;
        }
        total = total.saturating_add(meta.len());
        if total > MAX_TOTAL_BYTES {
            return Err(Error::TooLarge);
        }
        pages.push(name);
    }
    if pages.is_empty() {
        return Err(Error::Empty);
    }
    pages.sort_by(|a, b| cbz::natural(a, b));
    Ok(Book { path: path.to_owned(), pages })
}

/// The bytes of one page, never more than [`MAX_PAGE_BYTES`] of them.
pub fn read_page(path: &Path, name: &str) -> Result<Vec<u8>, Error> {
    use std::io::Read;
    if !is_page_name(name) {
        return Err(Error::OutOfRange);
    }
    let file = path.join(name);
    let page = |e: std::io::Error| Error::Page(e.to_string());
    let meta = std::fs::symlink_metadata(&file).map_err(page)?;
    if !meta.is_file() {
        return Err(Error::OutOfRange);
    }
    if meta.len() > MAX_PAGE_BYTES {
        return Err(Error::TooLarge);
    }
    let mut bytes = Vec::with_capacity(usize::try_from(meta.len()).unwrap_or(0));
    std::fs::File::open(&file)
        .map_err(page)?
        .take(MAX_PAGE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(page)?;
    if bytes.len() as u64 > MAX_PAGE_BYTES {
        return Err(Error::TooLarge);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_only_plain_images_in_natural_order() {
        let dir = tempfile::tempdir().unwrap();
        for n in ["p10.png", "p2.PNG", "p1.jpg", ".hidden.png", "notes.txt", "noext"] {
            std::fs::write(dir.path().join(n), b"x").unwrap();
        }
        std::fs::create_dir(dir.path().join("sub.png")).unwrap();
        let book = open(dir.path()).unwrap();
        assert_eq!(book.pages, ["p1.jpg", "p2.PNG", "p10.png"]);
        assert_eq!(read_page(dir.path(), "p2.PNG").unwrap(), b"x");
    }

    #[test]
    fn empty_or_missing_folders_fail() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(open(dir.path()), Err(Error::Empty));
        assert!(matches!(open(&dir.path().join("nope")), Err(Error::Open(_))));
    }

    #[test]
    fn page_names_cannot_leave_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.png"), b"x").unwrap();
        for bad in ["../a.png", "sub/a.png", "..\\a.png", "/a.png", ".a.png", "a.txt", ""] {
            assert_eq!(read_page(dir.path(), bad), Err(Error::OutOfRange), "{bad}");
        }
        // A folder named like an image is not a page.
        std::fs::create_dir(dir.path().join("d.png")).unwrap();
        assert_eq!(read_page(dir.path(), "d.png"), Err(Error::OutOfRange));
    }
}
