//! Reading comic archives (CBZ) from disk, entirely in memory.
//!
//! A CBZ is untrusted input. Nothing is extracted to disk; the entry names are
//! checked, the number of entries and the sizes are limited, and what is not an
//! image is ignored. CBR lives in [`crate::cbr`]; PDF and EPUB can come later behind
//! the same [`Book`] shape: a list of page names and a way to read one page.

use std::cmp::Ordering;
use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};

use eframe::egui::ColorImage;
use image::imageops::FilterType;

/// Entries in the archive, images or not.
pub const MAX_ENTRIES: usize = 10_000;
/// One page, once uncompressed.
pub const MAX_PAGE_BYTES: u64 = 64 * 1024 * 1024;
/// All pages together, as the archive declares them.
pub const MAX_TOTAL_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Pixels on the longest side of a decoded page; larger ones are shrunk.
pub const MAX_SIDE: u32 = 4096;
/// The archive file itself.
const MAX_FILE: u64 = 4 * 1024 * 1024 * 1024;
const IMAGE_EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The file could not be opened or is not a supported archive.
    Open(String),
    TooManyEntries,
    TooLarge,
    /// The archive holds no image.
    Empty,
    /// The page number does not exist.
    OutOfRange,
    /// The page could not be read or decoded.
    Page(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Open(e) | Self::Page(e) => f.write_str(e),
            Self::TooManyEntries => f.write_str("too many entries"),
            Self::TooLarge => f.write_str("too large"),
            Self::Empty => f.write_str("no pages"),
            Self::OutOfRange => f.write_str("page out of range"),
        }
    }
}

/// An opened archive: where it is and its pages in reading order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Book {
    pub path: PathBuf,
    pub pages: Vec<String>,
}

impl Book {
    pub fn title(&self) -> String {
        self.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
    }
}

/// Whether `path` is a RAR archive (`.cbr`, `.rar`), by extension.
fn is_rar(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("cbr") || e.eq_ignore_ascii_case("rar"))
}

/// Opens a comic of any supported format, chosen by extension.
pub fn open_book(path: &Path) -> Result<Book, Error> {
    if is_rar(path) { crate::cbr::open(path) } else { open(path) }
}

/// Reads one page of a comic of any supported format.
pub fn read_book_page(path: &Path, name: &str) -> Result<Vec<u8>, Error> {
    if is_rar(path) { crate::cbr::read_page(path, name) } else { read_page(path, name) }
}

/// Lists the pages of the archive at `path`.
pub fn open(path: &Path) -> Result<Book, Error> {
    let file = std::fs::File::open(path).map_err(|e| Error::Open(e.to_string()))?;
    let len = file.metadata().map_err(|e| Error::Open(e.to_string()))?.len();
    if len > MAX_FILE {
        return Err(Error::TooLarge);
    }
    let mut zip =
        zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(|e| Error::Open(e.to_string()))?;
    if zip.len() > MAX_ENTRIES {
        return Err(Error::TooManyEntries);
    }
    let mut pages = Vec::new();
    let mut total = 0u64;
    for i in 0..zip.len() {
        let Ok(entry) = zip.by_index_raw(i) else { continue };
        if entry.is_dir() || entry.encrypted() {
            continue;
        }
        let Ok(name) = entry.name() else { continue };
        if !is_page_name(&name) || entry.enclosed_name().is_none() {
            continue;
        }
        total = total.saturating_add(entry.size());
        if total > MAX_TOTAL_BYTES {
            return Err(Error::TooLarge);
        }
        pages.push(name.into_owned());
    }
    if pages.is_empty() {
        return Err(Error::Empty);
    }
    pages.sort_by(|a, b| natural(a, b));
    pages.dedup();
    Ok(Book { path: path.to_owned(), pages })
}

/// The bytes of one page, never more than [`MAX_PAGE_BYTES`] of them.
pub fn read_page(path: &Path, name: &str) -> Result<Vec<u8>, Error> {
    if !is_page_name(name) {
        return Err(Error::OutOfRange);
    }
    let file = std::fs::File::open(path).map_err(|e| Error::Page(e.to_string()))?;
    let mut zip =
        zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(|e| Error::Page(e.to_string()))?;
    let entry = zip.by_name(name).map_err(|e| Error::Page(e.to_string()))?;
    if entry.size() > MAX_PAGE_BYTES {
        return Err(Error::TooLarge);
    }
    // The declared size can lie, so the read is bounded too.
    let mut bytes = Vec::with_capacity(usize::try_from(entry.size()).unwrap_or(0));
    entry.take(MAX_PAGE_BYTES + 1).read_to_end(&mut bytes).map_err(|e| Error::Page(e.to_string()))?;
    if bytes.len() as u64 > MAX_PAGE_BYTES {
        return Err(Error::TooLarge);
    }
    Ok(bytes)
}

/// Decodes a page, shrinking it to fit a texture.
pub fn decode(bytes: &[u8]) -> Result<ColorImage, Error> {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(20_000);
    limits.max_image_height = Some(20_000);
    limits.max_alloc = Some(512 * 1024 * 1024);
    let mut reader =
        image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(page_error)?;
    reader.limits(limits);
    let mut img = reader.decode().map_err(page_error)?;
    if img.width().max(img.height()) > MAX_SIDE {
        img = img.resize(MAX_SIDE, MAX_SIDE, FilterType::Triangle);
    }
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Ok(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

fn page_error(e: impl fmt::Display) -> Error {
    Error::Page(e.to_string())
}

/// An image that belongs in the book: not hidden, not metadata, no way out of the archive.
pub(crate) fn is_page_name(name: &str) -> bool {
    if name.is_empty() || name.contains('\\') || name.contains('\0') || name.starts_with('/') {
        return false;
    }
    let mut parts = name.split('/');
    let last = parts.next_back().unwrap_or_default();
    if last.starts_with('.') || parts.any(|p| p == ".." || p == "__MACOSX" || p.starts_with('.')) {
        return false;
    }
    if last == ".." {
        return false;
    }
    let ext = last.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    ext.is_some_and(|e| IMAGE_EXTENSIONS.contains(&e.as_str()))
}

/// "page2" before "page10"; letters ignore case.
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let (n, m) = (digits(&mut a), digits(&mut b));
                let (n, m) = (n.trim_start_matches('0'), m.trim_start_matches('0'));
                let order = n.len().cmp(&m.len()).then_with(|| n.cmp(m));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                let order = x.to_lowercase().cmp(y.to_lowercase());
                if order != Ordering::Equal {
                    return order;
                }
                a.next();
                b.next();
            }
        }
    }
}

fn digits(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut out = String::new();
    while let Some(c) = chars.next_if(char::is_ascii_digit) {
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use zip::write::SimpleFileOptions;

    use super::*;

    fn png() -> Vec<u8> {
        let mut out = Vec::new();
        let img = image::RgbaImage::from_pixel(3, 2, image::Rgba([255, 0, 0, 255]));
        img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
        out
    }

    fn archive(dir: &Path, entries: &[(&str, &[u8])]) -> PathBuf {
        let path = dir.join("book.cbz");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        for (name, data) in entries {
            zip.start_file(
                *name,
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
        path
    }

    #[test]
    fn natural_order_counts_numbers_by_value() {
        let mut v = ["p10.png", "p2.png", "P1.png", "p02b.png", "p002a.png", "a/p3.png"];
        v.sort_by(|a, b| natural(a, b));
        assert_eq!(v, ["a/p3.png", "P1.png", "p2.png", "p002a.png", "p02b.png", "p10.png"]);
        // A huge number must not overflow.
        assert_eq!(natural("x99999999999999999999999.png", "x1.png"), Ordering::Greater);
    }

    #[test]
    fn pages_come_in_natural_order_and_only_images() {
        let dir = tempfile::tempdir().unwrap();
        let img = png();
        let path = archive(
            dir.path(),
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
        let image = decode(&read_page(&path, "ch/2.PNG").unwrap()).unwrap();
        assert_eq!(image.resolution(), [3, 2]);
    }

    #[test]
    fn hostile_names_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let img = png();
        let path = archive(
            dir.path(),
            &[
                ("../evil.png", &img),
                ("a/../../evil.png", &img),
                ("/abs.png", &img),
                ("C:\\x\\y.png", &img),
                ("__MACOSX/1.png", &img),
                ("._1.png", &img),
                ("ok.png", &img),
            ],
        );
        assert_eq!(open(&path).unwrap().pages, ["ok.png"]);
        assert_eq!(read_page(&path, "../evil.png"), Err(Error::OutOfRange));
    }

    #[test]
    fn archives_without_images_and_bad_files_are_errors() {
        let dir = tempfile::tempdir().unwrap();
        let path = archive(dir.path(), &[("a.txt", b"x")]);
        assert_eq!(open(&path), Err(Error::Empty));
        let bad = dir.path().join("bad.cbz");
        std::fs::write(&bad, b"not a zip").unwrap();
        assert!(matches!(open(&bad), Err(Error::Open(_))));
        assert!(matches!(open(&dir.path().join("missing.cbz")), Err(Error::Open(_))));
    }

    #[test]
    fn too_many_entries_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("many.cbz");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for i in 0..=MAX_ENTRIES {
            zip.start_file(format!("{i}.png"), options).unwrap();
        }
        zip.finish().unwrap();
        assert_eq!(open(&path), Err(Error::TooManyEntries));
    }

    #[test]
    fn a_missing_or_broken_page_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = archive(dir.path(), &[("1.png", b"not an image")]);
        assert!(matches!(read_page(&path, "2.png"), Err(Error::Page(_))));
        let bytes = read_page(&path, "1.png").unwrap();
        assert!(matches!(decode(&bytes), Err(Error::Page(_))));
    }
}
