use std::io::Cursor;

use image::{
    codecs::{jpeg::JpegDecoder, png::PngDecoder},
    ImageDecoder, Limits,
};
use pdf_oxide::{
    api::{Pdf, PdfBuilder},
    editor::DocumentEditor,
    extractors::{self, PdfImage},
    writer::{ColorSpace, ImageData, ImageFormat, PageSize},
};
use rustler::{Binary, NifMap, NifResult, NifUnitEnum, NifUntaggedEnum};

use crate::{
    atoms,
    editor::{opened, OpenedEditor},
    error::{tagged_err, to_nif_err},
    open_editor::OpenEditor,
    warnings,
};

#[derive(NifUnitEnum, Debug, Clone, Copy)]
pub enum PaperNif {
    Letter,
    A4,
    Legal,
    A3,
}

#[derive(NifUntaggedEnum, Debug)]
pub enum PageSizeNif {
    Paper(PaperNif),
    Custom((f32, f32)),
}

impl From<PageSizeNif> for PageSize {
    fn from(size: PageSizeNif) -> Self {
        match size {
            PageSizeNif::Paper(PaperNif::Letter) => PageSize::Letter,
            PageSizeNif::Paper(PaperNif::A4) => PageSize::A4,
            PageSizeNif::Paper(PaperNif::Legal) => PageSize::Legal,
            PageSizeNif::Paper(PaperNif::A3) => PageSize::A3,
            PageSizeNif::Custom((width, height)) => PageSize::Custom(width, height),
        }
    }
}

#[derive(NifMap, Debug)]
pub struct TextCreateOptionsNif {
    title: Option<String>,
    author: Option<String>,
    subject: Option<String>,
    keywords: Option<String>,
    page_size: PageSizeNif,
    margin_top: f32,
    margin_bottom: f32,
    margin_left: f32,
    margin_right: f32,
    font_size: f32,
    line_height: f32,
}

#[derive(NifMap, Debug)]
pub struct ImageCreateOptionsNif {
    title: Option<String>,
    author: Option<String>,
    subject: Option<String>,
    page_size: PageSizeNif,
    margin_top: f32,
    margin_bottom: f32,
    margin_left: f32,
    margin_right: f32,
}

fn described(
    mut builder: PdfBuilder,
    title: Option<String>,
    author: Option<String>,
    subject: Option<String>,
) -> PdfBuilder {
    if let Some(title) = title {
        builder = builder.title(title);
    }
    if let Some(author) = author {
        builder = builder.author(author);
    }
    if let Some(subject) = subject {
        builder = builder.subject(subject);
    }

    builder
}

impl TextCreateOptionsNif {
    fn builder(self) -> PdfBuilder {
        let builder = PdfBuilder::new()
            .page_size(self.page_size.into())
            .margins(
                self.margin_left,
                self.margin_right,
                self.margin_top,
                self.margin_bottom,
            )
            .font_size(self.font_size)
            .line_height(self.line_height);
        let builder = match self.keywords {
            Some(keywords) => builder.keywords(keywords),
            None => builder,
        };

        described(builder, self.title, self.author, self.subject)
    }
}

impl ImageCreateOptionsNif {
    fn builder(self) -> PdfBuilder {
        let builder = PdfBuilder::new().page_size(self.page_size.into()).margins(
            self.margin_left,
            self.margin_right,
            self.margin_top,
            self.margin_bottom,
        );

        described(builder, self.title, self.author, self.subject)
    }
}

fn create(build: impl FnOnce() -> NifResult<Pdf>) -> NifResult<OpenedEditor> {
    create_from_bytes(|| build().map(Pdf::into_bytes))
}

// There is no `Closable` until the editor exists, so `warnings::drained`
// contains a panic in the layout or the parse of its output.
pub(crate) fn create_from_bytes(
    build: impl FnOnce() -> NifResult<Vec<u8>>,
) -> NifResult<OpenedEditor> {
    let editor = warnings::drained(|| {
        let bytes = build()?;

        DocumentEditor::from_bytes(bytes).map_err(to_nif_err)
    })?;

    opened(OpenEditor::new(editor))
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_from_markdown(content: &str, options: TextCreateOptionsNif) -> NifResult<OpenedEditor> {
    create(|| options.builder().from_markdown(content).map_err(to_nif_err))
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_from_html(content: &str, options: TextCreateOptionsNif) -> NifResult<OpenedEditor> {
    create(|| options.builder().from_html(content).map_err(to_nif_err))
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_from_plain_text(content: &str, options: TextCreateOptionsNif) -> NifResult<OpenedEditor> {
    create(|| options.builder().from_text(content).map_err(to_nif_err))
}

// Decoding holds several copies of an image's pixels, and an allocation failure
// aborts the node; these caps keep the peak near the one a render may reach.
const MAX_IMAGE_PIXELS: u64 = if usize::BITS >= 64 {
    128_000_000
} else {
    32_000_000
};

// Reads the header only, under the limits `from_png` decodes with.
fn png_header(bytes: &[u8]) -> Option<(u32, u32, u64)> {
    PngDecoder::with_limits(Cursor::new(bytes), Limits::default())
        .ok()
        .map(|decoder| {
            let (width, height) = decoder.dimensions();
            (width, height, decoder.total_bytes())
        })
}

fn ensure_pixel_budget(what: &str, width: u32, height: u32) -> NifResult<()> {
    if u64::from(width) * u64::from(height) > MAX_IMAGE_PIXELS {
        return Err(tagged_err(
            atoms::unsupported(),
            format!(
                "{what} is {width} × {height} pixels, over the {MAX_IMAGE_PIXELS} \
                 pixel limit; scale it down"
            ),
        ));
    }

    Ok(())
}

// The decoder reserves its whole buffer against this limit before reading a
// pixel. Checking it here reports a 16-bit color PNG that passes the pixel cap
// as `:unsupported` rather than as a decode failure.
fn ensure_png_buffer(what: &str, width: u32, height: u32, total_bytes: u64) -> NifResult<()> {
    let max_alloc = Limits::default().max_alloc.unwrap_or(u64::MAX);

    if total_bytes > max_alloc {
        return Err(tagged_err(
            atoms::unsupported(),
            format!(
                "{what} is {width} × {height} pixels, {total_bytes} bytes decoded, \
                 over the {max_alloc} byte limit; scale it down"
            ),
        ));
    }

    Ok(())
}

// The writer labels every JPEG 8-bit, and a header parse stops at the first
// scan, so the whole image is decoded here the way extraction will decode it.
fn ensure_jpeg_readable(what: &str, image: &ImageData) -> NifResult<()> {
    let unreadable = |e: &dyn std::fmt::Display| tagged_err(atoms::other(), format!("{what}: {e}"));

    ensure_pixel_budget(what, image.width, image.height)?;
    JpegDecoder::new(Cursor::new(&image.data)).map_err(|e| unreadable(&e))?;

    let color_space = match image.color_space {
        ColorSpace::DeviceGray => extractors::ColorSpace::DeviceGray,
        ColorSpace::DeviceRGB => extractors::ColorSpace::DeviceRGB,
        ColorSpace::DeviceCMYK => extractors::ColorSpace::DeviceCMYK,
    };
    PdfImage::new(
        image.width,
        image.height,
        color_space,
        8,
        extractors::ImageData::Jpeg(image.data.clone()),
    )
    .to_dynamic_image()
    .map(drop)
    .map_err(|e| unreadable(&e))
}

// Dispatching on the signature here, rather than through `from_bytes`, keeps an
// unrecognized format apart from a damaged image: the two share an error type
// the crate does not export.
pub(crate) fn decoded(what: &str, bytes: &[u8]) -> NifResult<ImageData> {
    let image = if bytes.starts_with(&[0xFF, 0xD8]) {
        ImageData::from_jpeg(bytes.to_vec())
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        if let Some((width, height, total_bytes)) = png_header(bytes) {
            ensure_pixel_budget(what, width, height)?;
            ensure_png_buffer(what, width, height, total_bytes)?;
        }
        ImageData::from_png(bytes)
    } else {
        return Err(tagged_err(
            atoms::unsupported(),
            format!("{what} is neither JPEG nor PNG"),
        ));
    }
    .map_err(|e| tagged_err(atoms::other(), format!("{what}: {e}")))?;

    // A zero dimension makes the page layout divide by zero.
    if image.width == 0 || image.height == 0 {
        return Err(tagged_err(
            atoms::other(),
            format!(
                "{what}: has no area ({} × {} pixels)",
                image.width, image.height
            ),
        ));
    }

    if image.format == ImageFormat::Jpeg {
        ensure_jpeg_readable(what, &image)?;
    }

    Ok(image)
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_from_images(
    images: Vec<Binary>,
    options: ImageCreateOptionsNif,
) -> NifResult<OpenedEditor> {
    create(|| {
        let images = images
            .iter()
            .enumerate()
            .map(|(index, bytes)| decoded(&format!("image {index}"), bytes.as_slice()))
            .collect::<NifResult<Vec<_>>>()?;

        options
            .builder()
            .from_image_data_multiple(images)
            .map_err(to_nif_err)
    })
}

#[cfg(test)]
mod tests {
    use pdf_oxide::{error::Result, PdfDocument};

    use super::*;
    use crate::metadata::read_metadata;

    fn reopened(pdf: Result<Pdf>) -> PdfDocument {
        PdfDocument::from_bytes(pdf.expect("layout succeeds").into_bytes()).expect("output parses")
    }

    #[test]
    fn upstream_still_ignores_keywords_on_images() {
        let mut png = std::io::Cursor::new(Vec::new());
        image::GrayImage::new(1, 1)
            .write_to(&mut png, image::ImageFormat::Png)
            .expect("png encodes");
        let image = ImageData::from_png(png.get_ref()).expect("png decodes");
        let doc = reopened(
            PdfBuilder::new()
                .keywords("kw")
                .from_image_data_multiple(vec![image]),
        );

        assert_eq!(read_metadata(&doc).keywords, None);
    }

    #[test]
    fn upstream_still_writes_cmyk_jpeg_without_decode() {
        // Just enough of a JPEG for its frame header to read as four components.
        let mut jpeg = vec![
            0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x14, 0x08, 0x00, 0x01, 0x00, 0x01, 0x04,
        ];
        jpeg.resize(32, 0);
        let image = ImageData::from_jpeg(jpeg).expect("header parses");
        let pdf = PdfBuilder::new()
            .from_image_data_multiple(vec![image])
            .expect("layout succeeds")
            .into_bytes();
        let has = |needle: &[u8]| pdf.windows(needle.len()).any(|w| w == needle);

        assert!(has(b"/DeviceCMYK"));
        assert!(!has(b"/Decode ") && !has(b"/Decode["));
    }
}
