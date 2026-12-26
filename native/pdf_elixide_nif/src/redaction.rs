use pdf_oxide::{
    editor::DocumentEditor,
    object::Object,
    redaction::{OcgPolicy, RedactionOptions, RedactionReport},
};
use rustler::{Atom, NifMap, NifResult, ResourceArc};

use crate::{
    atoms,
    color::RgbNif,
    editor::{ensure_editor_page_in_range, redaction_corners},
    error::{edit_err, tagged_err},
    form_tree::inline_field_acts,
    geometry::RectNif,
    open_editor::OpenEditor,
    pages::indirect_subtypes,
    resource::EditorResource,
};

#[derive(NifMap, Debug)]
pub struct RedactionOptionsNif {
    pub scrub_metadata: bool,
    pub remove_javascript: bool,
    pub remove_embedded_files: bool,
    pub strip_hidden_layers: bool,
    pub edge_padding: f32,
    pub default_fill: RgbNif,
    pub draw_default_overlay: bool,
}

impl From<RedactionOptionsNif> for RedactionOptions {
    fn from(o: RedactionOptionsNif) -> Self {
        // `RedactionOptions` is non-exhaustive; construct it through Default.
        let mut opts = RedactionOptions::default();
        opts.scrub_metadata = o.scrub_metadata;
        opts.remove_javascript = o.remove_javascript;
        opts.remove_embedded_files = o.remove_embedded_files;
        opts.optional_content = if o.strip_hidden_layers {
            OcgPolicy::StripHidden
        } else {
            OcgPolicy::Keep
        };
        opts.edge_padding = o.edge_padding;
        opts.default_fill = o.default_fill.into();
        opts.draw_overlay_when_no_ic = o.draw_default_overlay;
        opts
    }
}

impl RedactionOptionsNif {
    // Whether a write, which redacts with upstream's defaults, would do the same.
    fn are_a_writes(&self) -> bool {
        let defaults = RedactionOptions::default();

        self.strip_hidden_layers == (defaults.optional_content == OcgPolicy::StripHidden)
            && self.edge_padding == defaults.edge_padding
            && <[f32; 3]>::from(self.default_fill) == defaults.default_fill
            && self.draw_default_overlay == defaults.draw_overlay_when_no_ic
    }

    // Reject at the NIF boundary too: upstream silently coerces invalid values.
    pub fn validate(&self) -> NifResult<()> {
        if !self.edge_padding.is_finite() || self.edge_padding < 0.0 {
            return Err(tagged_err(
                atoms::other(),
                format!(
                    "invalid :edge_padding, expected a non-negative number that fits a \
                     32-bit float: {:?}",
                    self.edge_padding
                ),
            ));
        }

        ensure_fill_in_range(self.default_fill.into(), ":default_fill")
    }
}

// Upstream clamps invalid components instead of rejecting them.
fn ensure_fill_in_range(fill: [f32; 3], label: &str) -> NifResult<()> {
    if fill.iter().any(|c| !(0.0..=1.0).contains(c)) {
        return Err(tagged_err(
            atoms::other(),
            format!("invalid {label}, expected components from 0.0 to 1.0: {fill:?}"),
        ));
    }

    Ok(())
}

// Does `obj` reach an indirect object, at any depth within its own structure?
fn holds_reference(obj: &Object) -> bool {
    match obj {
        Object::Reference(_) => true,
        Object::Array(a) => a.iter().any(holds_reference),
        Object::Dictionary(d) => d.values().any(holds_reference),
        Object::Stream { dict, .. } => dict.values().any(holds_reference),
        _ => false,
    }
}

// A scrub drops the `/Info` dictionary's own object id and not its children, so
// an indirect value is written out with the secret intact. Nothing public can
// orphan it in turn, so the structure is refused rather than reported scrubbed.
pub(crate) fn ensure_info_is_direct(editor: &DocumentEditor) -> NifResult<()> {
    let source = editor.source();
    let Some(info_ref) = source
        .trailer()
        .as_dict()
        .and_then(|d| d.get("Info"))
        .and_then(|v| v.as_reference())
    else {
        return Ok(());
    };
    // An `/Info` that cannot be read or is not a dictionary carries nothing to
    // leave behind, so it is allowed through rather than refused.
    let Ok(info) = source.load_object(info_ref) else {
        return Ok(());
    };
    let Some(dict) = info.as_dict() else {
        return Ok(());
    };

    if dict.values().any(holds_reference) {
        return Err(tagged_err(
            atoms::unsupported(),
            "This document stores an /Info value as an indirect object, which a \
             scrub replaces without removing: the value keeps its own object and \
             is written out. Sanitize with scrub_metadata: false to strip the rest, \
             or rewrite the document's metadata before sanitizing.",
        ));
    }

    Ok(())
}

#[derive(NifMap, Debug)]
pub struct RedactionReportNif {
    regions: usize,
    glyphs_removed: usize,
    bytes_removed: u64,
}

// Only the fields `apply_redactions_destructive` actually sums; see
// `upstream_still_drops_six_report_fields_when_aggregating`.
fn redaction_report_to_nif(report: RedactionReport) -> RedactionReportNif {
    RedactionReportNif {
        regions: report.regions,
        glyphs_removed: report.glyphs_removed,
        bytes_removed: report.bytes_removed,
    }
}

#[derive(NifMap, Debug)]
pub struct SanitizeReportNif {
    roots_removed: usize,
    bytes_removed: u64,
}

// On the sanitize path, `annotations_removed` counts catalog roots.
fn sanitize_report_to_nif(report: RedactionReport) -> SanitizeReportNif {
    SanitizeReportNif {
        roots_removed: report.annotations_removed,
        bytes_removed: report.bytes_removed,
    }
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_mark_page_redactions(
    resource: ResourceArc<EditorResource>,
    page_index: usize,
) -> NifResult<Atom> {
    resource.editor.with_lock(|editor| {
        // Inside the guard, per `Closable::with_lock`.
        ensure_editor_page_in_range(editor, page_index)?;

        editor.mark_redactions(Some(page_index)).map_err(edit_err)?;

        Ok(atoms::ok())
    })
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_mark_all_redactions(resource: ResourceArc<EditorResource>) -> NifResult<Atom> {
    resource.editor.with_lock(|editor| {
        editor.mark_redactions(None).map_err(edit_err)?;

        Ok(atoms::ok())
    })
}

// No upstream bounds check; this one stands alone.
#[rustler::nif(schedule = "DirtyCpu")]
fn editor_unmark_page_redactions(
    resource: ResourceArc<EditorResource>,
    page_index: usize,
) -> NifResult<Atom> {
    resource.editor.with_lock(|editor| {
        ensure_editor_page_in_range(editor, page_index)?;
        // Unmarked, the region would be painted over and its content kept.
        if editor.has_queued_redaction(page_index) {
            return Err(tagged_err(
                atoms::unsupported(),
                format!(
                    "Page {page_index} has a region queued with add_redaction, which \
                     cannot be withdrawn. Reopen the document to start over."
                ),
            ));
        }

        editor.unmark_page_for_redaction(page_index);

        Ok(atoms::ok())
    })
}

// Shared: upstream's accessor takes `&self` and the bounds check needs no more.
// No upstream bounds check here either.
#[rustler::nif(schedule = "DirtyCpu")]
fn editor_is_page_marked_for_redaction(
    resource: ResourceArc<EditorResource>,
    page_index: usize,
) -> NifResult<bool> {
    resource.editor.with_read(|editor| {
        ensure_editor_page_in_range(editor, page_index)?;

        Ok(editor.is_page_marked_for_redaction(page_index))
    })
}

// Exclusive because upstream's `redaction_count` takes `&mut self` to reach the
// private annotation reader; it is a one-shot, so the cost is a single call.
#[rustler::nif(schedule = "DirtyCpu")]
fn editor_redaction_count(
    resource: ResourceArc<EditorResource>,
    page_index: usize,
) -> NifResult<usize> {
    resource.editor.with_lock(|editor| {
        ensure_editor_page_in_range(editor, page_index)?;

        editor.redaction_count(page_index).map_err(edit_err)
    })
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_add_redaction(
    resource: ResourceArc<EditorResource>,
    page_index: usize,
    rect: RectNif,
    fill: Option<RgbNif>,
) -> NifResult<Atom> {
    // Converted before the lock: neither check needs an editor.
    let corners = redaction_corners(rect)?;
    let fill: Option<[f32; 3]> = fill.map(Into::into);
    if let Some(fill) = fill {
        ensure_fill_in_range(fill, "fill")?;
    }

    resource.editor.with_lock(|editor| {
        ensure_editor_page_in_range(editor, page_index)?;
        ensure_first_pass(editor)?;

        editor
            .queue_redaction(page_index, corners, fill)
            .map_err(edit_err)?;

        Ok(atoms::ok())
    })
}

// A second pass rebuilds from the source and can restore removed text.
fn ensure_first_pass(editor: &OpenEditor) -> NifResult<()> {
    if editor.applied_redactions() {
        return Err(tagged_err(
            atoms::unsupported(),
            "This editor has already applied its redactions, by apply_redactions or by a \
             write. Redacting again would \
             rebuild each page from the unredacted source, so it could restore what \
             the first pass removed. Queue every region before applying, or write \
             the document, open the result and redact it there.",
        ));
    }

    Ok(())
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_apply_redactions(
    resource: ResourceArc<EditorResource>,
    options: RedactionOptionsNif,
) -> NifResult<RedactionReportNif> {
    options.validate()?;

    resource.editor.with_lock(|editor| {
        ensure_first_pass(editor)?;
        editor
            .ensure_redactions_seen(0..editor.visible_page_count(), true)
            .map_err(edit_err)?;
        editor.begin_redaction();
        let retried_alike = options.are_a_writes();

        match editor.apply_redactions_destructive(options.into()) {
            Ok(report) => Ok(redaction_report_to_nif(report)),
            Err(e) => {
                // The pass also covers pages nobody marked. Marking them all keeps
                // a later write from carrying content this one failed to remove.
                editor.mark_redactions(None).map_err(edit_err)?;
                if !retried_alike {
                    editor.record_refused_pass();
                }

                Err(edit_err(e))
            }
        }
    })
}

const ATTACHMENT_SUBTYPES: [&str; 6] = [
    "FileAttachment",
    "Sound",
    "Movie",
    "Screen",
    "RichMedia",
    "3D",
];

// The scrub follows references to fields, and reads an annotation's `/Subtype`
// only where it stands, so it would pass over these and report success.
fn ensure_scrub_reaches(editor: &OpenEditor, scripts: bool, embedded_files: bool) -> NifResult<()> {
    if scripts && inline_field_acts(editor.source()) {
        return Err(tagged_err(
            atoms::unsupported(),
            "This document stores a form field with an action inside another object, where \
             a scrub does not reach it. Nothing has been removed. Sanitize with \
             remove_javascript: false to strip the rest.",
        ));
    }

    let unseen = embedded_files
        && editor.source_pages().into_iter().any(|page| {
            indirect_subtypes(editor.source(), page)
                .iter()
                .any(|subtype| ATTACHMENT_SUBTYPES.contains(&subtype.as_str()))
        });
    if unseen {
        return Err(tagged_err(
            atoms::unsupported(),
            "This document has an attachment annotation whose type is stored as a separate \
             object, so its name and comment would stay in the file. Nothing has been \
             removed. Sanitize with remove_embedded_files: false to strip the rest.",
        ));
    }

    Ok(())
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_sanitize(
    resource: ResourceArc<EditorResource>,
    options: RedactionOptionsNif,
) -> NifResult<SanitizeReportNif> {
    options.validate()?;
    let scrub_metadata = options.scrub_metadata;
    let remove_javascript = options.remove_javascript;
    let remove_embedded_files = options.remove_embedded_files;

    resource.editor.with_lock(|editor| {
        if scrub_metadata {
            ensure_info_is_direct(editor)?;
        }
        ensure_scrub_reaches(editor, remove_javascript, remove_embedded_files)?;

        let report = editor.sanitize_document(options.into()).map_err(edit_err)?;

        editor.record_sanitize(scrub_metadata, remove_embedded_files);

        Ok(sanitize_report_to_nif(report))
    })
}

#[cfg(test)]
mod tests {
    use pdf_oxide::{
        editor::{DocumentEditor, SaveOptions},
        redaction::RedactionOptions,
    };

    fn fixture(name: &str) -> String {
        format!(
            "{}/../../test/fixtures/{}",
            env!("CARGO_MANIFEST_DIR"),
            name
        )
    }

    fn editor(name: &str) -> DocumentEditor {
        DocumentEditor::open(fixture(name)).expect("fixture opens")
    }

    fn uncompressed() -> SaveOptions {
        SaveOptions {
            compress: false,
            ..SaveOptions::full_rewrite()
        }
    }

    #[test]
    fn upstream_still_ignores_a_region_queued_on_an_unmarked_page() {
        let mut editor = editor("redact_unknown_font.pdf");
        editor
            .add_redaction(0, [95.0, 695.0, 250.0, 725.0], Some([0.0, 1.0, 0.0]))
            .expect("the region is queued");

        let bytes = editor
            .save_to_bytes_with_options(uncompressed())
            .expect("the editor writes");
        let text = String::from_utf8_lossy(&bytes);

        // The page's text cannot be measured, so carrying the region out would
        // have failed the write.
        assert!(
            !text.contains("0 1 0 rg") && !text.contains("0.000 1.000 0.000 rg"),
            "upstream now carries out a queued region without the page being marked"
        );
    }

    #[test]
    fn upstream_still_emits_no_redaction_artifacts() {
        let mut editor = editor("tagged.pdf");
        editor
            .add_redaction(0, [65.0, 715.0, 250.0, 750.0], None)
            .expect("the region is queued");

        let mut opts = RedactionOptions::default();
        opts.emit_redaction_artifacts = true;
        let report = editor
            .apply_redactions_destructive(opts)
            .expect("the page redacts");
        assert!(report.glyphs_removed > 0, "the region must cover the text");

        let bytes = editor
            .save_to_bytes_with_options(uncompressed())
            .expect("the editor writes");

        // The fixture is the tagged one, so a structure tree is present and the
        // option's stated precondition is met.
        assert!(
            !String::from_utf8_lossy(&bytes).contains("Redaction"),
            "upstream now tags redacted areas in the structure tree"
        );
    }

    #[test]
    fn upstream_still_rereads_the_source_page_on_a_second_pass() {
        let mut editor = editor("redact.pdf");
        editor.apply_page_redactions(0).expect("page 0 is marked");

        let mut wide = RedactionOptions::default();
        wide.edge_padding = 150.0;
        let first = editor
            .apply_redactions_destructive(wide)
            .expect("the page redacts");
        assert!(first.glyphs_removed > 0, "the wide pass must remove text");
        let after_first = editor
            .save_to_bytes_with_options(uncompressed())
            .expect("the editor writes");
        // Precondition: the padding must be wide enough to take `Kept` too,
        // or the second pass has nothing to restore and the test is vacuous.
        assert!(
            !String::from_utf8_lossy(&after_first).contains("(Kept) Tj"),
            "the padding must reach `Kept` for this test to mean anything"
        );

        editor
            .apply_redactions_destructive(RedactionOptions::default())
            .expect("the page redacts again");
        let after_second = editor
            .save_to_bytes_with_options(uncompressed())
            .expect("the editor writes");

        assert!(
            String::from_utf8_lossy(&after_second).contains("(Kept) Tj"),
            "upstream now builds a second pass on the first one's result"
        );
    }

    #[test]
    fn upstream_still_keeps_an_indirect_info_value_after_sanitizing() {
        let mut editor = editor("sanitize_indirect_info.pdf");
        let report = editor
            .sanitize_document(RedactionOptions::default())
            .expect("the document sanitizes");
        // Non-vacuity: the scrub must have removed something, or the assertion
        // below would pass on a call that did nothing at all.
        assert!(
            report.annotations_removed > 0,
            "the scrub must do real work"
        );

        let bytes = editor
            .save_to_bytes_with_options(uncompressed())
            .expect("the editor writes");
        let text = String::from_utf8_lossy(&bytes);

        assert!(
            text.contains("INDIRECT SECRET"),
            "upstream now drops the objects an /Info value points at"
        );
        // The control: the direct half of the same dictionary really is gone.
        assert!(
            !text.contains("(Ada)"),
            "upstream must still replace /Info itself"
        );
    }

    #[test]
    fn upstream_still_drops_six_report_fields_when_aggregating() {
        let mut editor = editor("redact.pdf");
        let report = editor
            .apply_redactions_destructive(Default::default())
            .expect("the page redacts");

        assert!(report.glyphs_removed > 0, "the fixture must lose glyphs");
        for (name, value) in [
            ("images_modified", report.images_modified),
            ("images_removed", report.images_removed),
            ("paths_pruned", report.paths_pruned),
            ("xobjects_specialized", report.xobjects_specialized),
            ("annotations_removed", report.annotations_removed),
            ("fonts_scrubbed", report.fonts_scrubbed),
        ] {
            assert_eq!(
                value, 0,
                "upstream now aggregates {name}, so the report struct gains it"
            );
        }
    }

    #[test]
    fn upstream_still_copies_object_stream_containers_without_gc() {
        let mut editor = editor("sanitize_objstm.pdf");
        editor
            .sanitize_document(RedactionOptions::default())
            .expect("the document sanitizes");

        let leaky = editor
            .save_to_bytes_with_options(SaveOptions {
                garbage_collect: false,
                ..uncompressed()
            })
            .expect("the editor writes");
        let leaked = String::from_utf8_lossy(&leaky);

        // The fixture's /ObjStm is uncompressed, so the scrubbed values are
        // plain bytes in the copied-out container.
        assert!(
            leaked.contains("OBJSTMTITLE"),
            "upstream now drops the orphaned object stream container"
        );
        assert!(
            leaked.contains("app.alert"),
            "the JavaScript comes back too"
        );

        // The control: collecting drops the container, which is why the
        // refusal names garbage collection as the remedy.
        let collected = editor
            .save_to_bytes_with_options(uncompressed())
            .expect("the editor writes");
        assert!(
            !String::from_utf8_lossy(&collected).contains("OBJSTMTITLE"),
            "the default save must still strip the scrubbed /Info"
        );
    }
}
