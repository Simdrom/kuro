//! Reading image-based EPUB books (manga and comics with fixed layout) from disk,
//! entirely in memory.
//!
//! An EPUB is a ZIP, so the page images are read exactly like those of a CBZ
//! ([`crate::cbz::read_page`]: same name filter, same size limits, nothing is
//! extracted to disk). What differs is the order and the choice of pages: they
//! come from the book's own reading order, the *spine* of the package (OPF)
//! document, never from sorting the file names. Each spine item is either an
//! image or a (X)HTML page whose `<img>`/`<image>` is the picture of that page.
//!
//! A book that is mostly text (a novel) is refused with [`Error::TextOnly`]: this
//! is not a text renderer. Everything read from the file is untrusted: the XML is
//! parsed by `roxmltree` (no external entities, node and entity limits), each
//! document and all documents together are size-limited, and every path a
//! document names is resolved inside the archive or ignored.

use std::collections::HashSet;
use std::io::Read;
use std::path::Path;

use crate::cbz::{self, Book, Error, MAX_ENTRIES, MAX_FILE, MAX_TOTAL_BYTES};

/// One XML document (container, package or page).
const MAX_XML: u64 = 4 * 1024 * 1024;
/// All the XML documents read from one book.
const MAX_XML_TOTAL: u64 = 64 * 1024 * 1024;
/// Elements in one XML document.
const MAX_NODES: u32 = 200_000;
const CONTAINER: &str = "META-INF/container.xml";

/// Lists the pages of the EPUB at `path`, in spine order.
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
    let mut names = HashSet::new();
    let mut total = 0u64;
    for i in 0..zip.len() {
        let Ok(entry) = zip.by_index_raw(i) else { continue };
        if entry.is_dir() || entry.encrypted() || entry.enclosed_name().is_none() {
            continue;
        }
        let Ok(name) = entry.name() else { continue };
        total = total.saturating_add(entry.size());
        if total > MAX_TOTAL_BYTES {
            return Err(Error::TooLarge);
        }
        names.insert(name.into_owned());
    }
    let mut xml = Xml { zip, budget: MAX_XML_TOTAL };

    let container = xml.read(CONTAINER)?.ok_or_else(|| not_epub("no META-INF/container.xml"))?;
    let package = package_path(&container)?;
    if !names.contains(&package) {
        return Err(not_epub("the package document is missing"));
    }
    let opf = xml.read(&package)?.ok_or_else(|| not_epub("the package document is missing"))?;
    let spine = spine(&opf)?;
    let base = parent(&package);

    let (mut pages, mut seen) = (Vec::new(), HashSet::new());
    let (mut image_docs, mut text_docs) = (0usize, 0usize);
    for item in spine {
        let Some(name) = resolve(base, &item.href) else { continue };
        if !names.contains(&name) {
            continue;
        }
        let found = if item.is_image() {
            vec![name]
        } else if item.is_document() {
            let Some(doc) = xml.read(&name)? else { continue };
            document_images(&doc, parent(&name)).into_iter().filter(|n| names.contains(n)).collect()
        } else {
            continue;
        };
        let before = pages.len();
        for image in found {
            if cbz::is_page_name(&image) && seen.insert(image.clone()) {
                pages.push(image);
            }
        }
        if pages.len() > before {
            image_docs += 1;
        } else {
            text_docs += 1;
        }
    }
    if pages.is_empty() {
        return Err(if text_docs > 0 { Error::TextOnly } else { Error::Empty });
    }
    // A few text pages (a colophon, a table of contents) are normal in a comic;
    // a book that is mostly text with some pictures is not one.
    if text_docs > image_docs {
        return Err(Error::TextOnly);
    }
    Ok(Book { path: path.to_owned(), pages })
}

/// The bytes of one page: the image entry, never more than [`cbz::MAX_PAGE_BYTES`].
pub fn read_page(path: &Path, name: &str) -> Result<Vec<u8>, Error> {
    cbz::read_page(path, name)
}

fn not_epub(why: &str) -> Error {
    Error::Open(format!("not a usable EPUB: {why}"))
}

/// The ZIP, read for XML documents with a budget.
struct Xml {
    zip: zip::ZipArchive<std::io::BufReader<std::fs::File>>,
    budget: u64,
}

impl Xml {
    /// The text of an entry, or `None` when it is not there. Too big is an error.
    fn read(&mut self, name: &str) -> Result<Option<String>, Error> {
        let Ok(entry) = self.zip.by_name(name) else { return Ok(None) };
        if entry.size() > MAX_XML {
            return Err(Error::TooLarge);
        }
        let mut bytes = Vec::new();
        // The declared size can lie, so the read is bounded too.
        entry.take(MAX_XML + 1).read_to_end(&mut bytes).map_err(|e| Error::Open(e.to_string()))?;
        let len = bytes.len() as u64;
        if len > MAX_XML || len > self.budget {
            return Err(Error::TooLarge);
        }
        self.budget -= len;
        let text = String::from_utf8(bytes).map_err(|_| not_epub("an XML document is not UTF-8"))?;
        Ok(Some(text.trim_start_matches('\u{feff}').to_owned()))
    }
}

fn parse(text: &str) -> Result<roxmltree::Document<'_>, Error> {
    let options = roxmltree::ParsingOptions { allow_dtd: true, nodes_limit: MAX_NODES, ..Default::default() };
    roxmltree::Document::parse_with_options(text, options).map_err(|e| not_epub(&e.to_string()))
}

/// The path of the package document, from `container.xml`.
fn package_path(container: &str) -> Result<String, Error> {
    let doc = parse(container)?;
    let path = doc
        .descendants()
        .filter(|n| n.has_tag_name("rootfile"))
        .find_map(|n| n.attribute("full-path"))
        .ok_or_else(|| not_epub("container.xml names no package document"))?;
    resolve("", path).ok_or_else(|| not_epub("the package document has a bad path"))
}

/// An item of the spine, with what the manifest says about it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Item {
    href: String,
    media_type: String,
}

impl Item {
    fn is_image(&self) -> bool {
        self.media_type.starts_with("image/")
    }

    fn is_document(&self) -> bool {
        matches!(self.media_type.as_str(), "application/xhtml+xml" | "text/html" | "image/svg+xml")
            || self.href.rsplit_once('.').is_some_and(|(_, e)| {
                ["xhtml", "html", "htm"].contains(&e.to_ascii_lowercase().as_str())
            })
    }
}

/// The spine items in reading order, each joined to its manifest entry. An
/// itemref whose manifest entry does not exist is skipped.
fn spine(opf: &str) -> Result<Vec<Item>, Error> {
    let doc = parse(opf)?;
    let manifest: Vec<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("manifest"))
        .flat_map(|m| m.children().filter(|n| n.has_tag_name("item")))
        .filter_map(|n| Some((n.attribute("id")?, n.attribute("href")?, n.attribute("media-type").unwrap_or(""))))
        .collect();
    let spine = doc
        .descendants()
        .find(|n| n.has_tag_name("spine"))
        .ok_or_else(|| not_epub("the package has no spine"))?;
    let mut items = Vec::new();
    for idref in spine.children().filter(|n| n.has_tag_name("itemref")).filter_map(|n| n.attribute("idref")) {
        if items.len() >= MAX_ENTRIES {
            return Err(Error::TooManyEntries);
        }
        if let Some((_, href, media_type)) = manifest.iter().find(|(id, ..)| *id == idref) {
            items.push(Item { href: (*href).to_owned(), media_type: (*media_type).to_owned() });
        }
    }
    if items.is_empty() {
        return Err(not_epub("the spine lists nothing the manifest knows"));
    }
    Ok(items)
}

/// The images a page names, in document order, as archive paths. A page that
/// cannot be parsed has none.
fn document_images(text: &str, base: &str) -> Vec<String> {
    let Ok(doc) = parse(text) else { return Vec::new() };
    doc.descendants()
        .filter(|n| n.is_element() && matches!(n.tag_name().name(), "img" | "image"))
        .filter_map(|n| {
            let href = n.attribute("src").or_else(|| n.attributes().find(|a| a.name() == "href").map(|a| a.value()))?;
            resolve(base, href)
        })
        .collect()
}

/// The folder part of an archive path: `OEBPS/a.opf` is in `OEBPS`.
fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// Joins `href`, as a document writes it, to the folder `base` and cleans it into
/// an archive path. `None` for anything that is not a plain path inside the
/// archive: another scheme, an absolute path, a backslash, a NUL, or `..` going
/// above the root. A `..` that stays inside is normal (`text/p1.xhtml` naming
/// `../img/p1.jpg`).
fn resolve(base: &str, href: &str) -> Option<String> {
    let href = href.split(['#', '?']).next().unwrap_or_default();
    if href.is_empty() || href.starts_with(['/', '\\']) || href.contains(':') {
        return None;
    }
    let href = percent_decode(href)?;
    if href.contains(['\\', '\0']) {
        return None;
    }
    let mut out: Vec<&str> = Vec::new();
    for part in base.split('/').chain(href.split('/')) {
        match part {
            "" | "." => {}
            ".." => {
                out.pop()?;
            }
            p => out.push(p),
        }
    }
    (!out.is_empty()).then(|| out.join("/"))
}

fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}
