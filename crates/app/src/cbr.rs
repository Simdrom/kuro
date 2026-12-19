//! Reading comic archives (CBR) from disk, entirely in memory.
//!
//! Same contract and same safety rules as [`crate::cbz`]: nothing is extracted
//! to disk, names are filtered the same way, and entries and sizes are limited.
//! The RAR format is read by `rars`, a pure Rust reader; decoding of one page
//! (which can mean decoding the pages before it, in a solid archive) is bounded
//! by the same page and total limits.

use std::path::Path;

use rars::{ArchiveReadOptions, ArchiveReader};

use crate::cbz::{self, Book, Error, MAX_ENTRIES, MAX_PAGE_BYTES, MAX_TOTAL_BYTES};

/// The archive file itself.
const MAX_FILE: u64 = 4 * 1024 * 1024 * 1024;
/// Largest dictionary a RAR 5+ member may ask us to allocate.
const MAX_DICTIONARY: u64 = 512 * 1024 * 1024;
/// Memory the decoder may use for its working buffers.
const MAX_WORKSPACE: u64 = 1024 * 1024 * 1024;
/// Headers besides the entries: main, end and the like.
const EXTRA_HEADERS: u64 = 16;

fn limits() -> ArchiveReadOptions<'static> {
    ArchiveReadOptions::new()
        .with_max_header_count(MAX_ENTRIES as u64 + EXTRA_HEADERS)
        .with_max_member_output_bytes(MAX_PAGE_BYTES)
        // Solid predecessors are decoded and discarded, and count here.
        .with_max_total_output_bytes(MAX_TOTAL_BYTES)
        .with_max_rar50_dictionary_bytes(MAX_DICTIONARY)
        .with_max_reader_workspace_bytes(MAX_WORKSPACE)
}

/// The name of a member as the page filter sees it.
///
/// RAR 1.x to 4.x made on Windows store folders as `a\b.png`, which the shared
/// filter refuses (a backslash in a ZIP or RAR 5 name is a plain character, and
/// on the way to a path it is how names escape a folder). For those older formats
/// the backslash is the separator, so it is turned into `/` and the usual rules
/// then apply: `..`, a leading separator, hidden parts and the rest are still
/// refused, and so is a drive letter. Nothing is ever written to disk by name.
fn page_name(meta: &rars::ArchiveMemberMeta) -> String {
    let name = meta.name_lossy();
    if meta.family == rars::ArchiveFamily::Rar50Plus {
        return name;
    }
    legacy_name(&name)
}

fn legacy_name(name: &str) -> String {
    let drive = name.as_bytes().get(1) == Some(&b':');
    if drive || name.split(['/', '\\']).any(|p| p.contains(':')) {
        // Left as it is: the backslash keeps it out, and without one it is not a page either.
        return format!("\0{name}");
    }
    name.replace('\\', "/")
}

fn parse(path: &Path, wrap: fn(String) -> Error) -> Result<rars::Archive, Error> {
    let len = std::fs::metadata(path).map_err(|e| wrap(e.to_string()))?.len();
    if len > MAX_FILE {
        return Err(Error::TooLarge);
    }
    ArchiveReader::read_path_with_options(path, limits()).map_err(|e| wrap(e.to_string()))
}

/// Lists the pages of the archive at `path`.
pub fn open(path: &Path) -> Result<Book, Error> {
    let archive = parse(path, Error::Open)?;
    let mut pages = Vec::new();
    let (mut entries, mut total) = (0usize, 0u64);
    for member in archive.members() {
        entries += 1;
        if entries > MAX_ENTRIES {
            return Err(Error::TooManyEntries);
        }
        let meta = &member.meta;
        if !meta.has_payload() || meta.is_redirection || meta.is_encrypted {
            continue;
        }
        if meta.is_split_before || meta.is_split_after {
            continue;
        }
        let name = page_name(meta);
        if !cbz::is_page_name(&name) {
            continue;
        }
        total = total.saturating_add(meta.unpacked_size);
        if total > MAX_TOTAL_BYTES {
            return Err(Error::TooLarge);
        }
        pages.push(name);
    }
    if pages.is_empty() {
        return Err(Error::Empty);
    }
    pages.sort_by(|a, b| cbz::natural(a, b));
    pages.dedup();
    Ok(Book { path: path.to_owned(), pages })
}

/// The bytes of one page, never more than [`MAX_PAGE_BYTES`] of them.
pub fn read_page(path: &Path, name: &str) -> Result<Vec<u8>, Error> {
    if !cbz::is_page_name(name) {
        return Err(Error::OutOfRange);
    }
    let archive = parse(path, Error::Page)?;
    // Duplicate names: the last one wins, as in `read_member`.
    let found = archive
        .members()
        .enumerate()
        .filter(|(_, m)| {
            let meta = &m.meta;
            meta.has_payload()
                && !meta.is_redirection
                && !meta.is_encrypted
                && !meta.is_split_before
                && !meta.is_split_after
                && page_name(meta) == name
        })
        .last();
    let Some((index, member)) = found else {
        return Err(Error::Page("page not found".into()));
    };
    if member.meta.unpacked_size > MAX_PAGE_BYTES {
        return Err(Error::TooLarge);
    }
    let bytes = archive
        .read_member_at_with_options(index, limits())
        .map_err(|e| Error::Page(e.to_string()))?
        .ok_or_else(|| Error::Page("page not found".into()))?;
    if bytes.len() as u64 > MAX_PAGE_BYTES {
        return Err(Error::TooLarge);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use rars::{ArchiveVersion, Builder};

    use super::*;

    fn png() -> Vec<u8> {
        let mut out = Vec::new();
        let img = image::RgbaImage::from_pixel(3, 2, image::Rgba([255, 0, 0, 255]));
        img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
        out
    }

    fn archive(
        dir: &Path,
        version: ArchiveVersion,
        solid: bool,
        entries: &[(&str, &[u8])],
    ) -> std::path::PathBuf {
        let mut builder = Builder::new(version).solid(solid);
        for (name, data) in entries {
            builder.add_bytes(name.as_bytes().to_vec(), data.to_vec(), None, None).unwrap();
        }
        let path = dir.join("book.cbr");
        std::fs::write(&path, builder.to_bytes().unwrap()).unwrap();
        path
    }

    #[test]
    fn pages_come_in_natural_order_and_only_images() {
        let img = png();
        for version in [ArchiveVersion::Rar29, ArchiveVersion::Rar50] {
            for solid in [false, true] {
                let dir = tempfile::tempdir().unwrap();
                let path = archive(
                    dir.path(),
                    version,
                    solid,
                    &[
                        ("ch/10.png", &img),
                        ("ch/2.PNG", &img),
                        ("ch/1.jpg", &img),
                        ("ComicInfo.xml", b"<x/>"),
                        ("notes.txt", b"hi"),
                    ],
                );
                let book = open(&path).unwrap();
                assert_eq!(book.pages, ["ch/1.jpg", "ch/2.PNG", "ch/10.png"]);
                assert_eq!(book.title(), "book");
                let bytes = read_page(&path, "ch/10.png").unwrap();
                assert_eq!(bytes, img);
                assert_eq!(cbz::decode(&bytes).unwrap().resolution(), [3, 2]);
            }
        }
    }

    #[test]
    fn hidden_and_metadata_entries_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let img = png();
        let path = archive(
            dir.path(),
            ArchiveVersion::Rar50,
            false,
            &[("__MACOSX/1.png", &img), ("._1.png", &img), (".hidden/2.png", &img), ("ok.png", &img)],
        );
        assert_eq!(open(&path).unwrap().pages, ["ok.png"]);
        assert_eq!(read_page(&path, "../evil.png"), Err(Error::OutOfRange));
        assert_eq!(read_page(&path, "C:\\x.png"), Err(Error::OutOfRange));
        assert_eq!(read_page(&path, "/abs.png"), Err(Error::OutOfRange));
        assert!(matches!(read_page(&path, "__MACOSX/1.png"), Err(Error::OutOfRange)));
    }

    #[test]
    fn folders_made_on_windows_keep_their_pages() {
        let img = png();
        {
            let version = ArchiveVersion::Rar29;
            let dir = tempfile::tempdir().unwrap();
            let path = archive(
                dir.path(),
                version,
                false,
                &[("ch2\\10.png", &img), ("ch2\\2.png", &img), ("flat.png", &img)],
            );
            let book = open(&path).unwrap();
            assert_eq!(book.pages, ["ch2/2.png", "ch2/10.png", "flat.png"]);
            assert_eq!(read_page(&path, "ch2/10.png").unwrap(), img);
            // The raw name does not open anything: only the normalized one is a page.
            assert_eq!(read_page(&path, "ch2\\10.png"), Err(Error::OutOfRange));
        }
    }

    #[test]
    fn hostile_legacy_names_stay_out_after_the_backslash_is_a_separator() {
        for bad in [
            "..\\evil.png",
            "a\\..\\..\\evil.png",
            "\\abs.png",
            "\\\\server\\share\\1.png",
            "C:\\x\\y.png",
            "C:x.png",
            "c:/x.png",
            "dir\\.hidden\\1.png",
            "__MACOSX\\1.png",
            "a\\b\\.png",
            "a\\\0b.png",
        ] {
            assert!(!cbz::is_page_name(&legacy_name(bad)), "{bad:?} -> {:?}", legacy_name(bad));
        }
        assert_eq!(legacy_name("ch2\\10.png"), "ch2/10.png");
        assert_eq!(legacy_name("a/b\\c.png"), "a/b/c.png");
    }
    #[test]
    fn a_backslash_in_a_modern_name_is_not_a_separator() {
        let img = png();
        let dir = tempfile::tempdir().unwrap();
        let path = archive(dir.path(), ArchiveVersion::Rar50, false, &[("a\\1.png", &img), ("ok.png", &img)]);
        assert_eq!(open(&path).unwrap().pages, ["ok.png"]);
    }
    #[test]
    fn archives_without_images_and_bad_files_are_errors() {
        let dir = tempfile::tempdir().unwrap();
        let path = archive(dir.path(), ArchiveVersion::Rar50, false, &[("a.txt", b"x")]);
        assert_eq!(open(&path), Err(Error::Empty));
        let bad = dir.path().join("bad.cbr");
        std::fs::write(&bad, b"not a rar").unwrap();
        assert!(matches!(open(&bad), Err(Error::Open(_))));
        assert!(matches!(open(&dir.path().join("missing.cbr")), Err(Error::Open(_))));
    }

    #[test]
    fn too_many_entries_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let mut builder = Builder::new(ArchiveVersion::Rar50).store(true);
        for i in 0..=MAX_ENTRIES {
            builder.add_bytes(format!("{i}.png").into_bytes(), Vec::new(), None, None).unwrap();
        }
        let path = dir.path().join("many.cbr");
        std::fs::write(&path, builder.to_bytes().unwrap()).unwrap();
        assert!(matches!(open(&path), Err(Error::TooManyEntries)));
    }

    #[test]
    fn a_missing_or_broken_page_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = archive(dir.path(), ArchiveVersion::Rar50, false, &[("1.png", b"not an image")]);
        assert!(matches!(read_page(&path, "2.png"), Err(Error::Page(_))));
        let bytes = read_page(&path, "1.png").unwrap();
        assert!(matches!(cbz::decode(&bytes), Err(Error::Page(_))));
    }

    #[test]
    fn a_truncated_archive_does_not_panic() {
        let dir = tempfile::tempdir().unwrap();
        let path = archive(dir.path(), ArchiveVersion::Rar50, false, &[("1.png", &png())]);
        let full = std::fs::read(&path).unwrap();
        for cut in [10, full.len() / 2, full.len() - 3] {
            std::fs::write(&path, &full[..cut]).unwrap();
            let _ = open(&path);
            let _ = read_page(&path, "1.png");
        }
    }
}
