use std::collections::HashMap;

use pdf_oxide::{
    editor::DocumentInfo,
    encryption::PdfPermissions,
    extractors::{
        page_labels::{PageLabelExtractor, PageLabelRange, PageLabelStyle},
        xmp::{XmpExtractor, XmpMetadata},
    },
    optional_content::decode_pdf_text_string,
    PdfDocument,
};
use rustler::{NifMap, NifResult, NifUnitEnum, ResourceArc};

use crate::{
    atoms,
    error::{tagged_err, to_nif_err},
    page_label::{self, TooLong, MAX_LETTERED, MAX_ROMAN_READ},
    pages::ensure_page_in_range,
    resource::DocumentResource,
};

// Shared by document reads and the editor's pending `/Info` values.
#[derive(NifMap, Debug, Clone)]
pub(crate) struct MetadataNif {
    pub(crate) title: Option<String>,
    pub(crate) author: Option<String>,
    pub(crate) subject: Option<String>,
    pub(crate) keywords: Option<String>,
    pub(crate) creator: Option<String>,
    pub(crate) producer: Option<String>,
    pub(crate) creation_date: Option<String>,
    pub(crate) modification_date: Option<String>,
    pub(crate) trapped: Option<String>,
}

impl MetadataNif {
    // Every field absent. Mirrors what upstream's sanitizer leaves behind, so
    // `editor_info` reports the scrub.
    pub(crate) fn scrubbed() -> Self {
        Self {
            title: None,
            author: None,
            subject: None,
            keywords: None,
            creator: None,
            producer: None,
            creation_date: None,
            modification_date: None,
            trapped: None,
        }
    }
}

// Whitespace-only reads as absent, on the document and on the editor alike.
pub(crate) fn normalize_text(value: Option<String>) -> Option<String> {
    let value = value?;
    let trimmed = value.trim();

    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

// `base` keeps the entries this library has no field for.
pub(crate) fn to_document_info(info: &MetadataNif, base: DocumentInfo) -> DocumentInfo {
    let info = info.clone();

    DocumentInfo {
        title: info.title,
        author: info.author,
        subject: info.subject,
        keywords: info.keywords,
        creator: info.creator,
        producer: info.producer,
        creation_date: info.creation_date,
        mod_date: info.modification_date,
        ..base
    }
}

// Read here rather than through `document_info`, which refuses an encrypted
// document and keeps values this library reports as absent.
pub(crate) fn read_metadata(doc: &PdfDocument) -> MetadataNif {
    let info = doc
        .trailer()
        .as_dict()
        .and_then(|dict| dict.get("Info"))
        .and_then(|raw| doc.resolve_object(raw).ok());
    let dict = info.as_ref().and_then(|obj| obj.as_dict());

    let get = |key: &str| -> Option<String> {
        let resolved = doc.resolve_object(dict?.get(key)?).ok()?;
        let value = resolved
            .as_string()
            .map(decode_pdf_text_string)
            .or_else(|| resolved.as_name().map(str::to_string));

        normalize_text(value)
    };

    MetadataNif {
        title: get("Title"),
        author: get("Author"),
        subject: get("Subject"),
        keywords: get("Keywords"),
        creator: get("Creator"),
        producer: get("Producer"),
        creation_date: get("CreationDate"),
        modification_date: get("ModDate"),
        trapped: get("Trapped"),
    }
}

#[rustler::nif(schedule = "DirtyCpu")]
fn document_info(resource: ResourceArc<DocumentResource>) -> NifResult<MetadataNif> {
    resource.doc.with_read(|doc| Ok(read_metadata(doc)))
}

#[derive(NifMap, Debug)]
pub struct XmpMetadataNif {
    title: Option<String>,
    creators: Vec<String>,
    description: Option<String>,
    subjects: Vec<String>,
    language: Option<String>,
    rights: Option<String>,
    format: Option<String>,
    creator_tool: Option<String>,
    create_date: Option<String>,
    modify_date: Option<String>,
    metadata_date: Option<String>,
    producer: Option<String>,
    keywords: Option<String>,
    pdf_version: Option<String>,
    trapped: Option<String>,
    rights_usage_terms: Option<String>,
    rights_marked: Option<bool>,
    rights_web_statement: Option<String>,
    custom: HashMap<String, String>,
    raw_xml: Option<String>,
}

fn xmp_to_nif(xmp: XmpMetadata) -> XmpMetadataNif {
    XmpMetadataNif {
        title: xmp.dc_title,
        creators: xmp.dc_creator,
        description: xmp.dc_description,
        subjects: xmp.dc_subject,
        language: xmp.dc_language,
        rights: xmp.dc_rights,
        format: xmp.dc_format,
        creator_tool: xmp.xmp_creator_tool,
        create_date: xmp.xmp_create_date,
        modify_date: xmp.xmp_modify_date,
        metadata_date: xmp.xmp_metadata_date,
        producer: xmp.pdf_producer,
        keywords: xmp.pdf_keywords,
        pdf_version: xmp.pdf_version,
        trapped: xmp.pdf_trapped,
        rights_usage_terms: xmp.xmp_rights_usage_terms,
        rights_marked: xmp.xmp_rights_marked,
        rights_web_statement: xmp.xmp_rights_web_statement,
        custom: xmp.custom,
        raw_xml: xmp.raw_xml,
    }
}

#[rustler::nif(schedule = "DirtyCpu")]
fn document_xmp_metadata(
    resource: ResourceArc<DocumentResource>,
) -> NifResult<Option<XmpMetadataNif>> {
    resource.doc.with_read(|doc| {
        let xmp = XmpExtractor::extract(doc).map_err(to_nif_err)?;
        Ok(xmp.map(xmp_to_nif))
    })
}

// Decoded `/P` permission flags (ISO 32000-1 §7.6.3.2). Per spec these are
// advisory. `raw` is the pre-decoded two's-complement `/P` integer.
#[derive(NifMap, Debug)]
pub struct PermissionsNif {
    print_low_res: bool,
    modify: bool,
    copy: bool,
    annotate: bool,
    fill_forms: bool,
    accessibility: bool,
    assemble: bool,
    print_high_res: bool,
    raw: i32,
}

fn permissions_to_nif(perms: PdfPermissions) -> PermissionsNif {
    PermissionsNif {
        print_low_res: perms.print_low_res,
        modify: perms.modify,
        copy: perms.copy,
        annotate: perms.annotate,
        fill_forms: perms.fill_forms,
        accessibility: perms.accessibility,
        assemble: perms.assemble,
        print_high_res: perms.print_high_res,
        raw: perms.raw_p,
    }
}

#[rustler::nif(schedule = "DirtyCpu")]
fn document_permissions(
    resource: ResourceArc<DocumentResource>,
) -> NifResult<Option<PermissionsNif>> {
    resource
        .doc
        .with_read(|doc| Ok(doc.permissions().map(permissions_to_nif)))
}

#[rustler::nif(schedule = "DirtyCpu")]
fn document_page_labels(resource: ResourceArc<DocumentResource>) -> NifResult<Vec<String>> {
    resource.doc.with_read(|doc| {
        let ranges = PageLabelExtractor::extract(doc).map_err(to_nif_err)?;
        let count = doc.page_count().map_err(to_nif_err)?;
        (0..count)
            .map(|index| page_label::label(&ranges, index).map_err(too_long))
            .collect()
    })
}

fn too_long(refusal: TooLong) -> rustler::Error {
    let (page, limit, counting) = match refusal {
        TooLong::Letters { page } => (page, MAX_LETTERED, "letters"),
        TooLong::Roman { page } => (page, MAX_ROMAN_READ, "Roman numerals"),
    };
    tagged_err(
        atoms::unsupported(),
        format!(
            "the label of page {page} counts past {limit} in {counting}, which would take \
             over 1000 characters; this library reads labels in {counting} up to {limit}"
        ),
    )
}

// Extracts the label ranges per call; `document_page_labels` is the bulk path.
#[rustler::nif(schedule = "DirtyCpu")]
fn document_page_label(
    resource: ResourceArc<DocumentResource>,
    page_index: usize,
) -> NifResult<String> {
    resource.doc.with_read(|doc| {
        // Load-bearing: a label falls back to the decimal page number, so an
        // out-of-range index would silently yield one.
        ensure_page_in_range(doc, page_index)?;

        let ranges = PageLabelExtractor::extract(doc).map_err(to_nif_err)?;
        page_label::label(&ranges, page_index).map_err(too_long)
    })
}

// A page label range's numbering style. `None` is upstream's spelling for a
// range whose label has no numeric part at all — the prefix alone.
#[derive(NifUnitEnum, Debug)]
enum PageLabelStyleNif {
    Decimal,
    RomanUpper,
    RomanLower,
    AlphaUpper,
    AlphaLower,
    None,
}

#[derive(NifMap, Debug)]
struct PageLabelRangeNif {
    start_page: usize,
    style: PageLabelStyleNif,
    prefix: Option<String>,
    start_value: u64,
}

fn style_to_nif(style: PageLabelStyle) -> PageLabelStyleNif {
    match style {
        PageLabelStyle::Decimal => PageLabelStyleNif::Decimal,
        PageLabelStyle::RomanUpper => PageLabelStyleNif::RomanUpper,
        PageLabelStyle::RomanLower => PageLabelStyleNif::RomanLower,
        PageLabelStyle::AlphaUpper => PageLabelStyleNif::AlphaUpper,
        PageLabelStyle::AlphaLower => PageLabelStyleNif::AlphaLower,
        PageLabelStyle::None => PageLabelStyleNif::None,
    }
}

fn page_label_range_to_nif(range: &PageLabelRange) -> PageLabelRangeNif {
    PageLabelRangeNif {
        start_page: range.start_page,
        style: style_to_nif(range.style),
        prefix: range.prefix.clone(),
        start_value: range.start_value,
    }
}

#[rustler::nif(schedule = "DirtyCpu")]
fn document_page_label_ranges(
    resource: ResourceArc<DocumentResource>,
) -> NifResult<Vec<PageLabelRangeNif>> {
    resource.doc.with_read(|doc| {
        let ranges = PageLabelExtractor::extract(doc).map_err(to_nif_err)?;
        Ok(ranges.iter().map(page_label_range_to_nif).collect())
    })
}

#[cfg(test)]
mod tests {
    use super::{normalize_text, to_document_info, DocumentInfo, MetadataNif};

    #[test]
    fn to_document_info_keeps_the_entries_it_has_no_field_for() {
        let base = DocumentInfo {
            title: Some("Old".into()),
            trapped: Some("True".into()),
            custom: [("Department".to_string(), "Legal".to_string())].into(),
            ..DocumentInfo::default()
        };
        let edited = to_document_info(&MetadataNif::scrubbed(), base.clone());

        assert_eq!(edited.title, None);
        assert_eq!((edited.trapped, edited.custom), (base.trapped, base.custom));
    }

    #[test]
    fn normalize_text_maps_whitespace_to_none() {
        assert_eq!(normalize_text(None), None);
        assert_eq!(normalize_text(Some("   ".into())), None);
        assert_eq!(normalize_text(Some("".into())), None);
        assert_eq!(normalize_text(Some("  x ".into())), Some("x".into()));
    }
}
