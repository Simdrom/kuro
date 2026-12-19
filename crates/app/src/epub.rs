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
        // A page showing a picture seen before is still a picture page, not text.
        let mut shown = false;
        for image in found {
            if cbz::is_page_name(&image) {
                shown = true;
                if seen.insert(image.clone()) {
                    pages.push(image);
                }
            }
        }
        if shown {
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
            || self
                .href
                .rsplit_once('.')
                .is_some_and(|(_, e)| ["xhtml", "html", "htm"].contains(&e.to_ascii_lowercase().as_str()))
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
        .filter_map(|n| {
            Some((n.attribute("id")?, n.attribute("href")?, n.attribute("media-type").unwrap_or("")))
        })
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
            let href = n
                .attribute("src")
                .or_else(|| n.attributes().find(|a| a.name() == "href").map(|a| a.value()))?;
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

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::path::PathBuf;

    use zip::write::SimpleFileOptions;

    use super::*;

    fn png(colour: u8) -> Vec<u8> {
        let mut out = Vec::new();
        let img = image::RgbaImage::from_pixel(3, 2, image::Rgba([colour, 0, 0, 255]));
        img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
        out
    }

    fn container(opf: &str) -> String {
        format!(
            r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
<rootfiles><rootfile full-path="{opf}" media-type="application/oebps-package+xml"/></rootfiles></container>"#
        )
    }

    /// A package: manifest `(id, href, media-type)` and spine idrefs.
    fn package(manifest: &[(&str, &str, &str)], spine: &[&str]) -> String {
        let items: String = manifest
            .iter()
            .map(|(id, href, mt)| format!(r#"<item id="{id}" href="{href}" media-type="{mt}"/>"#))
            .collect();
        let refs: String = spine.iter().map(|id| format!(r#"<itemref idref="{id}"/>"#)).collect();
        format!(
            r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>T</dc:title></metadata>
<manifest>{items}</manifest><spine>{refs}</spine></package>"#
        )
    }

    fn page_html(img: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="utf-8"?><!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>p</title></head><body><div><img src="{img}" alt=""/></div></body></html>"#
        )
    }

    fn svg_html(img: &str) -> String {
        format!(
            r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:xlink="http://www.w3.org/1999/xlink"><body>
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 3 2"><image width="3" height="2" xlink:href="{img}"/></svg></body></html>"#
        )
    }

    fn text_html(text: &str) -> String {
        format!(r#"<html xmlns="http://www.w3.org/1999/xhtml"><body><p>{text}</p></body></html>"#)
    }

    fn zip_of(dir: &Path, entries: &[(&str, Vec<u8>)]) -> PathBuf {
        let path = dir.join("book.epub");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        for (name, data) in entries {
            zip.start_file(
                name.to_string(),
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
        path
    }

    /// A book with the usual files around `parts`.
    fn epub(dir: &Path, opf: String, parts: Vec<(&str, Vec<u8>)>) -> PathBuf {
        let mut entries = vec![
            ("mimetype", b"application/epub+zip".to_vec()),
            ("META-INF/container.xml", container("OEBPS/content.opf").into_bytes()),
            ("OEBPS/content.opf", opf.into_bytes()),
        ];
        entries.extend(parts);
        zip_of(dir, &entries)
    }

    const XHTML: &str = "application/xhtml+xml";

    #[test]
    fn pages_follow_the_spine_not_the_file_names() {
        let dir = tempfile::tempdir().unwrap();
        // File names sort a, b, c; the spine reads c, a, b.
        let opf = package(
            &[
                ("pa", "text/a.xhtml", XHTML),
                ("pb", "text/b.xhtml", XHTML),
                ("pc", "text/c.xhtml", XHTML),
                ("ia", "images/a.png", "image/png"),
                ("ib", "images/b.png", "image/png"),
                ("ic", "images/c.png", "image/png"),
            ],
            &["pc", "pa", "pb"],
        );
        let path = epub(
            dir.path(),
            opf,
            vec![
                ("OEBPS/text/a.xhtml", page_html("../images/a.png").into_bytes()),
                ("OEBPS/text/b.xhtml", page_html("../images/b.png").into_bytes()),
                ("OEBPS/text/c.xhtml", page_html("../images/c.png").into_bytes()),
                ("OEBPS/images/a.png", png(10)),
                ("OEBPS/images/b.png", png(20)),
                ("OEBPS/images/c.png", png(30)),
            ],
        );
        let book = open(&path).unwrap();
        assert_eq!(book.pages, ["OEBPS/images/c.png", "OEBPS/images/a.png", "OEBPS/images/b.png"]);
        assert_eq!(book.title(), "book");
        let bytes = read_page(&path, &book.pages[0]).unwrap();
        assert_eq!(cbz::decode(&bytes).unwrap().resolution(), [3, 2]);
        assert_eq!(bytes, png(30));
    }

    #[test]
    fn spine_items_that_are_images_and_svg_wrappers_count_too() {
        let dir = tempfile::tempdir().unwrap();
        let opf = package(
            &[
                ("cover", "c.png", "image/png"),
                ("p1", "p1.xhtml", XHTML),
                ("i1", "1.jpg", "image/jpeg"),
                ("i2", "2.png", "image/png"),
                ("p2", "p2.html", "text/html"),
            ],
            &["cover", "p1", "p2"],
        );
        let path = epub(
            dir.path(),
            opf,
            vec![
                ("OEBPS/c.png", png(1)),
                ("OEBPS/p1.xhtml", svg_html("1.jpg").into_bytes()),
                ("OEBPS/p2.html", page_html("2.png").into_bytes()),
                ("OEBPS/1.jpg", png(2)),
                ("OEBPS/2.png", png(3)),
            ],
        );
        assert_eq!(open(&path).unwrap().pages, ["OEBPS/c.png", "OEBPS/1.jpg", "OEBPS/2.png"]);
    }

    #[test]
    fn names_with_spaces_fragments_and_dots_resolve() {
        let dir = tempfile::tempdir().unwrap();
        let opf = package(&[("p", "pages/my%20page.xhtml", XHTML)], &["p"]);
        let path = epub(
            dir.path(),
            opf,
            vec![
                ("OEBPS/pages/my page.xhtml", page_html("./../art/page%201.png?x=1#frag").into_bytes()),
                ("OEBPS/art/page 1.png", png(5)),
            ],
        );
        assert_eq!(open(&path).unwrap().pages, ["OEBPS/art/page 1.png"]);
    }

    #[test]
    fn a_page_repeated_in_the_spine_appears_once() {
        let dir = tempfile::tempdir().unwrap();
        let opf = package(&[("a", "a.xhtml", XHTML), ("b", "b.xhtml", XHTML)], &["a", "b", "a"]);
        let path = epub(
            dir.path(),
            opf,
            vec![
                ("OEBPS/a.xhtml", page_html("1.png").into_bytes()),
                ("OEBPS/b.xhtml", page_html("1.png").into_bytes()),
                ("OEBPS/1.png", png(5)),
            ],
        );
        assert_eq!(open(&path).unwrap().pages, ["OEBPS/1.png"]);
    }

    #[test]
    fn hostile_paths_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let hostile = [
            "../../evil.png",
            "../../../etc/passwd.png",
            "/abs.png",
            "C:/x/y.png",
            "C:\\x\\y.png",
            "..\\evil.png",
            "http://example.com/a.png",
            "file:///c:/a.png",
            "data:image/png;base64,AAAA",
            "%2e%2e/%2e%2e/evil.png",
            "a/..%2f..%2fevil.png",
            "ok/%00.png",
            "__MACOSX/1.png",
            ".hidden.png",
            "",
        ];
        let mut manifest = vec![("ok", "ok.xhtml", XHTML)];
        let mut spine = vec!["ok"];
        let mut parts = vec![
            ("OEBPS/ok.xhtml", page_html("ok.png").into_bytes()),
            ("OEBPS/ok.png", png(1)),
            // Entries a hostile path could be aiming at.
            ("evil.png", png(9)),
            ("abs.png", png(9)),
            ("OEBPS/__MACOSX/1.png", png(9)),
            ("OEBPS/.hidden.png", png(9)),
        ];
        let names: Vec<String> = (0..hostile.len()).map(|i| format!("h{i}")).collect();
        let files: Vec<String> = (0..hostile.len()).map(|i| format!("h{i}.xhtml")).collect();
        for (i, h) in hostile.iter().enumerate() {
            manifest.push((&names[i], &files[i], XHTML));
            spine.push(&names[i]);
            parts
                .push((Box::leak(format!("OEBPS/{}", files[i]).into_boxed_str()), page_html(h).into_bytes()));
        }
        let path = epub(dir.path(), package(&manifest, &spine), parts);
        // The hostile pages hold nothing usable, so they count as text; the one good page is not enough.
        let r = open(&path);
        assert!(matches!(r, Err(Error::TextOnly)), "{r:?}");
        // Without them, the good page stays.
        let path = epub(
            dir.path(),
            package(&[("ok", "ok.xhtml", XHTML)], &["ok"]),
            vec![
                ("OEBPS/ok.xhtml", page_html("ok.png").into_bytes()),
                ("OEBPS/ok.png", png(1)),
                ("evil.png", png(9)),
            ],
        );
        assert_eq!(open(&path).unwrap().pages, ["OEBPS/ok.png"]);
        // Nor can a page be read by a hostile name.
        for bad in ["../evil.png", "/abs.png", "..\\evil.png", "__MACOSX/1.png", "OEBPS/.hidden.png"] {
            assert_eq!(read_page(&path, bad), Err(Error::OutOfRange), "{bad}");
        }
    }

    #[test]
    fn a_hostile_package_path_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        for full_path in ["../x.opf", "/x.opf", "C:\\x.opf", "", "missing.opf"] {
            let path = zip_of(
                dir.path(),
                &[
                    ("META-INF/container.xml", container(full_path).into_bytes()),
                    ("x.opf", package(&[("a", "a.png", "image/png")], &["a"]).into_bytes()),
                    ("a.png", png(1)),
                ],
            );
            assert!(matches!(open(&path), Err(Error::Open(_))), "{full_path:?}");
        }
    }

    #[test]
    fn a_book_of_text_is_refused_with_its_own_error() {
        let dir = tempfile::tempdir().unwrap();
        let opf = package(&[("c1", "c1.xhtml", XHTML), ("c2", "c2.xhtml", XHTML)], &["c1", "c2"]);
        let path = epub(
            dir.path(),
            opf,
            vec![
                ("OEBPS/c1.xhtml", text_html("Once upon a time").into_bytes()),
                ("OEBPS/c2.xhtml", text_html("The end").into_bytes()),
            ],
        );
        assert_eq!(open(&path), Err(Error::TextOnly));
    }

    #[test]
    fn a_novel_with_a_few_pictures_is_text_but_a_comic_with_a_few_text_pages_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let mut manifest = Vec::new();
        let mut spine = Vec::new();
        let mut parts = Vec::new();
        let ids: Vec<String> = (0..6).map(|i| format!("p{i}")).collect();
        let files: Vec<String> = (0..6).map(|i| format!("p{i}.xhtml")).collect();
        for i in 0..6 {
            manifest.push((ids[i].as_str(), files[i].as_str(), XHTML));
            spine.push(ids[i].as_str());
        }
        // One picture among five text pages.
        parts.push(("OEBPS/p0.xhtml", page_html("a.png").into_bytes()));
        for i in 1..6 {
            parts.push((
                Box::leak(format!("OEBPS/p{i}.xhtml").into_boxed_str()) as &str,
                text_html("words").into_bytes(),
            ));
        }
        parts.push(("OEBPS/a.png", png(1)));
        let path = epub(dir.path(), package(&manifest, &spine), parts.clone());
        assert_eq!(open(&path), Err(Error::TextOnly));
        // Five pictures and a title page.
        let mut parts = vec![("OEBPS/p0.xhtml", text_html("Title").into_bytes())];
        for i in 1..6 {
            parts.push((
                Box::leak(format!("OEBPS/p{i}.xhtml").into_boxed_str()) as &str,
                page_html(&format!("{i}.png")).into_bytes(),
            ));
            parts.push((Box::leak(format!("OEBPS/{i}.png").into_boxed_str()) as &str, png(i as u8)));
        }
        let path = epub(dir.path(), package(&manifest, &spine), parts);
        assert_eq!(open(&path).unwrap().pages.len(), 5);
    }

    #[test]
    fn broken_packages_are_clean_errors() {
        let dir = tempfile::tempdir().unwrap();
        let img = ("OEBPS/1.png", png(1));
        // No spine at all.
        let no_spine = r#"<package xmlns="http://www.idpf.org/2007/opf"><manifest><item id="a" href="1.png" media-type="image/png"/></manifest></package>"#;
        let path = epub(dir.path(), no_spine.into(), vec![img.clone()]);
        assert!(matches!(open(&path), Err(Error::Open(_))));
        // A spine that names nothing in the manifest.
        let path = epub(dir.path(), package(&[("a", "1.png", "image/png")], &["zzz"]), vec![img.clone()]);
        assert!(matches!(open(&path), Err(Error::Open(_))));
        // An empty spine.
        let path = epub(dir.path(), package(&[("a", "1.png", "image/png")], &[]), vec![img.clone()]);
        assert!(matches!(open(&path), Err(Error::Open(_))));
        // A manifest entry whose file is not in the archive.
        let path = epub(dir.path(), package(&[("a", "gone.png", "image/png")], &["a"]), vec![img.clone()]);
        assert_eq!(open(&path), Err(Error::Empty));
        // The package is not XML.
        let path = epub(dir.path(), "<package><manifest>".into(), vec![img.clone()]);
        assert!(matches!(open(&path), Err(Error::Open(_))));
        let path = epub(dir.path(), String::new(), vec![img.clone()]);
        assert!(matches!(open(&path), Err(Error::Open(_))));
        // A page that is not XML holds nothing.
        let path = epub(
            dir.path(),
            package(&[("a", "a.xhtml", XHTML), ("b", "b.xhtml", XHTML)], &["a", "b"]),
            vec![
                ("OEBPS/a.xhtml", b"<html><body><img src=".to_vec()),
                ("OEBPS/b.xhtml", page_html("1.png").into_bytes()),
                img.clone(),
            ],
        );
        assert_eq!(open(&path).unwrap().pages, ["OEBPS/1.png"]);
        // No container, no EPUB.
        let path = zip_of(dir.path(), &[("mimetype", b"application/epub+zip".to_vec()), img.clone()]);
        assert!(matches!(open(&path), Err(Error::Open(_))));
        // Not UTF-8.
        let path = epub(dir.path(), String::new(), vec![img]);
        assert!(open(&path).is_err());
    }

    #[test]
    fn empty_fake_and_missing_files_are_errors() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("book.epub");
        std::fs::write(&path, b"").unwrap();
        assert!(matches!(open(&path), Err(Error::Open(_))));
        std::fs::write(&path, b"this is a text file called .epub").unwrap();
        assert!(matches!(open(&path), Err(Error::Open(_))));
        assert!(matches!(open(&dir.path().join("none.epub")), Err(Error::Open(_))));
        // A plain CBZ renamed .epub has no package.
        let cbz = zip_of(dir.path(), &[("1.png", png(1))]);
        assert!(matches!(open(&cbz), Err(Error::Open(_))));
        // A truncated book.
        let good = epub(
            dir.path(),
            package(&[("a", "a.xhtml", XHTML)], &["a"]),
            vec![("OEBPS/a.xhtml", page_html("1.png").into_bytes()), ("OEBPS/1.png", png(1))],
        );
        let bytes = std::fs::read(&good).unwrap();
        for cut in (0..bytes.len()).step_by(41) {
            std::fs::write(&path, &bytes[..cut]).unwrap();
            let _ = open(&path);
        }
    }

    #[test]
    fn oversized_documents_and_too_many_entries_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        // A package bigger than the XML limit.
        let big = "x".repeat(MAX_XML as usize + 1);
        let path = epub(dir.path(), format!("<package>{big}</package>"), vec![]);
        assert_eq!(open(&path), Err(Error::TooLarge));
        // Many pages that together pass the total XML budget.
        let n = 20usize;
        let filler = format!(
            "<html xmlns=\"http://www.w3.org/1999/xhtml\"><body><!--{}--></body></html>",
            "x".repeat(MAX_XML as usize - 1_000)
        );
        let ids: Vec<String> = (0..n).map(|i| format!("p{i}")).collect();
        let files: Vec<String> = (0..n).map(|i| format!("p{i}.xhtml")).collect();
        let manifest: Vec<_> = (0..n).map(|i| (ids[i].as_str(), files[i].as_str(), XHTML)).collect();
        let spine: Vec<_> = ids.iter().map(String::as_str).collect();
        let parts: Vec<(&str, Vec<u8>)> = files
            .iter()
            .map(|f| (Box::leak(format!("OEBPS/{f}").into_boxed_str()) as &str, filler.clone().into_bytes()))
            .collect();
        let path = epub(dir.path(), package(&manifest, &spine), parts);
        assert_eq!(open(&path), Err(Error::TooLarge));
        // More entries than allowed.
        let path = dir.path().join("many.epub");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for i in 0..=MAX_ENTRIES {
            zip.start_file(format!("{i}.png"), options).unwrap();
        }
        zip.finish().unwrap();
        assert_eq!(open(&path), Err(Error::TooManyEntries));
    }

    #[test]
    fn a_spine_longer_than_the_limit_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let spine: Vec<&str> = vec!["a"; MAX_ENTRIES + 1];
        let path =
            epub(dir.path(), package(&[("a", "1.png", "image/png")], &spine), vec![("OEBPS/1.png", png(1))]);
        assert_eq!(open(&path), Err(Error::TooManyEntries));
    }

    #[test]
    fn xml_bombs_do_not_expand() {
        let dir = tempfile::tempdir().unwrap();
        let laughs = r#"<?xml version="1.0"?><!DOCTYPE lolz [
<!ENTITY a "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa">
<!ENTITY b "&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;">
<!ENTITY c "&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;">
<!ENTITY d "&c;&c;&c;&c;&c;&c;&c;&c;&c;&c;&c;&c;&c;&c;&c;&c;">
<!ENTITY e "&d;&d;&d;&d;&d;&d;&d;&d;&d;&d;&d;&d;&d;&d;&d;&d;">
<!ENTITY f "&e;&e;&e;&e;&e;&e;&e;&e;&e;&e;&e;&e;&e;&e;&e;&e;">
<!ENTITY g "&f;&f;&f;&f;&f;&f;&f;&f;&f;&f;&f;&f;&f;&f;&f;&f;">
]><package xmlns="http://www.idpf.org/2007/opf"><metadata>&g;&g;&g;&g;&g;&g;&g;&g;</metadata></package>"#;
        let external = r#"<?xml version="1.0"?><!DOCTYPE x [<!ENTITY xxe SYSTEM "file:///etc/passwd">]><package>&xxe;</package>"#;
        let started = std::time::Instant::now();
        for opf in [laughs, external] {
            let path = epub(dir.path(), opf.into(), vec![("OEBPS/1.png", png(1))]);
            assert!(matches!(open(&path), Err(Error::Open(_))), "{opf}");
        }
        assert!(started.elapsed().as_secs() < 5);
    }

    #[test]
    fn dispatch_by_extension_reaches_the_epub_reader() {
        let dir = tempfile::tempdir().unwrap();
        let path = epub(
            dir.path(),
            package(&[("a", "a.xhtml", XHTML)], &["a"]),
            vec![("OEBPS/a.xhtml", page_html("1.png").into_bytes()), ("OEBPS/1.png", png(1))],
        );
        let book = cbz::open_book(&path).unwrap();
        assert_eq!(book.pages, ["OEBPS/1.png"]);
        let bytes = cbz::read_book_page(&path, &book.pages[0]).unwrap();
        assert!(cbz::decode(&bytes).is_ok());
        let upper = dir.path().join("Other.EPUB");
        std::fs::copy(&path, &upper).unwrap();
        assert_eq!(cbz::open_book(&upper).unwrap().pages.len(), 1);
    }

    #[test]
    fn resolve_keeps_every_path_inside_the_archive() {
        assert_eq!(resolve("OEBPS/text", "../img/1.png").as_deref(), Some("OEBPS/img/1.png"));
        assert_eq!(resolve("", "a/./b.png").as_deref(), Some("a/b.png"));
        assert_eq!(resolve("a", "../../x.png"), None);
        assert_eq!(resolve("", ".."), None);
        assert_eq!(resolve("", "."), None);
        assert_eq!(resolve("a", "/x.png"), None);
        assert_eq!(resolve("a", "x%2"), None);
        assert_eq!(resolve("a", "x%zz.png"), None);
        assert_eq!(resolve("a", "%ff%fe.png"), None);
        assert_eq!(resolve("a", "b/%5c..%5cx.png"), None);
    }
}
