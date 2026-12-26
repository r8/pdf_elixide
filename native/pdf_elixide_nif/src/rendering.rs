use std::collections::HashSet;

use pdf_oxide::{
    document::PageInfo,
    geometry::Rect,
    rendering::{
        flatten_to_images, render_output_size, render_output_size_fit, render_page,
        render_page_fit, render_page_region, render_separation, render_separations, ImageFormat,
        OutputSize, RenderOptions, RenderedImage, SeparationPlate, DEFAULT_MAX_OUTPUT_PIXELS,
    },
    PdfDocument,
};
use rustler::{Binary, Env, NifMap, NifResult, NifTuple, NifUnitEnum, OwnedBinary, ResourceArc};

use crate::{
    atoms,
    binary::owned_binary,
    error::{tagged_err, to_nif_err},
    geometry::{rect_from_nif, RectNif},
    pages::ensure_page_in_range,
    resource::DocumentResource,
};

// Allocation failure aborts the node and cannot be caught by `contain_panic`;
// cap the raster before upstream allocates it.
const MAX_RENDER_PIXELS: u64 = if usize::BITS >= 64 {
    256_000_000
} else {
    // Allow for simultaneous raster copies within the smaller 32-bit address space.
    64_000_000
};

// Raw RGBA is premultiplied, tightly packed and starts at the top-left.
#[derive(NifUnitEnum, Debug, Clone, Copy)]
pub enum RenderFormatNif {
    Png,
    Jpeg,
    Rgba8,
}

impl From<RenderFormatNif> for ImageFormat {
    fn from(format: RenderFormatNif) -> Self {
        match format {
            RenderFormatNif::Png => ImageFormat::Png,
            RenderFormatNif::Jpeg => ImageFormat::Jpeg,
            RenderFormatNif::Rgba8 => ImageFormat::RawRgba8,
        }
    }
}

// Alpha is always 1.0; Elixir uses `nil` for no background.
#[derive(NifTuple, Debug)]
pub struct BackgroundNif {
    r: f32,
    g: f32,
    b: f32,
    a: f32,
}

#[derive(NifTuple, Debug)]
pub struct FitNif {
    width: u32,
    height: u32,
}

#[derive(NifMap, Debug)]
pub struct RenderOptionsNif {
    dpi: u32,
    format: RenderFormatNif,
    background: Option<BackgroundNif>,
    render_annotations: bool,
    jpeg_quality: u8,
    exclude_layers: Vec<String>,
    fit: Option<FitNif>,
    region: Option<RectNif>,
    max_output_pixels: Option<u64>,
}

#[derive(NifMap, Debug)]
pub struct DpiOptionsNif {
    dpi: u32,
}

#[derive(NifMap)]
#[rustler(encode)]
pub struct RenderedPageNif<'a> {
    data: Binary<'a>,
    width: u32,
    height: u32,
    format: RenderFormatNif,
}

#[derive(NifMap)]
#[rustler(encode)]
pub struct SeparationPlateNif<'a> {
    ink_name: String,
    data: Binary<'a>,
    width: u32,
    height: u32,
}

impl RenderOptionsNif {
    // Upstream cannot combine fit scaling with a DPI-based region crop.
    fn validate(&self) -> NifResult<()> {
        if self.fit.is_some() && self.region.is_some() {
            return Err(tagged_err(
                atoms::unsupported(),
                ":fit and :region cannot be combined",
            ));
        }

        Ok(())
    }

    fn to_upstream(&self) -> RenderOptions {
        // `scale_override` is crate-private upstream, so no struct literal.
        let mut options = RenderOptions::with_dpi(self.dpi);
        options.format = self.format.into();
        options.background = self.background.as_ref().map(|bg| [bg.r, bg.g, bg.b, bg.a]);
        options.render_annotations = self.render_annotations;
        options.jpeg_quality = self.jpeg_quality;
        options.excluded_layers = self.exclude_layers.iter().cloned().collect::<HashSet<_>>();
        // Resolve the cap here so default renders cannot be silently downscaled upstream.
        options.max_output_pixels = self.max_output_pixels.unwrap_or(MAX_RENDER_PIXELS);

        options
    }
}

// Count spot lanes as full pixmaps to conservatively budget their allocation.
fn within_budget(pixels: u64, buffers: u64) -> bool {
    pixels.saturating_mul(buffers) <= MAX_RENDER_PIXELS
}

// Only an explicit caller cap may make the allocation guard accept a smaller raster.
fn budgeted_pixels(width: u64, height: u64, cap: Option<u64>) -> u64 {
    let pixels = width.saturating_mul(height);

    match cap {
        Some(cap) => pixels.min(cap.max(1)),
        None => pixels,
    }
}

// The size upstream would raster at under a budget of `max_pixels`.
fn output_size(
    doc: &PdfDocument,
    page_index: usize,
    dpi: u32,
    fit: Option<&FitNif>,
    max_pixels: u64,
) -> NifResult<OutputSize> {
    let mut options = RenderOptions::with_dpi(dpi);
    options.max_output_pixels = max_pixels;

    match fit {
        Some(fit) => render_output_size_fit(doc, page_index, fit.width, fit.height, &options),
        None => render_output_size(doc, page_index, &options),
    }
    .map_err(to_nif_err)
}

// Mirror upstream's private `page_render_box`.
fn render_box(info: &PageInfo) -> Rect {
    let media = info.media_box;
    let Some(crop) = info.crop_box else {
        return media;
    };

    let x0 = crop.x.max(media.x);
    let y0 = crop.y.max(media.y);
    let x1 = (crop.x + crop.width).min(media.x + media.width);
    let y1 = (crop.y + crop.height).min(media.y + media.height);

    // A crop box describing nothing to show must not blank the page.
    if x1 <= x0 || y1 <= y0 {
        return media;
    }

    Rect::from_points(x0, y0, x1, y1)
}

const PROCESS_INKS: [&str; 4] = ["Cyan", "Magenta", "Yellow", "Black"];

// Count all process and distinct spot inks, including unpainted ones.
// This factor also supplies the buffer count in the error message.
fn plate_count(spots: &[String]) -> u64 {
    PROCESS_INKS.len() as u64 + spot_count(spots)
}

// The transparency gate is private, so budget sidecars for every CMYK-profiled
// page. Ignore ink-walk errors as the renderer does; this can over-count buffers.
fn sidecar_buffers(doc: &PdfDocument, page_index: usize) -> u64 {
    if doc.output_intent_cmyk_profile().is_none() {
        return 0;
    }

    let spots = doc.get_page_inks_deep(page_index).unwrap_or_default();

    1 + spot_count(&spots)
}

fn spot_count(inks: &[String]) -> u64 {
    inks.iter()
        .filter(|ink| !PROCESS_INKS.contains(&ink.as_str()))
        .count() as u64
}

fn ensure_render_budget(
    size: &OutputSize,
    buffers: u64,
    cap: Option<u64>,
    advice: &str,
) -> NifResult<()> {
    let (width, height) = (u64::from(size.width), u64::from(size.height));
    let budget = budgeted_pixels(width, height, cap);
    if within_budget(budget, buffers) {
        return Ok(());
    }

    let scope = if buffers == 1 {
        String::new()
    } else {
        format!(" on each of {buffers} full-page buffers")
    };

    Err(tagged_err(
        atoms::unsupported(),
        match cap {
            // The caller's own budget is what the limit rejects, and lowering
            // `:dpi` only helps once the page falls under it. Naming the page
            // here would report a raster this call would never allocate.
            Some(cap) if budget < width.saturating_mul(height) => format!(
                "the :max_output_pixels budget of {cap} pixels{scope} is over the \
                 {MAX_RENDER_PIXELS} pixel limit; lower :max_output_pixels"
            ),
            _ => format!(
                "rendering this page would need {width}x{height} pixels{scope}, over \
                 the {MAX_RENDER_PIXELS} pixel limit; {advice}"
            ),
        },
    ))
}

// Upstream reduces a raster over its budget rather than refusing it.
fn ensure_not_reduced(
    doc: &PdfDocument,
    page_index: usize,
    dpi: u32,
    fit: Option<&FitNif>,
    full: &OutputSize,
    max_pixels: u64,
    advice: &str,
) -> NifResult<()> {
    if output_size(doc, page_index, dpi, fit, max_pixels)?.scale == full.scale {
        return Ok(());
    }

    Err(tagged_err(
        atoms::unsupported(),
        format!(
            "rendering this page would need {}x{} pixels, over the {max_pixels} pixel limit \
             for this call; {advice}",
            full.width, full.height
        ),
    ))
}

// Upstream shares one raster budget among the plates, and again among the
// lanes of the sidecar a transparent page needs.
fn plate_budget(plates: u64, spots: u64) -> u64 {
    DEFAULT_MAX_OUTPUT_PIXELS / plates.max(1) / (1 + spots / 4)
}

// Upstream answers a region off the page with a one-pixel sliver.
fn ensure_region_on_page(info: &PageInfo, region: &RectNif) -> NifResult<Rect> {
    let page = render_box(info);
    let rect = rect_from_nif(*region);
    let width = (rect.x + rect.width).min(page.x + page.width) - rect.x.max(page.x);
    let height = (rect.y + rect.height).min(page.y + page.height) - rect.y.max(page.y);
    if width > 0.0 && height > 0.0 {
        return Ok(rect);
    }

    Err(tagged_err(
        atoms::out_of_range(),
        format!(
            "the region {}x{} at ({}, {}) has no area on a page of {}x{} at ({}, {})",
            region.width,
            region.height,
            region.x,
            region.y,
            page.width,
            page.height,
            page.x,
            page.y
        ),
    ))
}

fn rendered_page_to_nif<'a>(
    env: Env<'a>,
    image: RenderedImage,
    format: RenderFormatNif,
) -> NifResult<RenderedPageNif<'a>> {
    Ok(RenderedPageNif {
        data: owned_binary(&image.data, "render")?.release(env),
        width: image.width,
        height: image.height,
        format,
    })
}

fn plate_to_nif<'a>(env: Env<'a>, plate: SeparationPlate) -> NifResult<SeparationPlateNif<'a>> {
    Ok(SeparationPlateNif {
        ink_name: plate.ink_name,
        data: owned_binary(&plate.data, "separation")?.release(env),
        width: plate.width,
        height: plate.height,
    })
}

#[rustler::nif(schedule = "DirtyCpu")]
fn document_render_page<'a>(
    env: Env<'a>,
    resource: ResourceArc<DocumentResource>,
    page_index: usize,
    options: RenderOptionsNif,
) -> NifResult<RenderedPageNif<'a>> {
    options.validate()?;

    resource.doc.with_read(|doc| {
        // Check explicitly: upstream classifies a bad index as `InvalidPdf`.
        ensure_page_in_range(doc, page_index)?;

        let advice = if options.fit.is_some() {
            "use a smaller :fit box"
        } else {
            "lower :dpi or use :fit"
        };
        let (dpi, fit, cap) = (options.dpi, options.fit.as_ref(), options.max_output_pixels);
        let full = output_size(doc, page_index, dpi, fit, u64::MAX)?;
        let buffers = 1 + sidecar_buffers(doc, page_index);
        ensure_render_budget(&full, buffers, cap, advice)?;
        if cap.is_none() {
            ensure_not_reduced(doc, page_index, dpi, fit, &full, MAX_RENDER_PIXELS, advice)?;
        }

        let upstream = options.to_upstream();
        let image = match (fit, &options.region) {
            (Some(fit), _) => render_page_fit(doc, page_index, fit.width, fit.height, &upstream),
            (None, Some(region)) => {
                let info = doc.get_page_info(page_index).map_err(to_nif_err)?;
                let rect = ensure_region_on_page(&info, region)?;
                render_page_region(
                    doc,
                    page_index,
                    (rect.x, rect.y, rect.width, rect.height),
                    &upstream,
                )
            }
            (None, None) => render_page(doc, page_index, &upstream),
        }
        .map_err(to_nif_err)?;

        rendered_page_to_nif(env, image, options.format)
    })
}

#[rustler::nif(schedule = "DirtyCpu")]
fn document_render_separations<'a>(
    env: Env<'a>,
    resource: ResourceArc<DocumentResource>,
    page_index: usize,
    options: DpiOptionsNif,
) -> NifResult<Vec<SeparationPlateNif<'a>>> {
    resource.doc.with_read(|doc| {
        ensure_page_in_range(doc, page_index)?;

        let full = output_size(doc, page_index, options.dpi, None, u64::MAX)?;
        // The error propagates because `collect_page_inks` propagates it: a page
        // whose ink walk fails produces no plates upstream either.
        let spots = doc.get_page_inks_deep(page_index).map_err(to_nif_err)?;
        let plates = plate_count(&spots);
        ensure_render_budget(&full, plates, None, "lower :dpi")?;
        let dpi = options.dpi;
        let fits = |plates| {
            let budget = plate_budget(plates, spot_count(&spots));
            ensure_not_reduced(doc, page_index, dpi, None, &full, budget, "lower :dpi")
        };

        // Rendering plate by plate gives each one the whole budget.
        let plates = if fits(plates).is_ok() {
            render_separations(doc, page_index, dpi)
        } else {
            fits(1)?;
            let spots = spots.iter().map(String::as_str);
            PROCESS_INKS
                .into_iter()
                .chain(spots.filter(|ink| !PROCESS_INKS.contains(ink)))
                .map(|ink| render_separation(doc, page_index, ink, dpi))
                .collect()
        };

        plates
            .map_err(to_nif_err)?
            .into_iter()
            .map(|plate| plate_to_nif(env, plate))
            .collect()
    })
}

#[rustler::nif(schedule = "DirtyCpu")]
fn document_render_separation<'a>(
    env: Env<'a>,
    resource: ResourceArc<DocumentResource>,
    page_index: usize,
    ink: String,
    options: DpiOptionsNif,
) -> NifResult<SeparationPlateNif<'a>> {
    resource.doc.with_read(|doc| {
        ensure_page_in_range(doc, page_index)?;

        let full = output_size(doc, page_index, options.dpi, None, u64::MAX)?;
        // The whole ink set, not the one plate asked for: upstream's composite
        // path allocates the entire sidecar either way. The walk's error is
        // swallowed because upstream still yields a plate when it fails.
        let spots = doc.get_page_inks_deep(page_index).unwrap_or_default();
        let plates = plate_count(&spots);
        ensure_render_budget(&full, plates, None, "lower :dpi")?;
        ensure_not_reduced(
            doc,
            page_index,
            options.dpi,
            None,
            &full,
            plate_budget(1, spot_count(&spots)),
            "lower :dpi",
        )?;

        let plate = render_separation(doc, page_index, &ink, options.dpi).map_err(to_nif_err)?;

        plate_to_nif(env, plate)
    })
}

#[rustler::nif(schedule = "DirtyCpu")]
fn document_rasterize(
    resource: ResourceArc<DocumentResource>,
    options: DpiOptionsNif,
) -> NifResult<OwnedBinary> {
    resource.doc.with_read(|doc| {
        let (dpi, advice) = (options.dpi, "lower :dpi");

        for page_index in 0..doc.page_count().map_err(to_nif_err)? {
            let full = output_size(doc, page_index, dpi, None, u64::MAX)?;
            let buffers = 1 + sidecar_buffers(doc, page_index);
            ensure_render_budget(&full, buffers, None, advice)?;
            ensure_not_reduced(
                doc,
                page_index,
                dpi,
                None,
                &full,
                DEFAULT_MAX_OUTPUT_PIXELS,
                advice,
            )?;
        }

        let bytes = flatten_to_images(doc, dpi).map_err(to_nif_err)?;

        owned_binary(&bytes, "rasterized document")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_budget_counts_every_full_page_buffer() {
        let quarter = MAX_RENDER_PIXELS / 4;
        assert!(within_budget(quarter, 4));
        assert!(!within_budget(quarter, 5));
        assert!(!within_budget(u64::MAX, u64::MAX));
    }

    // Four process plates over a Letter page: 16 Mpx shared four ways.
    #[test]
    fn the_plate_budget_is_what_upstream_renders_unreduced() {
        let doc = PdfDocument::open(fixture("sample.pdf")).expect("open");
        let reduced = |dpi| {
            let size = |budget| {
                let mut options = RenderOptions::with_dpi(dpi);
                options.max_output_pixels = budget;
                render_output_size(&doc, 0, &options).expect("size")
            };
            let (full, budgeted) = (size(u64::MAX), size(plate_budget(4, 0)));
            let plate = render_separations(&doc, 0, dpi).expect("plates").remove(0);
            assert_eq!(
                (plate.width, plate.height),
                (budgeted.width, budgeted.height)
            );
            budgeted.scale != full.scale
        };

        assert!(!reduced(200));
        assert!(reduced(210));
    }

    fn fixture(name: &str) -> String {
        format!("{}/../../test/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
    }

    #[test]
    fn a_caller_budget_clamps_the_guard_only_when_it_is_given() {
        assert_eq!(budgeted_pixels(1_000, 1_000, None), 1_000_000);
        assert_eq!(budgeted_pixels(1_000, 1_000, Some(4_000)), 4_000);
        assert_eq!(budgeted_pixels(10, 10, Some(4_000)), 100);
        // Upstream floors its budget at one pixel.
        assert_eq!(budgeted_pixels(1_000, 1_000, Some(0)), 1);
        assert_eq!(budgeted_pixels(u64::MAX, u64::MAX, None), u64::MAX);
    }

    #[test]
    fn the_render_box_is_the_crop_box_reduced_to_the_medium() {
        let media = Rect::new(0.0, 0.0, 200.0, 200.0);
        let with_crop = |crop: Option<Rect>| {
            render_box(&PageInfo {
                media_box: media,
                crop_box: crop,
                rotation: 0,
            })
        };

        assert_eq!(with_crop(None), media);
        assert_eq!(
            with_crop(Some(Rect::new(50.0, 40.0, 100.0, 100.0))),
            Rect::new(50.0, 40.0, 100.0, 100.0)
        );
        assert_eq!(
            with_crop(Some(Rect::new(100.0, 100.0, 500.0, 500.0))),
            Rect::new(100.0, 100.0, 100.0, 100.0)
        );
        assert_eq!(with_crop(Some(Rect::new(300.0, 300.0, 50.0, 50.0))), media);
        assert_eq!(with_crop(Some(Rect::new(10.0, 10.0, 0.0, 50.0))), media);
    }

    // Page 0 of `crop_box_fallbacks.pdf` is the only crop box anywhere that
    // leaves the sheet; the skips are the two shapes the public accessor
    // rejects and `get_page_info` fills from its own defaults.
    #[test]
    fn the_render_box_agrees_with_upstreams_public_visible_box() {
        let skip = [("crop_box.pdf", 5), ("crop_box_fallbacks.pdf", 3)];
        let mut compared = 0;

        for name in ["crop_box.pdf", "crop_box_fallbacks.pdf", "media_box.pdf"] {
            let doc = PdfDocument::open(fixture(name)).expect("open");
            let pages = doc.page_count().expect("page count");

            for page in 0..pages {
                let (Ok(info), Ok(visible)) =
                    (doc.get_page_info(page), doc.get_page_visible_box(page))
                else {
                    continue;
                };
                if skip.contains(&(name, page)) {
                    continue;
                }

                let ours = render_box(&info);
                let corners = (ours.x, ours.y, ours.x + ours.width, ours.y + ours.height);
                assert_eq!(corners, visible, "{name} page {page}");
                compared += 1;
            }
        }

        // Every skip above is silent, so without this the loop could go vacuous.
        assert_eq!(compared, 16);
    }

    #[test]
    fn upstream_still_rasters_the_crop_box() {
        let doc = PdfDocument::open(fixture("crop_box.pdf")).expect("open");
        let render = |page| {
            let image = render_page(&doc, page, &RenderOptions::with_dpi(72)).expect("render");
            (image.width, image.height)
        };

        assert_eq!(
            render(0),
            (200, 300),
            "upstream stopped rastering the crop box"
        );
        // Pages 4 and 7 declare none and `null`: the medium is the fallback.
        assert_eq!(render(4), (612, 792));
        assert_eq!(render(7), (612, 792));
    }

    #[test]
    fn the_unbudgetable_ceiling_is_the_one_upstream_builds_for_itself() {
        assert_eq!(DEFAULT_MAX_OUTPUT_PIXELS, 16_000_000);
        assert_eq!(
            RenderOptions::default().max_output_pixels,
            DEFAULT_MAX_OUTPUT_PIXELS
        );
    }

    #[test]
    fn only_non_process_inks_count_as_spot_lanes() {
        let inks = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();

        assert_eq!(
            spot_count(&inks(&["Cyan", "Magenta", "Yellow", "Black"])),
            0
        );
        assert_eq!(spot_count(&inks(&["Black", "PANTONE 185 C", "Varnish"])), 2);
    }

    #[test]
    fn the_spot_ink_fixture_declares_what_the_budget_counts() {
        let doc = PdfDocument::open(fixture("spot_inks_and_intent.pdf")).expect("open");

        assert!(
            doc.output_intent_cmyk_profile().is_some(),
            "the synthetic /DestOutputProfile no longer parses as a CMYK profile"
        );
        assert_eq!(sidecar_buffers(&doc, 0), 9, "page 0 lost its spot inks");
        assert_eq!(
            sidecar_buffers(&doc, 1),
            1,
            "page 1 gained an ink, so it is no longer the control"
        );
    }
}
