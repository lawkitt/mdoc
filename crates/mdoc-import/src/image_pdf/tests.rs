//! The image builder at its seam: image bytes in, PDF out. Every image is
//! made here, with fictional content.

use super::*;
use image::{DynamicImage, ImageBuffer, Rgb, Rgba};

/// What the writer put on a one-page PDF.
#[derive(Debug)]
struct Built {
    media_box: (f64, f64),
    matrix: [f64; 6],
    width: u32,
    height: u32,
    color: String,
    filter: String,
    data: Vec<u8>,
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    find(haystack, needle).is_some()
}

/// The text after `key` up to the next delimiter.
fn value_after<'a>(text: &'a str, key: &str) -> &'a str {
    let start = text.find(key).unwrap_or_else(|| panic!("{key} in {text}")) + key.len();
    let rest = text[start..].trim_start();
    let end = rest.find([' ', '>', ']', '/']).unwrap_or(rest.len());
    &rest[..end]
}

fn numbers(text: &str) -> Vec<f64> {
    text.split_whitespace()
        .map(|number| number.parse().unwrap())
        .collect()
}

/// The single page of `pdf`.
fn page(pdf: &[u8]) -> Built {
    let text = String::from_utf8_lossy(pdf);
    assert!(text.starts_with("%PDF-1.4"));
    assert!(text.contains("/Count 1 "), "{text}");
    let media = &text[text.find("/MediaBox [").unwrap() + 11..];
    let media = numbers(&media[..media.find(']').unwrap()]);
    let image_head = &text[text.find("/Subtype /Image").unwrap()..];
    let length: usize = value_after(image_head, "/Length").parse().unwrap();
    let stream_start = find(pdf, b"/Subtype /Image").unwrap()
        + find(&pdf[find(pdf, b"/Subtype /Image").unwrap()..], b"stream\n").unwrap()
        + 7;
    // The content stream comes before the image's data, which may hold
    // anything.
    let head = &text[..text.find("/Subtype /Image").unwrap()];
    let content = &head[head.rfind("q ").unwrap() + 2..head.rfind(" cm").unwrap()];
    let matrix: [f64; 6] = numbers(content).try_into().unwrap();
    Built {
        media_box: (media[2], media[3]),
        matrix,
        width: value_after(image_head, "/Width").parse().unwrap(),
        height: value_after(image_head, "/Height").parse().unwrap(),
        color: value_after(image_head, "/ColorSpace /").to_owned(),
        filter: value_after(image_head, "/Filter /").to_owned(),
        data: pdf[stream_start..stream_start + length].to_vec(),
    }
}

/// `bytes` saved as `name` and taken through the file import seam: the
/// import asks OCR for its one page, and reading the file as the import
/// does gives the PDF it built and the animation frames it left out.
fn through_import(name: &str, bytes: &[u8]) -> ImagePdf {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(name);
    std::fs::write(&path, bytes).unwrap();
    match crate::import::prepare(&path, None, false) {
        Err(crate::import::ImportError::NeedsOcr(_, pages, _, count)) => {
            assert_eq!((pages, count), (vec![1], 1), "{name}");
        }
        other => panic!("{name}: {other:?}"),
    }
    let source = crate::import::Source::read(&path).unwrap();
    let (pdf, frames_left_out) = source
        .image_pdf(DEFAULT_DPI, &std::sync::atomic::AtomicBool::new(false))
        .unwrap()
        .unwrap();
    ImagePdf {
        pdf: pdf.bytes().to_vec(),
        pages: 1,
        frames_left_out,
    }
}

fn build_one(bytes: &[u8]) -> ImagePdf {
    build(&[bytes], DEFAULT_DPI).unwrap()
}

/// A JPEG `width` by `height` in `color`, as an encoder writes it (with
/// its own JFIF APP0 segment).
fn jpeg(width: u32, height: u32, color: [u8; 3]) -> Vec<u8> {
    let image = DynamicImage::ImageRgb8(ImageBuffer::from_pixel(width, height, Rgb(color)));
    let mut bytes = Vec::new();
    image
        .write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(
            &mut bytes, 90,
        ))
        .unwrap();
    bytes
}

/// `jpeg` without its first segment, the encoder's JFIF APP0.
fn without_app0(jpeg: &[u8]) -> Vec<u8> {
    assert_eq!(&jpeg[2..4], &[0xff, 0xe0]);
    let length = usize::from(u16::from_be_bytes([jpeg[4], jpeg[5]]));
    [&jpeg[..2], &jpeg[4 + length..]].concat()
}

/// `jpeg` with `segments` inserted right after its start-of-image marker.
fn with_segments(jpeg: &[u8], segments: &[Vec<u8>]) -> Vec<u8> {
    let mut out = jpeg[..2].to_vec();
    for segment in segments {
        out.extend_from_slice(segment);
    }
    out.extend_from_slice(&jpeg[2..]);
    out
}

fn segment(marker: u8, body: &[u8]) -> Vec<u8> {
    let mut segment = vec![0xff, marker];
    segment.extend_from_slice(&u16::try_from(body.len() + 2).unwrap().to_be_bytes());
    segment.extend_from_slice(body);
    segment
}

/// The GPS latitude 50° 27′ 0″ as three rationals: easy to find in bytes.
const LATITUDE: [u8; 24] = [
    50, 0, 0, 0, 1, 0, 0, 0, 27, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0,
];

/// A little-endian TIFF block as EXIF carries it: a fictional camera make,
/// an optional orientation and a GPS position.
fn exif_tiff(orientation: Option<u16>) -> Vec<u8> {
    let mut tiff = b"II*\x00".to_vec();
    tiff.extend_from_slice(&8u32.to_le_bytes());
    let entries: u16 = if orientation.is_some() { 3 } else { 2 };
    let ifd_end = 8 + 2 + 12 * u32::from(entries) + 4;
    let make_at = ifd_end;
    let make = b"FictionalCam\x00\x00";
    let gps_at = make_at + make.len() as u32;
    let latitude_at = gps_at + 2 + 2 * 12 + 4;
    let entry = |tiff: &mut Vec<u8>, tag: u16, kind: u16, count: u32, value: u32| {
        tiff.extend_from_slice(&tag.to_le_bytes());
        tiff.extend_from_slice(&kind.to_le_bytes());
        tiff.extend_from_slice(&count.to_le_bytes());
        tiff.extend_from_slice(&value.to_le_bytes());
    };
    tiff.extend_from_slice(&entries.to_le_bytes());
    entry(&mut tiff, 0x010f, 2, 13, make_at);
    if let Some(orientation) = orientation {
        entry(&mut tiff, 0x0112, 3, 1, u32::from(orientation));
    }
    entry(&mut tiff, 0x8825, 4, 1, gps_at);
    tiff.extend_from_slice(&0u32.to_le_bytes());
    tiff.extend_from_slice(make);
    // GPS: latitude reference N, then the latitude.
    tiff.extend_from_slice(&2u16.to_le_bytes());
    entry(&mut tiff, 0x0001, 2, 2, u32::from(b'N'));
    entry(&mut tiff, 0x0002, 5, 3, latitude_at);
    tiff.extend_from_slice(&0u32.to_le_bytes());
    tiff.extend_from_slice(&LATITUDE);
    tiff
}

fn app1_exif(orientation: Option<u16>) -> Vec<u8> {
    segment(
        0xe1,
        &[b"Exif\x00\x00".as_slice(), &exif_tiff(orientation)].concat(),
    )
}

fn png(image: &DynamicImage) -> Vec<u8> {
    let mut bytes = Vec::new();
    image
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .unwrap();
    bytes
}

fn inflate(data: &[u8]) -> Vec<u8> {
    use std::io::Read;
    let mut out = Vec::new();
    flate2::read::ZlibDecoder::new(data)
        .read_to_end(&mut out)
        .unwrap();
    out
}

/// Where the unit square's corner (`u`, `v`) lands on the page, as a
/// corner name ("top-left" …), `v` = 1 being the image's first row.
fn corner(matrix: [f64; 6], (page_width, page_height): (f64, f64), u: f64, v: f64) -> String {
    let [a, b, c, d, e, f] = matrix;
    let (x, y) = (a * u + c * v + e, b * u + d * v + f);
    let near = |value: f64, target: f64| (value - target).abs() < 1e-6;
    let horizontal = if near(x, 0.) {
        "left"
    } else {
        assert!(near(x, page_width), "{x}");
        "right"
    };
    let vertical = if near(y, 0.) {
        "bottom"
    } else {
        assert!(near(y, page_height), "{y}");
        "top"
    };
    format!("{vertical}-{horizontal}")
}

/// Each EXIF orientation draws the stored image upright: the stored
/// top-left and top-right pixels land where a viewer shows them, and a
/// quarter turn swaps the page's sides. The JPEG passes through, so the
/// orientation is the matrix's alone.
#[test]
fn every_exif_orientation_is_drawn_upright_by_the_page_matrix() {
    // (orientation, stored top-left lands, stored top-right lands)
    let expected = [
        (1, "top-left", "top-right"),
        (2, "top-right", "top-left"),
        (3, "bottom-right", "bottom-left"),
        (4, "bottom-left", "bottom-right"),
        (5, "top-left", "bottom-left"),
        (6, "top-right", "bottom-right"),
        (7, "bottom-right", "top-right"),
        (8, "bottom-left", "top-left"),
    ];
    let source = jpeg(40, 20, [200, 30, 30]);
    for (orientation, top_left, top_right) in expected {
        let photo = with_segments(&source, &[app1_exif(Some(orientation))]);
        let built = build_one(&photo);
        let page = page(&built.pdf);
        let (stored_width, stored_height) = (40. * 72. / 150., 20. * 72. / 150.);
        let expected_box = if orientation >= 5 {
            (stored_height, stored_width)
        } else {
            (stored_width, stored_height)
        };
        assert_eq!(page.media_box, expected_box, "orientation {orientation}");
        assert_eq!((page.width, page.height), (40, 20));
        assert_eq!(page.filter, "DCTDecode", "orientation {orientation}");
        assert_eq!(
            corner(page.matrix, page.media_box, 0., 1.),
            top_left,
            "orientation {orientation}"
        );
        assert_eq!(
            corner(page.matrix, page.media_box, 1., 1.),
            top_right,
            "orientation {orientation}"
        );
    }
}

/// A JPEG at or under 4,500 pixels passes through byte for byte, without
/// its metadata: EXIF with GPS and camera, XMP, ICC, Photoshop resources,
/// comments, and what follows its end (a phone's appended preview). Adobe's
/// APP14 stays, since the decoder needs it.
#[test]
fn a_gps_tagged_jpeg_passes_through_without_any_metadata() {
    let clean = jpeg(64, 48, [90, 160, 60]);
    let adobe = segment(0xee, b"Adobe\x00\x64\x00\x00\x00\x00\x01");
    let metadata = [
        app1_exif(Some(1)),
        segment(
            0xe1,
            b"http://ns.adobe.com/xap/1.0/\x00<x:xmpmeta>Fictional Street 12</x:xmpmeta>",
        ),
        segment(0xe2, b"ICC_PROFILE\x00\x01\x01fictional-profile"),
        segment(0xed, b"Photoshop 3.0\x008BIM fictional caption"),
        segment(0xfe, b"Taken at Fictional Street 12"),
    ];
    let mut segments = metadata.to_vec();
    segments.push(adobe.clone());
    let mut photo = with_segments(&clean, &segments);
    photo.extend_from_slice(b"MPF-PREVIEW-AFTER-EOI");
    let built = build_one(&photo);
    let page = page(&built.pdf);
    assert_eq!(page.filter, "DCTDecode");
    assert_eq!(page.color, "DeviceRGB");
    // Byte for byte the encoder's file, less its JFIF segment, with the
    // Adobe segment where it was.
    assert_eq!(page.data, with_segments(&without_app0(&clean), &[adobe]));
    for leaked in [
        b"Exif".as_slice(),
        b"FictionalCam",
        &LATITUDE,
        b"xmpmeta",
        b"ICC_PROFILE",
        b"8BIM",
        b"Fictional Street",
        b"MPF-PREVIEW",
        b"JFIF",
    ] {
        assert!(
            !contains(&built.pdf, leaked),
            "{}",
            String::from_utf8_lossy(leaked)
        );
    }
}

/// Transparency goes on white: a clear pixel becomes white, a half-clear
/// red one pink. A lossless source stays lossless (Flate).
#[test]
fn transparency_is_composited_on_white() {
    let rgba = ImageBuffer::from_fn(2, 1, |x, _| {
        if x == 0 {
            Rgba([255, 0, 0, 0])
        } else {
            Rgba([255, 0, 0, 128])
        }
    });
    let page = page(&through_import("alpha.png", &png(&DynamicImage::ImageRgba8(rgba))).pdf);
    assert_eq!(
        (page.filter.as_str(), page.color.as_str()),
        ("FlateDecode", "DeviceRGB")
    );
    assert_eq!(inflate(&page.data), [255, 255, 255, 255, 127, 127]);
    // Gray with alpha stays gray.
    let gray = ImageBuffer::from_fn(2, 1, |x, _| {
        image::LumaA([0u8, if x == 0 { 0 } else { 255 }])
    });
    let page = self::page(&through_import("gray.png", &png(&DynamicImage::ImageLumaA8(gray))).pdf);
    assert_eq!(page.color, "DeviceGray");
    assert_eq!(inflate(&page.data), [255, 0]);
}

/// A minimal 8×8 baseline CMYK JPEG in one flat colour, the way Adobe
/// writes CMYK (an APP14 segment, inverted samples): each component is one
/// block holding only its DC value. Samples are 0 or 255.
fn cmyk_jpeg(stored: [u8; 4]) -> Vec<u8> {
    let mut jpeg = vec![0xff, 0xd8];
    jpeg.extend(segment(0xee, b"Adobe\x00\x64\x00\x00\x00\x00\x00"));
    // One quantization table: 16 for the DC term, so a flat block of 0 or
    // 255 is a DC of -64 or 64 (category 7).
    let mut dqt = vec![0x00, 16];
    dqt.extend([1u8; 63]);
    jpeg.extend(segment(0xdb, &dqt));
    let mut sof = vec![8, 0, 8, 0, 8, 4];
    for id in 1..=4 {
        sof.extend([id, 0x11, 0]);
    }
    jpeg.extend(segment(0xc0, &sof));
    // DC table: category 7 is the only code ("0"); AC table: end of block
    // is the only code ("0").
    let mut dc = vec![0x00, 1];
    dc.extend([0u8; 15]);
    dc.push(7);
    jpeg.extend(segment(0xc4, &dc));
    let mut ac = vec![0x10, 1];
    ac.extend([0u8; 15]);
    ac.push(0);
    jpeg.extend(segment(0xc4, &ac));
    let mut sos = vec![4];
    for id in 1..=4 {
        sos.extend([id, 0x00]);
    }
    sos.extend([0, 63, 0]);
    jpeg.extend(segment(0xda, &sos));
    // Per block: DC code, 7 magnitude bits (64 or its complement), EOB.
    let mut bits = Vec::new();
    for sample in stored {
        bits.push(0);
        let magnitude: u8 = if sample >= 128 {
            0b100_0000
        } else {
            0b011_1111
        };
        bits.extend((0..7).rev().map(|bit| (magnitude >> bit) & 1));
        bits.push(0);
    }
    while bits.len() % 8 != 0 {
        bits.push(1);
    }
    for byte in bits.chunks(8) {
        let byte = byte.iter().fold(0u8, |acc, bit| acc << 1 | bit);
        jpeg.push(byte);
        if byte == 0xff {
            jpeg.push(0);
        }
    }
    jpeg.extend([0xff, 0xd9]);
    jpeg
}

/// CMYK can't pass through: it is decoded to RGB and stored as a JPEG.
#[test]
fn cmyk_becomes_rgb() {
    // Red in CMYK is no cyan, full magenta and yellow, no black; Adobe
    // stores the samples inverted.
    let red = cmyk_jpeg([255, 0, 0, 255]);
    let page = page(&through_import("cmyk.jpg", &red).pdf);
    assert_eq!(
        (page.filter.as_str(), page.color.as_str()),
        ("DCTDecode", "DeviceRGB")
    );
    let decoded = image::load_from_memory(&page.data).unwrap().into_rgb8();
    assert_eq!(decoded.dimensions(), (8, 8));
    let pixel = decoded.get_pixel(4, 4).0;
    assert!(
        pixel[0] > 200 && pixel[1] < 60 && pixel[2] < 60,
        "{pixel:?}"
    );
}

pub(crate) fn gif(colors: &[[u8; 4]]) -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut encoder = image::codecs::gif::GifEncoder::new(&mut bytes);
        encoder
            .encode_frames(
                colors
                    .iter()
                    .map(|&color| image::Frame::new(ImageBuffer::from_pixel(4, 4, Rgba(color)))),
            )
            .unwrap();
    }
    bytes
}

/// A still lossless WebP, as image's encoder writes it.
fn webp_still(color: [u8; 4]) -> Vec<u8> {
    let mut bytes = Vec::new();
    image::codecs::webp::WebPEncoder::new_lossless(&mut bytes)
        .encode(&[color; 16].concat(), 4, 4, image::ExtendedColorType::Rgba8)
        .unwrap();
    bytes
}

/// An animated WebP whose frames are `colors`, each a lossless 4×4 frame.
fn webp_animated(colors: &[[u8; 4]]) -> Vec<u8> {
    let chunk = |fourcc: &[u8], data: &[u8]| {
        let mut chunk = fourcc.to_vec();
        chunk.extend_from_slice(&(data.len() as u32).to_le_bytes());
        chunk.extend_from_slice(data);
        if data.len() % 2 == 1 {
            chunk.push(0);
        }
        chunk
    };
    let three = |value: u32| value.to_le_bytes()[..3].to_vec();
    // Canvas 4×4, animation and alpha flags.
    let mut vp8x = vec![0x12, 0, 0, 0];
    vp8x.extend(three(3));
    vp8x.extend(three(3));
    let mut body = b"WEBP".to_vec();
    body.extend(chunk(b"VP8X", &vp8x));
    body.extend(chunk(b"ANIM", &[255, 255, 255, 255, 0, 0]));
    for &color in colors {
        let still = webp_still(color);
        // The still's VP8L chunk, as the frame's data.
        let frame_data = &still[12..];
        let mut anmf = Vec::new();
        anmf.extend(three(0));
        anmf.extend(three(0));
        anmf.extend(three(3));
        anmf.extend(three(3));
        anmf.extend(three(100));
        anmf.push(0);
        anmf.extend_from_slice(frame_data);
        body.extend(chunk(b"ANMF", &anmf));
    }
    let mut webp = b"RIFF".to_vec();
    webp.extend_from_slice(&(body.len() as u32).to_le_bytes());
    webp.extend(body);
    webp
}

/// A PNG header claiming `width` by `height` RGBA pixels, with a token of
/// image data: what a decompression bomb looks like before decoding.
fn png_claiming(width: u32, height: u32) -> Vec<u8> {
    let chunk = |kind: &[u8], data: &[u8]| {
        let mut chunk = (data.len() as u32).to_be_bytes().to_vec();
        let mut crc = flate2::Crc::new();
        crc.update(kind);
        crc.update(data);
        chunk.extend_from_slice(kind);
        chunk.extend_from_slice(data);
        chunk.extend_from_slice(&crc.sum().to_be_bytes());
        chunk
    };
    let mut ihdr = width.to_be_bytes().to_vec();
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend(chunk(b"IHDR", &ihdr));
    png.extend(chunk(b"IDAT", &deflate(&[0; 64])));
    png.extend(chunk(b"IEND", &[]));
    png
}

/// The limits refuse a bomb before decoding it: by its sides, and by the
/// memory its pixels would take.
#[test]
fn limits_refuse_a_decompression_bomb() {
    for (width, height) in [(100_000, 100_000), (20_000, 20_000)] {
        assert!(
            matches!(
                build(&[&png_claiming(width, height)], DEFAULT_DPI),
                Err(ImageError::TooLarge)
            ),
            "{width}×{height}"
        );
    }
}

/// The test images the import-seam tests share, written to `dir`.
pub(crate) fn write_photo(dir: &Path, name: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    let photo = with_segments(&jpeg(64, 48, [90, 160, 60]), &[app1_exif(Some(6))]);
    std::fs::write(&path, photo).unwrap();
    path
}

/// A small gray PNG, a second page beside [`write_photo`]'s.
pub(crate) fn small_png() -> Vec<u8> {
    png(&DynamicImage::ImageLuma8(ImageBuffer::from_pixel(
        20,
        30,
        image::Luma([200]),
    )))
}

/// At the import seam: an image file in, an import or its error out.
mod import_seam {
    use super::{ImageError, write_photo};
    use crate::import::{
        ImportError, prepare, prepare_images_cancellable, supported_extension, supported_source,
    };
    use std::path::Path;

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// A photo imports as one scanned page: without OCR installed the
    /// import asks for it, naming the photo; without OCR at all there is
    /// no text. Nothing is written beside the photo.
    #[test]
    fn a_photo_imports_as_one_scanned_page() {
        let dir = tempfile::tempdir().unwrap();
        let photo = write_photo(dir.path(), "Lease photo.jpg");
        match prepare(&photo, None, false) {
            Err(ImportError::NeedsOcr(path, pages, _, page_count)) => {
                assert_eq!(path, std::path::absolute(&photo).unwrap());
                assert_eq!((pages, page_count), (vec![1], 1));
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            prepare(&photo, None, true),
            Err(ImportError::NoNativeText)
        ));
        assert_eq!(names(dir.path()), ["Lease photo.jpg"]);
    }

    /// Photos picked together import as one document, a page each, as a
    /// scan does; nothing is written beside them.
    #[test]
    fn photos_picked_together_import_as_one_document() {
        let dir = tempfile::tempdir().unwrap();
        let first = write_photo(dir.path(), "page-1.jpg");
        let second = dir.path().join("page-2.png");
        std::fs::write(&second, super::small_png()).unwrap();
        let pages = [first.clone(), second];
        let cancel = std::sync::atomic::AtomicBool::new(false);
        match prepare_images_cancellable(&pages, None, false, &cancel) {
            Err(ImportError::NeedsOcr(path, pages, _, page_count)) => {
                assert_eq!(path, std::path::absolute(&first).unwrap());
                assert_eq!((pages, page_count), (vec![1, 2], 2));
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            prepare_images_cancellable(&pages, None, true, &cancel),
            Err(ImportError::NoNativeText)
        ));
        assert_eq!(names(dir.path()), ["page-1.jpg", "page-2.png"]);
        // A page that isn't an image, or none at all, is refused.
        let text = dir.path().join("notes.txt");
        std::fs::write(&text, "Not a photo.").unwrap();
        for pages in [vec![first, text], vec![]] {
            assert!(matches!(
                prepare_images_cancellable(&pages, None, false, &cancel),
                Err(ImportError::Image(ImageError::Unreadable))
            ));
        }
    }

    /// Images are admitted by extension, and by content when renamed.
    #[test]
    fn images_are_admitted_by_extension_and_content() {
        let dir = tempfile::tempdir().unwrap();
        let photo = write_photo(dir.path(), "photo.jpg");
        let renamed = dir.path().join("photo.bin");
        std::fs::copy(&photo, &renamed).unwrap();
        assert!(supported_source(&renamed));
        assert!(matches!(
            prepare(&renamed, None, false),
            Err(ImportError::NeedsOcr(..))
        ));
        for name in ["a.jpg", "a.JPEG", "a.png", "a.webp", "a.gif"] {
            assert!(supported_extension(Path::new(name)), "{name}");
        }
        assert!(supported_extension(Path::new("a.heic")));
    }

    const CHILD_PHOTO: &str = "MDOC_TEST_IMAGE_IMPORT_PHOTO";

    /// Nothing decoded or rendered reaches disk: an image's import, run in a
    /// child process whose temporary folder is an empty one, leaves that
    /// folder empty.
    #[test]
    fn an_image_import_writes_nothing_to_the_temporary_folder() {
        let dir = tempfile::tempdir().unwrap();
        let temp = dir.path().join("temp");
        std::fs::create_dir(&temp).unwrap();
        let photo = write_photo(dir.path(), "photo.jpg");
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "image_pdf::tests::import_seam::child_imports_a_photo",
                "--include-ignored",
            ])
            .env(CHILD_PHOTO, &photo)
            .env("TMP", &temp)
            .env("TEMP", &temp)
            .env("TMPDIR", &temp)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{stdout}");
        assert!(stdout.contains("1 passed"), "{stdout}");
        assert!(names(&temp).is_empty(), "{:?}", names(&temp));
    }

    /// The child of the test above.
    #[test]
    #[ignore = "run by an_image_import_writes_nothing_to_the_temporary_folder"]
    fn child_imports_a_photo() {
        let photo = std::env::var_os(CHILD_PHOTO).expect("run by its parent test");
        let temp = std::env::var_os("TMP")
            .or_else(|| std::env::var_os("TMPDIR"))
            .unwrap();
        assert_eq!(
            std::fs::canonicalize(std::env::temp_dir()).unwrap(),
            std::fs::canonicalize(temp).unwrap()
        );
        let photo = Path::new(&photo);
        assert!(matches!(
            prepare(photo, None, false),
            Err(ImportError::NeedsOcr(..))
        ));
        let built = super::build_one(&std::fs::read(photo).unwrap());
        assert_eq!(built.pages, 1);
    }
}

/// A JPEG missing a table its scan uses can't be decoded, so it doesn't
/// pass through as a page OCR would read broken: the decoder refuses it,
/// at the builder and at the import.
#[test]
fn a_jpeg_missing_its_tables_is_refused() {
    let clean = jpeg(64, 48, [90, 160, 60]);
    for marker in [0xdb, 0xc4] {
        // The file without its quantization (DB) or Huffman (C4) tables.
        let mut broken = clean[..2].to_vec();
        let mut at = 2;
        while at + 4 <= clean.len() && clean[at] == 0xff {
            let kind = clean[at + 1];
            let length = usize::from(u16::from_be_bytes([clean[at + 2], clean[at + 3]]));
            if kind != marker {
                broken.extend_from_slice(&clean[at..at + 2 + length]);
            }
            at += 2 + length;
            if kind == 0xda {
                broken.extend_from_slice(&clean[at..]);
                break;
            }
        }
        assert!(
            matches!(build(&[&broken], DEFAULT_DPI), Err(ImageError::Unreadable)),
            "without {marker:02x}"
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("broken.jpg");
        std::fs::write(&path, &broken).unwrap();
        assert!(matches!(
            crate::import::prepare(&path, None, false),
            Err(crate::import::ImportError::Image(ImageError::Unreadable))
        ));
    }
}

/// Of APP14, only Adobe's colour-transform marker travels, rebuilt from its
/// fixed fields: an application's own APP14 data doesn't.
#[test]
fn only_adobe_s_colour_marker_survives_from_app14() {
    let clean = jpeg(64, 48, [90, 160, 60]);
    let adobe = b"Adobe\x00\x64\x00\x00\x00\x00\x01";
    let photo = with_segments(
        &clean,
        &[
            segment(0xee, &[adobe.as_slice(), b"PRIVATE-TRAILER"].concat()),
            segment(0xee, b"VendorPrivate fictional data"),
        ],
    );
    let built = build_one(&photo);
    let page = page(&built.pdf);
    assert_eq!(
        page.data,
        with_segments(&without_app0(&clean), &[segment(0xee, adobe)])
    );
    for leaked in [b"PRIVATE-TRAILER".as_slice(), b"VendorPrivate"] {
        assert!(
            !contains(&built.pdf, leaked),
            "{}",
            String::from_utf8_lossy(leaked)
        );
    }
}

/// A JPEG whose comment holds `%PDF-` is still a JPEG: its own signature
/// comes first, at the import as at the Original.
#[test]
fn an_image_mentioning_pdf_is_still_an_image() {
    let photo = with_segments(
        &jpeg(64, 48, [90, 160, 60]),
        &[segment(0xfe, b"%PDF-1.7 fictional comment")],
    );
    assert!(!crate::import::is_pdf(&photo));
    let built = through_import("mention.jpg", &photo);
    assert!(!contains(&built.pdf, b"fictional comment"));
}

/// The copy a phone keeps (#1021): the same pixels without metadata, its
/// orientation kept as the one tag left.
mod kept_copy {
    use super::*;

    const XMP: &[u8] = b"http://ns.adobe.com/xap/1.0/\x00<x:xmpmeta>Fictional Studio</x:xmpmeta>";

    /// What no kept copy may hold: the GPS rationals, the camera, XMP, a
    /// comment.
    fn assert_no_metadata(bytes: &[u8]) {
        for needle in [
            LATITUDE.as_slice(),
            b"FictionalCam",
            b"xmpmeta",
            b"Fictional Studio",
            b"A fictional comment",
        ] {
            assert!(
                !contains(bytes, needle),
                "{}",
                String::from_utf8_lossy(needle)
            );
        }
    }

    fn orientation(bytes: &[u8]) -> u8 {
        use image::ImageDecoder;
        image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .unwrap()
            .into_decoder()
            .unwrap()
            .orientation()
            .unwrap()
            .to_exif()
    }

    fn pixels(bytes: &[u8]) -> Vec<u8> {
        image::load_from_memory(bytes)
            .unwrap()
            .into_rgba8()
            .into_raw()
    }

    /// A JPEG keeps its scan data byte for byte; EXIF with its GPS, XMP,
    /// comments and appended data go, the orientation stays.
    #[test]
    fn a_jpeg_keeps_its_pixels_and_orientation_only() {
        let plain = jpeg(40, 30, [90, 160, 60]);
        let comment = segment(0xfe, b"A fictional comment");
        for orientation in [None, Some(1), Some(6), Some(8)] {
            let tagged = [
                with_segments(
                    &plain,
                    &[app1_exif(orientation), segment(0xe1, XMP), comment.clone()],
                ),
                b"appended preview".to_vec(),
            ]
            .concat();
            let kept = without_metadata(&tagged).unwrap();
            assert_no_metadata(&kept);
            assert!(!contains(&kept, b"appended preview"));
            let scan = &plain[find(&plain, &[0xff, 0xda]).unwrap()..];
            assert!(kept.ends_with(scan));
            let expected = orientation.map_or(1, |o| o as u8);
            assert_eq!(self::orientation(&kept), expected, "{orientation:?}");
            if expected == 1 {
                assert_eq!(kept, without_app0(&plain));
            }
            assert_eq!(pixels(&kept), pixels(&plain));
        }
    }

    fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut chunk = (data.len() as u32).to_be_bytes().to_vec();
        chunk.extend_from_slice(kind);
        chunk.extend_from_slice(data);
        let mut crc = flate2::Crc::new();
        crc.update(kind);
        crc.update(data);
        chunk.extend_from_slice(&crc.sum().to_be_bytes());
        chunk
    }

    /// `png` with `chunks` inserted right after its header chunk.
    fn png_with(png: &[u8], chunks: &[Vec<u8>]) -> Vec<u8> {
        let after_header = 8 + 25;
        [&png[..after_header], &chunks.concat(), &png[after_header..]].concat()
    }

    /// A PNG keeps its image data and transparency; EXIF, text and time
    /// chunks go, the orientation stays.
    #[test]
    fn a_png_keeps_its_pixels_and_orientation_only() {
        let plain = png(&DynamicImage::ImageRgba8(ImageBuffer::from_pixel(
            6,
            4,
            Rgba([10, 200, 30, 128]),
        )));
        for orientation in [None, Some(6)] {
            let tagged = png_with(
                &plain,
                &[
                    png_chunk(b"eXIf", &exif_tiff(orientation)),
                    png_chunk(b"tEXt", b"Comment\x00A fictional comment"),
                    png_chunk(
                        b"iTXt",
                        &[b"XML:com.adobe.xmp\x00\x00\x00\x00\x00".as_slice(), XMP].concat(),
                    ),
                    png_chunk(b"tIME", &[0x07, 0xea, 3, 14, 9, 26, 53]),
                ],
            );
            let kept = without_metadata(&tagged).unwrap();
            assert_no_metadata(&kept);
            assert!(!contains(&kept, b"tEXt") && !contains(&kept, b"tIME"));
            let expected = orientation.map_or(1, |o| o as u8);
            assert_eq!(self::orientation(&kept), expected);
            assert_eq!(pixels(&kept), pixels(&plain));
            if expected == 1 {
                assert_eq!(kept, plain);
            }
        }
    }

    /// An extended WebP keeps its image; EXIF, XMP and the profile go with
    /// their flags, the orientation stays.
    #[test]
    fn a_webp_keeps_its_pixels_and_orientation_only() {
        let still = webp_still([10, 200, 30, 255]);
        let chunk = |fourcc: &[u8], data: &[u8]| {
            let mut chunk = fourcc.to_vec();
            chunk.extend_from_slice(&(data.len() as u32).to_le_bytes());
            chunk.extend_from_slice(data);
            if data.len() % 2 == 1 {
                chunk.push(0);
            }
            chunk
        };
        // Canvas 4×4, with the ICC, EXIF and XMP flags.
        let vp8x = [0x2c, 0, 0, 0, 3, 0, 0, 3, 0, 0];
        for orientation in [None, Some(6)] {
            let mut body = b"WEBP".to_vec();
            body.extend(chunk(b"VP8X", &vp8x));
            body.extend(chunk(b"ICCP", b"Fictional Studio profile"));
            body.extend_from_slice(&still[12..]);
            body.extend(chunk(b"EXIF", &exif_tiff(orientation)));
            body.extend(chunk(b"XMP ", XMP));
            let tagged = [
                b"RIFF".as_slice(),
                &(body.len() as u32).to_le_bytes(),
                &body,
            ]
            .concat();
            let kept = without_metadata(&tagged).unwrap();
            assert_no_metadata(&kept);
            assert!(!contains(&kept, b"ICCP") && !contains(&kept, b"XMP "));
            let expected = orientation.map_or(1, |o| o as u8);
            assert_eq!(self::orientation(&kept), expected);
            assert_eq!(kept[20], if expected == 1 { 0 } else { 0x08 });
            assert_eq!(
                u32::from_le_bytes(kept[4..8].try_into().unwrap()) as usize,
                kept.len() - 8
            );
            assert_eq!(pixels(&kept), pixels(&still));
        }
        // A simple WebP has nothing to strip.
        assert_eq!(without_metadata(&still).unwrap(), still);
    }

    #[test]
    fn webp_drops_private_chunks_inside_and_outside_the_riff_and_animation_frames() {
        let plain = webp_animated(&[[200, 0, 0, 255], [0, 200, 0, 128]]);
        let frame_at = find(&plain, b"ANMF").unwrap();
        let size_at = frame_at + 4;
        let size = u32::from_le_bytes(plain[size_at..size_at + 4].try_into().unwrap());
        let frame_end = frame_at + 8 + size as usize;

        let mut tagged = plain.clone();
        let nested = b"priv\x04\x00\x00\x00noteXMP \x04\x00\x00\x00data";
        tagged.splice(frame_end..frame_end, nested.iter().copied());
        tagged[size_at..size_at + 4].copy_from_slice(&(size + nested.len() as u32).to_le_bytes());
        tagged.extend_from_slice(b"priv\x04\x00\x00\x00name");
        let riff_size = (tagged.len() - 8) as u32;
        tagged[4..8].copy_from_slice(&riff_size.to_le_bytes());
        tagged.extend_from_slice(b"TAIL\x04\x00\x00\x00text");
        assert_eq!(without_metadata(&tagged).unwrap(), plain);

        // A chunk that overflows the declared RIFF boundary is malformed
        // even when the missing bytes are present after that boundary.
        tagged[4..8].copy_from_slice(&(riff_size - 1).to_le_bytes());
        assert!(without_metadata(&tagged).is_none());
    }

    /// A GIF keeps its frames and looping; comments and other application
    /// blocks (XMP) go.
    #[test]
    fn a_gif_keeps_its_frames_only() {
        let animated = gif(&[[200, 0, 0, 255], [0, 200, 0, 255]]);
        let comment = b"\x21\xfe\x13A fictional comment\x00".to_vec();
        let xmp = [
            b"\x21\xff\x0bXMP DataXMP".as_slice(),
            &[16],
            b"Fictional Studio",
            &[0],
        ]
        .concat();
        let trailer = animated.len() - 1;
        let tagged = [&animated[..trailer], &comment, &xmp, &animated[trailer..]].concat();
        let kept = without_metadata(&tagged).unwrap();
        assert_no_metadata(&kept);
        assert_eq!(kept, animated);
        assert_eq!(later_frames(ImageFormat::Gif, &kept), 1);
    }
}
