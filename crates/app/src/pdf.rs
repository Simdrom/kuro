//! Reading PDF files as page images, entirely in memory.
//!
//! The pages are *drawn* by `hayro`, a pure Rust PDF renderer (no native library,
//! no C toolchain), at a size that fits a texture, and handed back as PNG bytes so
//! that [`crate::cbz::decode`] applies the same pixel budget as for every other
//! format. This draws scans (JPEG, CCITT, JBIG2, JPEG 2000 pages) and also text
//! and vector pages.
//!
//! A PDF is untrusted input and a renderer is a big interpreter, so the work is
//! fenced in:
//! - the file is read whole (a PDF needs random access) but only up to
//!   [`MAX_FILE`]; nothing touches the disk besides that read;
//! - no more than [`MAX_PAGES`] pages, no page declaring more than
//!   [`cbz::MAX_PIXELS`] points squared, and no image inside a page declaring more
//!   pixels than that (read from the dictionary, and from the header for JPEG,
//!   before anything is decoded);
//! - the output is at most [`TARGET_SIDE`] pixels on its long side, whatever the
//!   page declares, so the size of the picture never depends on the file;
//! - everything runs on a thread of its own, with a big stack, a panic caught and
//!   a time limit. Hayro cannot be cancelled: a page that runs past the limit is
//!   abandoned (the thread ends when it ends), and after [`MAX_STUCK`] such pages
//!   no more PDF work is accepted until the program restarts.
//! - a PDF with a password is refused ([`Error::Encrypted`]); one protected only
//!   with the empty password opens.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::object::{Dict, Stream};
use hayro::hayro_syntax::page::Page;
use hayro::hayro_syntax::{LoadPdfError, Pdf};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};

use crate::cbz::{Book, Error, MAX_PIXELS};

/// The PDF file itself, held whole in memory while a page is drawn.
pub const MAX_FILE: u64 = 512 * 1024 * 1024;
/// Pages in the document.
pub const MAX_PAGES: usize = 5_000;
/// Pixels on the long side of a drawn page.
pub const TARGET_SIDE: f32 = 2_048.0;
/// A tiny page is not blown up more than this.
const MAX_SCALE: f32 = 8.0;
/// Time one page (or opening the file) may take.
const TIME_LIMIT: Duration = Duration::from_secs(30);
/// Pages that ran past the limit and are still running.
const MAX_STUCK: usize = 2;
/// The renderer recurses (forms inside forms, page trees); the stack is generous.
const STACK: usize = 64 * 1024 * 1024;
/// How deep, and how many, XObjects the image check follows.
const MAX_DEPTH: usize = 6;
const MAX_VISITS: usize = 2_000;

static STUCK: AtomicUsize = AtomicUsize::new(0);

/// A page name: `page-0001.png`, 1 based. It looks like an image so the shared
/// name rules hold, and it carries the page number so nothing else is needed.
fn page_name(index: usize) -> String {
    format!("page-{:04}.png", index + 1)
}

fn page_index(name: &str) -> Option<usize> {
    let n: usize = name.strip_prefix("page-")?.strip_suffix(".png")?.parse().ok()?;
    n.checked_sub(1)
}

/// Lists the pages of the PDF at `path`.
pub fn open(path: &Path) -> Result<Book, Error> {
    let data = read_file(path, Error::Open)?;
    let count = guarded(move || {
        let pdf = load(data)?;
        Ok(pdf.pages().len())
    })?;
    if count == 0 {
        return Err(Error::Empty);
    }
    if count > MAX_PAGES {
        return Err(Error::TooManyEntries);
    }
    Ok(Book { path: path.to_owned(), pages: (0..count).map(page_name).collect() })
}

/// One page, drawn, as PNG bytes.
pub fn read_page(path: &Path, name: &str) -> Result<Vec<u8>, Error> {
    let index = page_index(name).ok_or(Error::OutOfRange)?;
    let data = read_file(path, Error::Page)?;
    guarded(move || render(data, index))
}

fn read_file(path: &Path, wrap: fn(String) -> Error) -> Result<Vec<u8>, Error> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|e| wrap(e.to_string()))?;
    let len = file.metadata().map_err(|e| wrap(e.to_string()))?.len();
    if len > MAX_FILE {
        return Err(Error::TooLarge);
    }
    let mut data = Vec::with_capacity(usize::try_from(len).unwrap_or(0));
    // The length can change under us, so the read is bounded too.
    file.take(MAX_FILE + 1).read_to_end(&mut data).map_err(|e| wrap(e.to_string()))?;
    if data.len() as u64 > MAX_FILE {
        return Err(Error::TooLarge);
    }
    Ok(data)
}

fn load(data: Vec<u8>) -> Result<Pdf, Error> {
    // Anything with a PDF header near the start is a PDF; the renderer is lenient
    // about the rest and would otherwise rebuild a "document" out of any bytes.
    let head = &data[..data.len().min(1024)];
    if !head.windows(5).any(|w| w == b"%PDF-") {
        return Err(Error::Open("not a PDF".into()));
    }
    Pdf::new(data).map_err(|e| match e {
        LoadPdfError::Decryption(_) => Error::Encrypted,
        LoadPdfError::Invalid => Error::Open("not a readable PDF".into()),
    })
}

/// Runs `work` on a thread of its own, with a time limit and panics caught.
fn guarded<T: Send + 'static>(work: impl FnOnce() -> Result<T, Error> + Send + 'static) -> Result<T, Error> {
    if STUCK.load(Ordering::SeqCst) >= MAX_STUCK {
        return Err(Error::Page("the PDF reader is busy with files that took too long".into()));
    }
    let (send, receive) = mpsc::channel();
    let started = std::thread::Builder::new().name("pdf".into()).stack_size(STACK).spawn(move || {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
            .unwrap_or_else(|_| Err(Error::Page("the PDF could not be drawn".into())));
        // The receiver may have given up; the result is then dropped.
        let _ = send.send(r);
    });
    if let Err(e) = started {
        return Err(Error::Page(e.to_string()));
    }
    match receive.recv_timeout(TIME_LIMIT) {
        Ok(r) => r,
        Err(_) => {
            STUCK.fetch_add(1, Ordering::SeqCst);
            // Give the slot back when the abandoned thread finally ends.
            std::thread::spawn(move || {
                let _ = receive.recv();
                STUCK.fetch_sub(1, Ordering::SeqCst);
            });
            Err(Error::Page("the PDF took too long to draw".into()))
        }
    }
}

fn render(data: Vec<u8>, index: usize) -> Result<Vec<u8>, Error> {
    let pdf = load(data)?;
    let pages = pdf.pages();
    if pages.len() > MAX_PAGES {
        return Err(Error::TooManyEntries);
    }
    let page = pages.get(index).ok_or(Error::OutOfRange)?;
    let (width, height) = page.render_dimensions();
    if !(width.is_finite() && height.is_finite()) || width < 1.0 || height < 1.0 {
        return Err(Error::Page("the page has no size".into()));
    }
    if f64::from(width) * f64::from(height) > MAX_PIXELS as f64 {
        return Err(Error::TooLarge);
    }
    let scale = (TARGET_SIDE / width.max(height)).min(MAX_SCALE);
    // A sliver (1 x 8000 points) would round to nothing.
    if width * scale < 1.0 || height * scale < 1.0 {
        return Err(Error::Page("the page has no size".into()));
    }
    check_images(page)?;

    let pixmap = hayro::render(
        page,
        &RenderCache::new(),
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE },
    );
    encode(&pixmap)
}

/// PNG, lightly compressed: it is decoded again at once.
fn encode(pixmap: &hayro::vello_cpu::Pixmap) -> Result<Vec<u8>, Error> {
    use image::ImageEncoder;
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    let (w, h) = (u32::from(pixmap.width()), u32::from(pixmap.height()));
    let mut out = Vec::new();
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::NoFilter)
        .write_image(pixmap.data_as_u8_slice(), w, h, image::ExtendedColorType::Rgba8)
        .map_err(|e| Error::Page(e.to_string()))?;
    Ok(out)
}

/// Refuses a page that holds an image declaring more pixels than the budget,
/// before the renderer decodes it. Forms are followed (an image inside a form
/// inside a form), within depth and count limits; what is past the limits is
/// refused as too large rather than trusted.
fn check_images(page: &Page<'_>) -> Result<(), Error> {
    let mut visits = 0;
    check_resources(&page.resources().x_objects, 0, &mut visits)
}

fn check_resources(x_objects: &Dict<'_>, depth: usize, visits: &mut usize) -> Result<(), Error> {
    if depth > MAX_DEPTH {
        return Err(Error::TooLarge);
    }
    for name in x_objects.keys() {
        *visits += 1;
        if *visits > MAX_VISITS {
            return Err(Error::TooLarge);
        }
        let Some(stream) = x_objects.get::<Stream<'_>>(name) else { continue };
        let dict = stream.dict();
        let subtype = dict.get::<hayro::hayro_syntax::object::Name<'_>>("Subtype");
        match subtype.as_deref() {
            Some(b"Image") => check_image(&stream)?,
            Some(b"Form") => {
                if let Some(resources) = dict.get::<Dict<'_>>("Resources")
                    && let Some(inner) = resources.get::<Dict<'_>>("XObject")
                {
                    check_resources(&inner, depth + 1, visits)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_image(stream: &Stream<'_>) -> Result<(), Error> {
    let dict = stream.dict();
    let size = |key: &str| dict.get::<f64>(key).filter(|v| v.is_finite() && *v >= 0.0);
    let (Some(w), Some(h)) = (size("Width"), size("Height")) else { return Ok(()) };
    if w * h > MAX_PIXELS as f64 {
        return Err(Error::TooLarge);
    }
    // A JPEG says its own size too, and the dictionary may lie about it.
    if stream.filters().first() == Some(&hayro::hayro_syntax::Filter::DctDecode)
        && let Some((jw, jh)) = jpeg_size(&stream.raw_data())
        && u64::from(jw) * u64::from(jh) > MAX_PIXELS
    {
        return Err(Error::TooLarge);
    }
    Ok(())
}

/// Width and height a JPEG declares in its first frame header, read without decoding.
fn jpeg_size(data: &[u8]) -> Option<(u32, u32)> {
    let mut at = 2; // after the start-of-image marker
    while at + 4 <= data.len() {
        if data[at] != 0xFF {
            return None;
        }
        let marker = data[at + 1];
        if marker == 0xFF {
            at += 1;
            continue;
        }
        let len = usize::from(u16::from_be_bytes([data[at + 2], data[at + 3]]));
        // Frame headers: SOF0..SOF15 except DHT (C4), JPG (C8) and DAC (CC).
        if (0xC0..=0xCF).contains(&marker) && ![0xC4, 0xC8, 0xCC].contains(&marker) {
            let frame = data.get(at + 5..at + 9)?;
            let h = u32::from(u16::from_be_bytes([frame[0], frame[1]]));
            let w = u32::from(u16::from_be_bytes([frame[2], frame[3]]));
            return Some((w, h));
        }
        // Stand-alone markers have no length; the scan data starts after SOS.
        if marker == 0xDA || len < 2 {
            return None;
        }
        at += 2 + len;
    }
    None
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use super::*;
    use crate::cbz;

    /// What a test page holds.
    enum Content {
        /// A solid image of this colour (raw RGB, 2 x 2 pixels).
        Image([u8; 3]),
        /// The same, as a JPEG.
        Jpeg([u8; 3]),
        /// A filled rectangle, no image.
        Rect,
        Nothing,
    }

    struct Spec {
        size: (u32, u32),
        content: Content,
        /// What the image dictionary claims, when it should lie.
        claims: Option<(u64, u64)>,
    }

    fn spec(content: Content) -> Spec {
        Spec { size: (200, 300), content, claims: None }
    }

    fn jpeg(rgb: [u8; 3]) -> Vec<u8> {
        let mut out = Vec::new();
        let img = image::RgbImage::from_pixel(16, 16, image::Rgb(rgb));
        img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Jpeg).unwrap();
        out
    }

    /// A PDF with an xref table: catalog 1, page tree 2, then the pages.
    fn build(pages: &[Spec]) -> Vec<u8> {
        let mut objects: Vec<Vec<u8>> = Vec::new();
        objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
        let mut kids = String::new();
        let mut rest: Vec<Vec<u8>> = Vec::new();
        for (i, p) in pages.iter().enumerate() {
            let page = 3 + i * 3;
            write!(kids, "{page} 0 R ").unwrap();
            let (w, h) = p.size;
            let resources = if matches!(p.content, Content::Image(_) | Content::Jpeg(_)) {
                format!("/Resources << /XObject << /Im0 {} 0 R >> >>", page + 2)
            } else {
                "/Resources << >>".to_owned()
            };
            rest.push(
                format!(
                    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] {resources} /Contents {} 0 R >>",
                    page + 1
                )
                .into_bytes(),
            );
            let draw = match p.content {
                Content::Image(_) | Content::Jpeg(_) => format!("q {w} 0 0 {h} 0 0 cm /Im0 Do Q"),
                Content::Rect => format!("0 0 1 rg 0 0 {w} {h} re f"),
                Content::Nothing => String::new(),
            };
            rest.push(stream("", draw.as_bytes()));
            let (cw, ch) = p.claims.unwrap_or((2, 2));
            rest.push(match p.content {
                Content::Image(c) => {
                    let data: Vec<u8> = c.iter().copied().cycle().take(12).collect();
                    stream(
                        &format!("/Type /XObject /Subtype /Image /Width {cw} /Height {ch} /ColorSpace /DeviceRGB /BitsPerComponent 8"),
                        &data,
                    )
                }
                Content::Jpeg(c) => stream(
                    &format!("/Type /XObject /Subtype /Image /Width {cw} /Height {ch} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode"),
                    &jpeg(c),
                ),
                _ => b"null".to_vec(),
            });
        }
        objects.push(format!("<< /Type /Pages /Kids [{kids}] /Count {} >>", pages.len()).into_bytes());
        objects.extend(rest);
        assemble(&objects, "")
    }

    fn stream(dict: &str, data: &[u8]) -> Vec<u8> {
        let mut out = format!("<< {dict} /Length {} >>\nstream\n", data.len()).into_bytes();
        out.extend(data);
        out.extend(b"\nendstream");
        out
    }

    fn assemble(objects: &[Vec<u8>], trailer_extra: &str) -> Vec<u8> {
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (i, o) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend(format!("{} 0 obj\n", i + 1).into_bytes());
            out.extend(o);
            out.extend(b"\nendobj\n");
        }
        let xref = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).into_bytes());
        for o in offsets {
            out.extend(format!("{o:010} 00000 n \n").into_bytes());
        }
        out.extend(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R {trailer_extra} >>\nstartxref\n{xref}\n%%EOF\n",
                objects.len() + 1
            )
            .into_bytes(),
        );
        out
    }

    fn file(dir: &Path, bytes: &[u8]) -> std::path::PathBuf {
        let path = dir.join("book.pdf");
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn drawn(path: &Path, index: usize) -> eframe::egui::ColorImage {
        let bytes = read_page(path, &page_name(index)).unwrap();
        cbz::decode(&bytes).unwrap()
    }

    fn centre(img: &eframe::egui::ColorImage) -> [u8; 3] {
        let [w, h] = img.resolution();
        let c = img.pixels()[(h / 2) * w + w / 2];
        [c.r(), c.g(), c.b()]
    }

    #[test]
    fn jpeg_sizes_are_read_from_the_frame_header() {
        assert_eq!(jpeg_size(&jpeg_header(60_000, 40_000)), Some((60_000, 40_000)));
        let real = jpeg([1, 2, 3]);
        assert_eq!(jpeg_size(&real), Some((16, 16)));
        for bad in [&b""[..], b"\xFF\xD8", b"\xFF\xD8\xFF", b"not a jpeg at all", b"\xFF\xD8\xFF\xE0\x00\x00"]
        {
            assert_eq!(jpeg_size(bad), None);
        }
        // Cut anywhere in a real header, nothing panics.
        for cut in 0..real.len().min(200) {
            let _ = jpeg_size(&real[..cut]);
        }
    }

    #[test]
    fn page_names_round_trip() {
        assert_eq!(page_name(0), "page-0001.png");
        assert_eq!(page_name(11), "page-0012.png");
        for i in [0, 1, 99, 4_999] {
            assert_eq!(page_index(&page_name(i)), Some(i));
        }
        for bad in
            ["", "page-0000.png", "page-x.png", "../page-0001.png", "page-0001.jpg", "1.png", "page--1.png"]
        {
            assert_eq!(page_index(bad), None, "{bad}");
            assert!(page_name(0).starts_with("page-") && cbz::is_page_name(&page_name(0)));
        }
    }

    #[test]
    fn a_pdf_of_images_lists_and_draws_its_pages_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let path = file(
            dir.path(),
            &build(&[
                spec(Content::Image([255, 0, 0])),
                spec(Content::Image([0, 255, 0])),
                spec(Content::Image([0, 0, 255])),
            ]),
        );
        let book = open(&path).unwrap();
        assert_eq!(book.pages, ["page-0001.png", "page-0002.png", "page-0003.png"]);
        assert_eq!(book.title(), "book");
        let colours: Vec<_> = (0..3).map(|i| centre(&drawn(&path, i))).collect();
        let near = |c: [u8; 3], want: [u8; 3]| c.iter().zip(want).all(|(a, b)| a.abs_diff(b) < 40);
        assert!(near(colours[0], [255, 0, 0]), "{colours:?}");
        assert!(near(colours[1], [0, 255, 0]), "{colours:?}");
        assert!(near(colours[2], [0, 0, 255]), "{colours:?}");
        // 200 x 300 points: the long side is brought to the target, never over a texture.
        let [w, h] = drawn(&path, 0).resolution();
        assert_eq!(h, 2_048);
        assert_eq!(w, 1_365);
    }

    #[test]
    fn a_jpeg_page_is_drawn_too() {
        let dir = tempfile::tempdir().unwrap();
        let path = file(dir.path(), &build(&[spec(Content::Jpeg([200, 30, 30]))]));
        let c = centre(&drawn(&path, 0));
        assert!(c[0] > 150 && c[1] < 90 && c[2] < 90, "{c:?}");
    }

    #[test]
    fn a_pdf_without_images_draws_its_vector_pages() {
        let dir = tempfile::tempdir().unwrap();
        let path = file(dir.path(), &build(&[spec(Content::Rect), spec(Content::Nothing)]));
        assert_eq!(open(&path).unwrap().pages.len(), 2);
        let c = centre(&drawn(&path, 0));
        assert!(c[2] > 200 && c[0] < 60, "{c:?}");
        // An empty page is white paper, not transparent nor black.
        assert_eq!(centre(&drawn(&path, 1)), [255, 255, 255]);
    }

    #[test]
    fn pages_of_other_shapes_keep_their_proportions_and_stay_in_budget() {
        let dir = tempfile::tempdir().unwrap();
        let mut tiny = spec(Content::Rect);
        tiny.size = (10, 10);
        let mut wide = spec(Content::Rect);
        wide.size = (8_000, 1_000);
        let mut huge = spec(Content::Rect);
        huge.size = (8_900, 8_900);
        let path = file(dir.path(), &build(&[tiny, wide, huge]));
        // 10 points are blown up, but not past the cap on the scale.
        assert_eq!(drawn(&path, 0).resolution(), [80, 80]);
        let [w, h] = drawn(&path, 1).resolution();
        assert_eq!(w, 2_048);
        assert!((255..=257).contains(&h), "{h}");
        let [w, h] = drawn(&path, 2).resolution();
        assert_eq!([w, h], [2_048, 2_048]);
    }

    #[test]
    fn pages_that_are_too_big_or_have_no_size_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let mut big = spec(Content::Rect);
        big.size = (100_000, 100_000);
        let mut over = spec(Content::Rect);
        over.size = (9_000, 9_000);
        let mut flat = spec(Content::Rect);
        flat.size = (1, 100_000);
        let mut zero = spec(Content::Rect);
        zero.size = (0, 0);
        let path = file(dir.path(), &build(&[big, over, flat, zero]));
        let started = std::time::Instant::now();
        for i in 0..2 {
            assert_eq!(read_page(&path, &page_name(i)), Err(Error::TooLarge), "page {i}");
        }
        assert!(read_page(&path, &page_name(2)).is_err());
        // A zero box is replaced by a default page size by the renderer; any outcome but a crash will do.
        let _ = read_page(&path, &page_name(3));
        assert!(started.elapsed().as_secs() < 10);
    }

    #[test]
    fn an_image_declaring_a_huge_picture_is_refused_before_it_is_decoded() {
        let dir = tempfile::tempdir().unwrap();
        for claims in
            [(100_000, 100_000), (20_000, 20_000), (9_000, 9_000), (u64::from(u32::MAX), u64::from(u32::MAX))]
        {
            let mut p = spec(Content::Image([1, 2, 3]));
            p.claims = Some(claims);
            let path = file(dir.path(), &build(&[p]));
            let started = std::time::Instant::now();
            assert_eq!(read_page(&path, &page_name(0)), Err(Error::TooLarge), "{claims:?}");
            assert!(started.elapsed().as_secs() < 5);
        }
    }

    /// A JPEG that says it is `w` x `h` and holds no data.
    fn jpeg_header(w: u16, h: u16) -> Vec<u8> {
        let mut out = vec![0xFF, 0xD8, 0xFF, 0xC0, 0, 17, 8];
        out.extend(h.to_be_bytes());
        out.extend(w.to_be_bytes());
        out.extend([3, 1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0, 0xFF, 0xD9]);
        out
    }

    #[test]
    fn a_jpeg_that_declares_more_than_its_dictionary_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let objects = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Resources << /XObject << /Im0 5 0 R >> >> /Contents 4 0 R >>".to_vec(),
            stream("", b"q 100 0 0 100 0 0 cm /Im0 Do Q"),
            stream(
            "/Type /XObject /Subtype /Image /Width 10 /Height 10 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode",
            &jpeg_header(60_000, 60_000),
        ),
        ];
        let path = file(dir.path(), &assemble(&objects, ""));
        assert_eq!(read_page(&path, &page_name(0)), Err(Error::TooLarge));
    }

    #[test]
    fn a_form_inside_a_form_is_followed_and_a_cycle_is_cut() {
        let dir = tempfile::tempdir().unwrap();
        // Page -> form 5 -> (image 6 declaring too much, and form 5 again).
        let mut objects = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Resources << /XObject << /F 5 0 R >> >> /Contents 4 0 R >>".to_vec(),
            stream("", b"/F Do"),
            stream(
            "/Type /XObject /Subtype /Form /BBox [0 0 100 100] /Resources << /XObject << /F 5 0 R /I 6 0 R >> >>",
            b"/F Do /I Do",
        ),
            stream(
            "/Type /XObject /Subtype /Image /Width 50000 /Height 50000 /ColorSpace /DeviceGray /BitsPerComponent 8",
            b"x",
        ),
        ];
        let path = file(dir.path(), &assemble(&objects, ""));
        let started = std::time::Instant::now();
        assert_eq!(read_page(&path, &page_name(0)), Err(Error::TooLarge));
        assert!(started.elapsed().as_secs() < 10);
        // The same cycle without the big image ends too, drawn or refused.
        objects[4] = stream(
            "/Type /XObject /Subtype /Form /BBox [0 0 100 100] /Resources << /XObject << /F 5 0 R >> >>",
            b"/F Do",
        );
        let path = file(dir.path(), &assemble(&objects, ""));
        let started = std::time::Instant::now();
        let _ = read_page(&path, &page_name(0));
        assert!(started.elapsed().as_secs() < 25);
    }

    #[test]
    fn a_page_tree_that_loops_does_not_hang() {
        let dir = tempfile::tempdir().unwrap();
        let objects = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [2 0 R 2 0 R] /Count 2 >>".to_vec(),
        ];
        let path = file(dir.path(), &assemble(&objects, ""));
        let started = std::time::Instant::now();
        assert!(open(&path).is_err());
        assert!(started.elapsed().as_secs() < 25);
    }

    #[test]
    fn too_many_pages_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let pages: Vec<Spec> = (0..=MAX_PAGES).map(|_| spec(Content::Nothing)).collect();
        let path = file(dir.path(), &build(&pages));
        assert_eq!(open(&path), Err(Error::TooManyEntries));
        let few: Vec<Spec> = (0..MAX_PAGES).map(|_| spec(Content::Nothing)).collect();
        assert_eq!(open(&file(dir.path(), &build(&few))).unwrap().pages.len(), MAX_PAGES);
    }

    #[test]
    fn a_pdf_with_a_password_is_refused_as_protected() {
        let dir = tempfile::tempdir().unwrap();
        // Standard security handler, 40 bit RC4; the entries do not match the empty password.
        let zeros = "00".repeat(32);
        let objects = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] >>".to_vec(),
            format!("<< /Filter /Standard /V 1 /R 2 /O <{zeros}> /U <{zeros}> /P -4 >>").into_bytes(),
        ];
        let path = file(
            dir.path(),
            &assemble(
                &objects,
                "/Encrypt 4 0 R /ID [<00112233445566778899aabbccddeeff> <00112233445566778899aabbccddeeff>]",
            ),
        );
        assert_eq!(open(&path), Err(Error::Encrypted));
        assert_eq!(read_page(&path, &page_name(0)), Err(Error::Encrypted));
    }

    #[test]
    fn broken_files_are_clean_errors() {
        let dir = tempfile::tempdir().unwrap();
        let good = build(&[spec(Content::Rect), spec(Content::Rect)]);
        for (what, bytes) in [
            ("empty", Vec::new()),
            ("text", b"just some text, not a pdf".to_vec()),
            ("a zip", b"PK\x03\x04 rest".to_vec()),
            ("header only", b"%PDF-1.4\n".to_vec()),
            ("no pages", assemble(&[b"<< /Type /Catalog >>".to_vec()], "")),
        ] {
            let path = file(dir.path(), &bytes);
            assert!(matches!(open(&path), Err(Error::Open(_) | Error::Empty)), "{what}");
        }
        assert!(matches!(open(&dir.path().join("missing.pdf")), Err(Error::Open(_))));
        // Cut anywhere: an error or a smaller book, never a panic or a hang.
        let started = std::time::Instant::now();
        for cut in (0..good.len()).step_by(37) {
            let path = file(dir.path(), &good[..cut]);
            if let Ok(book) = open(&path) {
                for name in &book.pages {
                    let _ = read_page(&path, name);
                }
            }
        }
        // Flipped bytes too.
        for at in (0..good.len()).step_by(53) {
            let mut bytes = good.clone();
            bytes[at] ^= 0xFF;
            let path = file(dir.path(), &bytes);
            if let Ok(book) = open(&path) {
                for name in &book.pages {
                    let _ = read_page(&path, name);
                }
            }
        }
        assert!(started.elapsed().as_secs() < 120);
    }

    #[test]
    fn a_missing_page_and_bad_names_are_out_of_range() {
        let dir = tempfile::tempdir().unwrap();
        let path = file(dir.path(), &build(&[spec(Content::Rect)]));
        assert_eq!(read_page(&path, "page-0002.png"), Err(Error::OutOfRange));
        for bad in ["", "../page-0001.png", "page-0001.jpg", "/etc/passwd", "page-0000.png"] {
            assert_eq!(read_page(&path, bad), Err(Error::OutOfRange), "{bad}");
        }
    }

    #[test]
    fn a_file_past_the_size_limit_is_refused_without_reading_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("huge.pdf");
        let f = std::fs::File::create(&path).unwrap();
        f.set_len(MAX_FILE + 1).unwrap();
        drop(f);
        let started = std::time::Instant::now();
        assert_eq!(open(&path), Err(Error::TooLarge));
        assert_eq!(read_page(&path, &page_name(0)), Err(Error::TooLarge));
        assert!(started.elapsed().as_secs() < 5);
    }

    #[test]
    fn dispatch_by_extension_reaches_the_pdf_reader() {
        let dir = tempfile::tempdir().unwrap();
        let path = file(dir.path(), &build(&[spec(Content::Rect)]));
        assert_eq!(cbz::open_book(&path).unwrap().pages, ["page-0001.png"]);
        let upper = dir.path().join("Other.PDF");
        std::fs::copy(&path, &upper).unwrap();
        let bytes = cbz::read_book_page(&upper, "page-0001.png").unwrap();
        assert!(cbz::decode(&bytes).is_ok());
        // A PDF renamed to .cbz is a bad archive, not a book.
        let fake = dir.path().join("fake.cbz");
        std::fs::copy(&path, &fake).unwrap();
        assert!(matches!(cbz::open_book(&fake), Err(Error::Open(_))));
    }
}
