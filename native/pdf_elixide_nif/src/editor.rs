use std::collections::HashMap;

use pdf_oxide::{compliance::PdfAPart, editor::DocumentEditor, Error as PdfError, PdfDocument};
use rustler::{Atom, Binary, Env, NifMap, NifResult, NifUnitEnum, OwnedBinary, ResourceArc, Term};

use crate::{
    atoms,
    binary::{binary_term, owned_binary},
    embedded_files::{
        embedded_file, ensure_key_is_free, ensure_name_is_attachable, read_embedded_files,
        still_associated_err, with_pending, without_keys, EmbeddedFileNif, RelationshipNif,
    },
    error::{edit_err, tagged_err, to_nif_err},
    form::{
        button_refusal, editor_form_field_to_nif, export_bytes, export_form_field,
        set_value_from_nif, widgets_nif, FieldNif, FieldValueNif, FormDataFormatNif,
    },
    form_tree::Resolved,
    fs_path::path_arg,
    geometry::{rect_from_f32_corners, rect_from_nif, RectNif},
    merge::{self, MergeError},
    metadata::{normalize_text, read_metadata, MetadataNif},
    open_document::OpenOptionsNif,
    open_editor::{OpenEditor, OutOfRange, PageError},
    replace_file::replace_file,
    resource::{Closable, EditorResource},
    save::{
        ensure_incremental_has_no_rebuild, ensure_linearizable, ensure_redaction_survives_save,
        ensure_save_keeps_signatures, ensure_scrub_is_not_incremental, ensure_scrub_survives_save,
        ensure_signatures_may_go, ensure_write_keeps_conversion, SaveOptionsNif,
    },
    signatures::well_formed_pdf_date_len,
    split::{self, BookmarkSegmentNif, SplitOptionsNif},
    warnings,
};

// Return the handle and its cached version atomically.
pub(crate) type OpenedEditor = (ResourceArc<EditorResource>, (u8, u8));

// Read after constructing `Closable` so the cached value is panic-contained.
fn cached_version(resource: &EditorResource) -> NifResult<(u8, u8)> {
    resource.editor.with_read(|editor| Ok(editor.version()))
}

pub(crate) fn opened(editor: OpenEditor) -> NifResult<OpenedEditor> {
    let resource = ResourceArc::new(EditorResource {
        editor: Closable::new("Editor", editor),
    });
    let version = cached_version(&resource)?;

    Ok((resource, version))
}

fn needs_password_err() -> rustler::Error {
    tagged_err(
        atoms::encrypted(),
        "This document is encrypted. Supply the :password option to open it for \
         editing.",
    )
}

fn authenticate_source(editor: &DocumentEditor, options: OpenOptionsNif<'_>) -> NifResult<()> {
    if !editor.source().is_encrypted() {
        return Ok(());
    }

    options.apply(editor.source())?;

    if !editor.source().is_authenticated() {
        return Err(needs_password_err());
    }

    Ok(())
}

#[rustler::nif(schedule = "DirtyIo")]
fn editor_open(path: Binary, options: OpenOptionsNif<'_>) -> NifResult<OpenedEditor> {
    let path = path_arg(path)?;
    let editor = warnings::drained(|| match DocumentEditor::open(&path) {
        Ok(editor) => {
            authenticate_source(&editor, options)?;

            Ok(editor)
        }
        // Preserve the authentication by handing this document to the editor.
        Err(PdfError::EncryptedPdf) if options.password.is_some() => {
            let doc = PdfDocument::open(&path).map_err(edit_err)?;
            options.apply(&doc)?;

            DocumentEditor::from_document(doc).map_err(edit_err)
        }
        Err(PdfError::EncryptedPdf) => Err(needs_password_err()),
        Err(e) => Err(to_nif_err(e)),
    })?;

    opened(OpenEditor::new(editor))
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_from_bytes(bytes: Binary, options: OpenOptionsNif<'_>) -> NifResult<OpenedEditor> {
    // The same two routes as `editor_open`; the second keeps the authentication.
    let editor =
        warnings::drained(
            || match DocumentEditor::from_bytes(bytes.as_slice().to_vec()) {
                Ok(editor) => {
                    authenticate_source(&editor, options)?;

                    Ok(editor)
                }
                Err(PdfError::EncryptedPdf) if options.password.is_some() => {
                    let doc =
                        PdfDocument::from_bytes(bytes.as_slice().to_vec()).map_err(edit_err)?;
                    options.apply(&doc)?;

                    DocumentEditor::from_document(doc).map_err(edit_err)
                }
                Err(PdfError::EncryptedPdf) => Err(needs_password_err()),
                Err(e) => Err(to_nif_err(e)),
            },
        )?;

    opened(OpenEditor::new(editor))
}

// Shared because the native call takes `&self`; live because page edits move
// the count.
#[rustler::nif(schedule = "DirtyCpu")]
fn editor_page_count(resource: ResourceArc<EditorResource>) -> NifResult<usize> {
    resource
        .editor
        .with_read(|editor| Ok(editor.current_page_count()))
}

// Shared for the same reason as `editor_page_count`: `OpenEditor::modified`
// takes `&self`.
#[rustler::nif(schedule = "DirtyCpu")]
fn editor_is_modified(resource: ResourceArc<EditorResource>) -> NifResult<bool> {
    resource.editor.with_read(|editor| Ok(editor.modified()))
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_close(resource: ResourceArc<EditorResource>) -> Atom {
    resource.editor.close();

    atoms::ok()
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_closed(resource: ResourceArc<EditorResource>) -> bool {
    resource.editor.is_closed()
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_form_fields(resource: ResourceArc<EditorResource>) -> NifResult<Vec<FieldNif>> {
    resource.editor.with_lock(|editor| {
        // By position: upstream lists the source's fields in source order, and
        // names can repeat.
        let current = editor.current_pages();
        let (resolved, upstream) = editor.resolved_fields()?;
        let fields = upstream.get_form_fields().map_err(edit_err)?;

        Ok(fields
            .into_iter()
            .enumerate()
            .filter(|(row, _)| !resolved.is_signature_row(*row))
            .filter_map(|(row, field)| {
                let options = resolved.row_options(row);
                let on_states = resolved.row_on_states(row);
                let widgets = widgets_nif(resolved.row_widgets(row), |source| {
                    current.get(&source).copied()
                });

                editor_form_field_to_nif(resolved.own_row(row, field), options, on_states, widgets)
            })
            .collect())
    })
}

// Use the merged view so unsaved field edits reach the export; obtaining it
// requires the exclusive lock.
#[rustler::nif(schedule = "DirtyCpu")]
fn editor_export_form_data(
    resource: ResourceArc<EditorResource>,
    format: FormDataFormatNif,
    file_spec: Option<String>,
) -> NifResult<OwnedBinary> {
    resource.editor.with_lock(|editor| {
        let (resolved, upstream) = editor.resolved_fields()?;
        let fields = upstream.get_form_fields().map_err(edit_err)?;

        let fields = fields
            .into_iter()
            .enumerate()
            .filter(|(row, _)| !resolved.is_signature_row(*row))
            .filter_map(|(row, field)| export_form_field(resolved.own_row(row, field)))
            .collect();

        owned_binary(&export_bytes(fields, format, file_spec)?, "form data")
    })
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_embed_file(
    resource: ResourceArc<EditorResource>,
    name: String,
    data: Binary,
    description: Option<String>,
    relationship: Option<RelationshipNif>,
) -> NifResult<Atom> {
    resource.editor.with_lock(|editor| {
        if !editor.embedded_scrubbed() {
            ensure_name_is_attachable(editor.source(), &name)?;
        }
        ensure_key_is_free(editor.embedded_files(), &name)?;
        if editor
            .embedded_files()
            .iter()
            .any(|file| file.name == name && file.af_relationship.is_some())
        {
            return Err(still_associated_err(&name));
        }

        let file = embedded_file(name, data.as_slice().to_vec(), description, relationship);
        editor.attach_file(file).map_err(edit_err)?;

        Ok(atoms::ok())
    })
}

// Shared: it reads only `source()` and the attachment mirror.
#[rustler::nif(schedule = "DirtyCpu")]
fn editor_embedded_files<'a>(
    env: Env<'a>,
    resource: ResourceArc<EditorResource>,
) -> NifResult<Vec<EmbeddedFileNif<'a>>> {
    resource.editor.with_read(|editor| {
        // A sanitize removes the source's name tree from the *output* only, so once
        // it has run the source half is not what the written document carries.
        let files = if editor.embedded_scrubbed() {
            Vec::new()
        } else {
            read_embedded_files(env, editor.source())?
        };

        Ok(without_keys(with_pending(
            env,
            files,
            editor.embedded_files(),
        )?))
    })
}

fn ensure_writable_as_asked(editor: &OpenEditor, options: &SaveOptionsNif) -> NifResult<()> {
    ensure_scrub_is_not_incremental(editor, options)?;
    ensure_scrub_survives_save(editor, options)?;
    ensure_redaction_survives_save(editor, options)?;
    ensure_save_keeps_signatures(editor, options)?;
    ensure_linearizable(editor, options)?;
    ensure_write_keeps_conversion(editor, options)?;
    ensure_incremental_has_no_rebuild(editor, options)
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_to_bytes(
    resource: ResourceArc<EditorResource>,
    options: SaveOptionsNif,
) -> NifResult<OwnedBinary> {
    resource.editor.with_lock(|editor| {
        ensure_writable_as_asked(editor, &options)?;

        let incremental = options.incremental;
        let bytes = editor.write(options.into()).map_err(edit_err)?;
        if !incremental {
            editor.record_full_write();
        }

        owned_binary(&bytes, "editor")
    })
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_allow_invalidating_signatures(resource: ResourceArc<EditorResource>) -> NifResult<Atom> {
    resource.editor.with_lock(|editor| {
        editor.allow_signatures_to_go();

        Ok(atoms::ok())
    })
}

#[rustler::nif(schedule = "DirtyIo")]
fn editor_save(
    resource: ResourceArc<EditorResource>,
    path: Binary,
    options: SaveOptionsNif,
) -> NifResult<Atom> {
    // Decoded before the lock: rejecting a path needs no editor, and an
    // exclusive guard serializes every other call on the handle.
    let path = path_arg(path)?;

    resource.editor.with_lock(|editor| {
        ensure_writable_as_asked(editor, &options)?;

        let modified = editor.modified();
        let incremental = options.incremental;
        let mut written = false;
        let saved = replace_file(&path, |staged| {
            editor
                .write_file(staged, options.into())
                .map_err(edit_err)?;
            written = true;
            Ok(())
        });
        if saved.is_err() && written && modified {
            editor.record_unpublished_write();
        }
        saved?;
        if !incremental {
            editor.record_full_write();
        }

        Ok(atoms::ok())
    })
}

#[derive(NifUnitEnum, Clone, Copy, Debug)]
pub enum InfoFieldNif {
    Title,
    Author,
    Subject,
    Keywords,
    Creator,
    Producer,
    CreationDate,
    ModificationDate,
}

fn info_slot(info: &mut MetadataNif, field: InfoFieldNif) -> &mut Option<String> {
    match field {
        InfoFieldNif::Title => &mut info.title,
        InfoFieldNif::Author => &mut info.author,
        InfoFieldNif::Subject => &mut info.subject,
        InfoFieldNif::Keywords => &mut info.keywords,
        InfoFieldNif::Creator => &mut info.creator,
        InfoFieldNif::Producer => &mut info.producer,
        InfoFieldNif::CreationDate => &mut info.creation_date,
        InfoFieldNif::ModificationDate => &mut info.modification_date,
    }
}

// The shared grammar is prefix-lenient for the signature reader's sake; a
// write must match in full so nothing unvalidated reaches the file.
fn writable_pdf_date(date: &str) -> bool {
    well_formed_pdf_date_len(date) == Some(date.len())
}

// A short, lock-free check does not warrant dirty scheduling.
#[rustler::nif]
fn pdf_date_writable(date: String) -> bool {
    writable_pdf_date(&date)
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_set_info_field(
    resource: ResourceArc<EditorResource>,
    field: InfoFieldNif,
    value: Option<String>,
) -> NifResult<Atom> {
    if matches!(
        field,
        InfoFieldNif::CreationDate | InfoFieldNif::ModificationDate
    ) {
        if let Some(date) = value.as_deref().filter(|date| !writable_pdf_date(date)) {
            return Err(tagged_err(
                atoms::other(),
                format!("invalid {field:?}, expected a PDF date string: {date:?}"),
            ));
        }
    }

    resource.editor.with_lock(|editor| {
        let mut info = editor.seeded_info();
        *info_slot(&mut info, field) = value;

        editor.write_info(info).map_err(edit_err)?;

        Ok(atoms::ok())
    })
}

// Shared because it reaches only `source()` and the mirror. Pending values are
// normalized the way `read_metadata` normalizes, so the answer predicts what a
// reader gets from the written file.
#[rustler::nif(schedule = "DirtyCpu")]
fn editor_info(resource: ResourceArc<EditorResource>) -> NifResult<MetadataNif> {
    resource.editor.with_read(|editor| {
        let pending = editor.info().cloned();

        Ok(match pending {
            Some(info) => MetadataNif {
                title: normalize_text(info.title),
                author: normalize_text(info.author),
                subject: normalize_text(info.subject),
                keywords: normalize_text(info.keywords),
                creator: normalize_text(info.creator),
                producer: normalize_text(info.producer),
                creation_date: normalize_text(info.creation_date),
                modification_date: normalize_text(info.modification_date),
                trapped: info.trapped,
            },
            None => read_metadata(editor.source()),
        })
    })
}

fn field_not_found(name: &str) -> rustler::Error {
    tagged_err(atoms::not_found(), format!("Form field not found: {name}"))
}

// Reject missing and signature-field names before the write can replace `/V`.
fn ensure_writable(
    doc: &PdfDocument,
    resolved: &Resolved,
    name: &str,
    value: &Option<FieldValueNif>,
) -> NifResult<()> {
    if !resolved.is_writable(name) {
        return Err(field_not_found(name));
    }

    // Upstream accepts the value, then has no object to write it to.
    if resolved.object(name).is_none() {
        return Err(tagged_err(
            atoms::unsupported(),
            format!(
                "field '{name}' is stored directly inside another object, so a value \
                 set on it could not be saved"
            ),
        ));
    }

    match value
        .as_ref()
        .and_then(|value| button_refusal(doc, resolved, name, value))
    {
        Some(why) => Err(tagged_err(
            atoms::unsupported(),
            format!("button field '{name}' {why}"),
        )),
        None => Ok(()),
    }
}

fn ensure_unlocked<'a>(editor: &OpenEditor, names: impl Iterator<Item = &'a str>) -> NifResult<()> {
    if editor.signatures_may_go() {
        return Ok(());
    }

    if editor.signing().locks_unread {
        return Err(tagged_err(
            atoms::unsupported(),
            "This document has a signature whose field locks cannot be checked. Nothing \
             has been changed. Call PdfElixide.Editor.allow_invalidating_signatures/1 to \
             set form fields anyway.",
        ));
    }

    match editor.locked_field(names) {
        Some(name) => Err(tagged_err(
            atoms::unsupported(),
            format!("field '{name}' is locked by a signed field's FieldMDP lock"),
        )),
        None => Ok(()),
    }
}

// `Option<T>` preserves the public `ArgumentError` contract for malformed
// non-nil values while allowing nil to clear a field.
#[rustler::nif(schedule = "DirtyCpu")]
fn editor_set_form_field_value(
    resource: ResourceArc<EditorResource>,
    name: String,
    value: Option<FieldValueNif>,
) -> NifResult<Atom> {
    resource.editor.with_lock(|editor| {
        // Inside the guard, per `Closable::with_lock`.
        let (resolved, upstream) = editor.resolved_fields()?;
        ensure_writable(upstream.source(), resolved, &name, &value)?;
        ensure_unlocked(editor, [name.as_str()].into_iter())?;

        editor
            .set_field_value(&name, set_value_from_nif(value))
            .map_err(edit_err)?;

        Ok(atoms::ok())
    })
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_set_form_field_values(
    resource: ResourceArc<EditorResource>,
    pairs: Vec<(String, Option<FieldValueNif>)>,
) -> NifResult<Atom> {
    resource.editor.with_lock(|editor| {
        // Inside the guard, so an empty batch still reports a closed handle.
        if pairs.is_empty() {
            return Ok(atoms::ok());
        }

        // Preflight every pair so a refused one cannot partially apply the batch.
        let (resolved, upstream) = editor.resolved_fields()?;
        for (name, value) in &pairs {
            ensure_writable(upstream.source(), resolved, name, value)?;
        }
        ensure_unlocked(editor, pairs.iter().map(|(name, _)| name.as_str()))?;

        editor
            .set_field_values(
                pairs
                    .into_iter()
                    .map(|(name, value)| (name, set_value_from_nif(value)))
                    .collect(),
            )
            .map_err(edit_err)?;

        Ok(atoms::ok())
    })
}

fn out_of_range(page_index: usize, count: usize) -> rustler::Error {
    tagged_err(
        atoms::out_of_range(),
        format!("Page index {page_index} out of range (editor has {count} pages)"),
    )
}

// The mirror reports a bad index as data; the atom is built here, at the boundary.
impl From<OutOfRange> for rustler::Error {
    fn from(e: OutOfRange) -> Self {
        out_of_range(e.index, e.count)
    }
}

impl From<PageError> for rustler::Error {
    fn from(e: PageError) -> Self {
        match e {
            PageError::OutOfRange(e) => e.into(),
            PageError::BadSelection => rustler::Error::BadArg,
            PageError::Upstream(e) => to_nif_err(e),
        }
    }
}

// Upstream bounds-checks every page-taking method but reports a bad index as a
// generic `InvalidPdf`, so the check is repeated here to reach `:out_of_range`.
// The editor's count is live rather than cached, so it must be read per call.
// Some callers get no upstream check at all and rely on this one alone; they
// are marked at their own definition.
pub fn ensure_editor_page_in_range(editor: &DocumentEditor, page_index: usize) -> NifResult<()> {
    let count = editor.current_page_count();
    if page_index >= count {
        return Err(out_of_range(page_index, count));
    }

    Ok(())
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_delete_page(resource: ResourceArc<EditorResource>, page_index: usize) -> NifResult<Atom> {
    resource.editor.with_lock(|editor| {
        // Inside the guard, per `Closable::with_lock`.
        ensure_editor_page_in_range(editor, page_index)?;

        editor.delete_page(page_index).map_err(edit_err)?;

        Ok(atoms::ok())
    })
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_move_page(
    resource: ResourceArc<EditorResource>,
    from: usize,
    to: usize,
) -> NifResult<Atom> {
    resource.editor.with_lock(|editor| {
        // Both indices, `from` first: upstream rejects the pair with one message
        // naming neither, so checking here is the only way to say which is bad.
        ensure_editor_page_in_range(editor, from)?;
        ensure_editor_page_in_range(editor, to)?;

        editor.move_page(from, to).map_err(edit_err)?;

        Ok(atoms::ok())
    })
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_keep_pages(resource: ResourceArc<EditorResource>, pages: Vec<usize>) -> NifResult<Atom> {
    resource.editor.with_lock(|editor| {
        editor.keep_pages(&pages)?;

        Ok(atoms::ok())
    })
}

// Extraction temporarily swaps page order and stages a trimmed `/Pages`, so it
// requires exclusive access.
#[rustler::nif(schedule = "DirtyCpu")]
fn editor_extract_pages(
    resource: ResourceArc<EditorResource>,
    pages: Vec<usize>,
) -> NifResult<OwnedBinary> {
    resource.editor.with_lock(|editor| {
        editor.check_selection(&pages)?;

        owned_binary(&editor.extract_pages(&pages)?, "extracted pages")
    })
}

// Validate every bound before expanding one range at a time.
#[rustler::nif(schedule = "DirtyCpu")]
fn editor_extract_page_ranges<'a>(
    env: Env<'a>,
    resource: ResourceArc<EditorResource>,
    ranges: Vec<(usize, usize)>,
) -> NifResult<Vec<Term<'a>>> {
    resource.editor.with_lock(|editor| {
        for &(first, last) in &ranges {
            editor.check_span(first, last)?;
        }

        ranges
            .iter()
            .map(|&(first, last)| {
                let pages: Vec<usize> = (first..=last).collect();

                binary_term(env, &editor.extract_pages(&pages)?, "extracted pages")
            })
            .collect()
    })
}

// A shared read: planning reaches only `source()` and the page mirror.
#[rustler::nif(schedule = "DirtyCpu")]
fn editor_bookmark_segments(
    resource: ResourceArc<EditorResource>,
    options: SplitOptionsNif,
) -> NifResult<Vec<BookmarkSegmentNif>> {
    options.validate()?;

    resource
        .editor
        .with_read(|editor| plan_in_output_order(editor, &options))
}

// Exclusive for the same reason as `editor_extract_pages`, and looped locally
// for the same reason as `editor_extract_page_ranges`.
#[rustler::nif(schedule = "DirtyCpu")]
fn editor_split_by_bookmarks<'a>(
    env: Env<'a>,
    resource: ResourceArc<EditorResource>,
    options: SplitOptionsNif,
) -> NifResult<Vec<(BookmarkSegmentNif, Term<'a>)>> {
    options.validate()?;

    resource.editor.with_lock(|editor| {
        let segments = plan_in_output_order(editor, &options)?;
        if segments.is_empty() {
            return Ok(Vec::new());
        }

        for segment in &segments {
            editor.check_span(segment.first, segment.last)?;
        }

        segments
            .into_iter()
            .map(|segment| {
                let pages: Vec<usize> = (segment.first..=segment.last).collect();
                let bytes = binary_term(env, &editor.extract_pages(&pages)?, "split part")?;

                Ok((segment, bytes))
            })
            .collect()
    })
}

// The outline names source pages; the plan is in the order the editor writes,
// and a bookmark on a deleted page has no position.
fn plan_in_output_order(
    editor: &OpenEditor,
    options: &SplitOptionsNif,
) -> NifResult<Vec<BookmarkSegmentNif>> {
    let positions: HashMap<usize, usize> = editor
        .source_pages()
        .into_iter()
        .enumerate()
        .map(|(output, source)| (source, output))
        .collect();

    split::plan(
        editor.source(),
        editor.visible_page_count(),
        |source| positions.get(&source).copied(),
        options,
    )
}

#[rustler::nif(schedule = "DirtyIo")]
fn editor_merge(resource: ResourceArc<EditorResource>, path: Binary) -> NifResult<Atom> {
    let path = path_arg(path)?;

    merge_incoming(&resource, || {
        std::fs::read(&path).map_err(|e| to_nif_err(PdfError::from(e)))
    })
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_merge_bytes(resource: ResourceArc<EditorResource>, bytes: Binary) -> NifResult<Atom> {
    merge_incoming(&resource, || Ok(bytes.as_slice().to_vec()))
}

// The incoming document is parsed and checked before the lock, like an open.
// A closed editor answers `:closed` before its input is read; the exclusive lock
// still catches a close landing during the parse.
fn merge_incoming(
    resource: &EditorResource,
    load: impl FnOnce() -> NifResult<Vec<u8>>,
) -> NifResult<Atom> {
    resource.editor.with_read(|_| Ok(()))?;
    let bytes = load()?;
    let incoming = warnings::drained(|| merge::inspect(&bytes).map_err(Into::into))?;

    resource.editor.with_lock(|editor| {
        // Nothing to merge rewrites nothing, so no editor state can refuse it.
        if !incoming.has_pages {
            return Ok(atoms::ok());
        }

        ensure_merge_keeps_pdf_a_1(editor)?;
        ensure_signatures_may_go(editor, "Merging into")?;
        editor.merge(&bytes, &incoming)?;

        Ok(atoms::ok())
    })
}

// A merge writes a PDF 1.7 header, and PDF/A-1 is based on PDF 1.4.
fn ensure_merge_keeps_pdf_a_1(editor: &OpenEditor) -> NifResult<()> {
    if !editor
        .pdf_a()
        .is_some_and(|level| level.part() == PdfAPart::Part1)
    {
        return Ok(());
    }

    Err(tagged_err(
        atoms::unsupported(),
        "This editor has been converted to PDF/A-1, and a merge would raise the \
         document's PDF version, which PDF/A-1 forbids. Nothing has been merged. \
         Merge first, then convert.",
    ))
}

impl From<MergeError> for rustler::Error {
    fn from(e: MergeError) -> Self {
        match e {
            MergeError::Encrypted => tagged_err(
                atoms::encrypted(),
                "The document to merge needs a password. Open it as an editor with its \
                 password, write it without encryption, and merge the result. Nothing \
                 has been merged.",
            ),
            MergeError::NoPages => tagged_err(
                atoms::unsupported(),
                "This editor has no pages, which a merge cannot start from. Nothing has \
                 been merged. Merge before deleting the last page.",
            ),
            MergeError::Miscount { expected, got } => tagged_err(
                atoms::invalid_pdf(),
                format!(
                    "The merge produced {got} pages where {expected} were expected. \
                     Nothing has been merged."
                ),
            ),
            MergeError::LinksToPage { page } => tagged_err(
                atoms::unsupported(),
                format!(
                    "Page {page} of the document to merge has a link or action that goes to \
                     another of its pages, or to a named destination, and a merge would \
                     break it. Nothing has been merged."
                ),
            ),
            MergeError::ActsOnFields => tagged_err(
                atoms::unsupported(),
                "One of the two documents has an action that resets, submits, imports or \
                 hides form fields, and once merged it would act on the other's fields as \
                 well. Nothing has been merged.",
            ),
            MergeError::SplitsField { name } => tagged_err(
                atoms::unsupported(),
                format!(
                    "The form field '{name}' of the document to merge appears on several \
                     pages, and a merge would split it into separate fields. Nothing has \
                     been merged."
                ),
            ),
            MergeError::Form(e) => e,
            MergeError::Page(e) => e.into(),
            MergeError::Upstream(e) => to_nif_err(e),
        }
    }
}

// Treat a non-quadrant base as zero, as the reader does.
// Reduce before adding to avoid overflow; a quadrant for every input is what makes
// `editor_rotate_all_pages_by`'s write pass infallible.
fn round_to_quadrant(current: i32, degrees: i32) -> i32 {
    let base = match current.rem_euclid(360) {
        quadrant @ (0 | 90 | 180 | 270) => quadrant,
        _ => 0,
    };

    match (base + degrees.rem_euclid(360)).rem_euclid(360) {
        0..=44 => 0,
        45..=134 => 90,
        135..=224 => 180,
        225..=314 => 270,
        _ => 0,
    }
}

// Shared because it reaches the source document rather than the pending edits.
#[rustler::nif(schedule = "DirtyCpu")]
fn editor_page_rotation(
    resource: ResourceArc<EditorResource>,
    page_index: usize,
) -> NifResult<i32> {
    resource
        .editor
        .with_read(|editor| Ok(editor.effective_rotation(page_index)?))
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_set_page_rotation(
    resource: ResourceArc<EditorResource>,
    page_index: usize,
    degrees: i32,
) -> NifResult<Atom> {
    resource.editor.with_lock(|editor| {
        editor.write_rotation(page_index, degrees)?;

        Ok(atoms::ok())
    })
}

// Avoid upstream's relative getter; it can use the wrong base after page edits.
#[rustler::nif(schedule = "DirtyCpu")]
fn editor_rotate_page_by(
    resource: ResourceArc<EditorResource>,
    page_index: usize,
    degrees: i32,
) -> NifResult<Atom> {
    resource.editor.with_lock(|editor| {
        let current = editor.effective_rotation(page_index)?;
        let rotation = round_to_quadrant(current, degrees);

        editor.write_rotation(page_index, rotation)?;

        Ok(atoms::ok())
    })
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_rotate_all_pages_by(
    resource: ResourceArc<EditorResource>,
    degrees: i32,
) -> NifResult<Atom> {
    resource.editor.with_lock(|editor| {
        // Resolve bases first so a read failure leaves the editor unchanged.
        let rotations = (0..editor.visible_page_count())
            .map(|page_index| {
                let current = editor.effective_rotation(page_index)?;

                Ok(round_to_quadrant(current, degrees))
            })
            .collect::<NifResult<Vec<_>>>()?;

        for (page_index, rotation) in rotations.into_iter().enumerate() {
            editor.write_rotation(page_index, rotation)?;
        }

        Ok(atoms::ok())
    })
}

// Check sums as well as fields: upstream writes non-finite corners unchecked.
// Return the offending rect so atom construction stays at the NIF boundary.
fn corners(nif: RectNif) -> Result<[f32; 4], RectNif> {
    let r = rect_from_nif(nif);
    let corners = [r.x, r.y, r.x + r.width, r.y + r.height];
    if corners.iter().all(|c| c.is_finite()) {
        Ok(corners)
    } else {
        Err(nif)
    }
}

fn erase_corners(rects: Vec<RectNif>) -> Result<Vec<[f32; 4]>, RectNif> {
    rects.into_iter().map(corners).collect()
}

// The single-rectangle form, for `add_redaction`. Same guard, same message.
pub fn redaction_corners(rect: RectNif) -> NifResult<[f32; 4]> {
    corners(rect).map_err(unrepresentable)
}

fn unrepresentable(rect: RectNif) -> rustler::Error {
    tagged_err(
        atoms::other(),
        format!("invalid region, expected corners that fit a 32-bit float: {rect:?}"),
    )
}

#[derive(NifMap, Debug, Clone, Copy)]
pub struct MarginsNif {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}

#[derive(Debug, PartialEq)]
enum CropRefusal {
    NotFinite,
    Empty,
}

// Normalize first so margins always inset a corner-reversed media box. Not
// through `rect_from_corners`: that clamps for encoding, and an extent past
// f32 must overflow here so the finiteness check below can refuse it.
fn crop_from_margins(media_box: [f32; 4], margins: MarginsNif) -> Result<[f32; 4], CropRefusal> {
    let [llx, lly, urx, ury] = media_box;
    let (x, y) = (llx.min(urx), lly.min(ury));
    let (width, height) = ((urx - llx).abs(), (ury - lly).abs());
    let crop = [
        x + margins.left,
        y + margins.bottom,
        x + width - margins.right,
        y + height - margins.top,
    ];

    if !crop.iter().all(|c| c.is_finite()) {
        return Err(CropRefusal::NotFinite);
    }
    if crop[0] >= crop[2] || crop[1] >= crop[3] {
        return Err(CropRefusal::Empty);
    }

    Ok(crop)
}

// Shared for the same reason as `editor_page_rotation`.
#[rustler::nif(schedule = "DirtyCpu")]
fn editor_page_media_box(
    resource: ResourceArc<EditorResource>,
    page_index: usize,
) -> NifResult<RectNif> {
    resource.editor.with_read(|editor| {
        let [llx, lly, urx, ury] = editor.effective_media_box(page_index)?;

        Ok(rect_from_f32_corners([llx, lly, urx, ury]))
    })
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_page_crop_box(
    resource: ResourceArc<EditorResource>,
    page_index: usize,
) -> NifResult<Option<RectNif>> {
    resource.editor.with_read(|editor| {
        Ok(editor
            .effective_crop_box(page_index)?
            .map(rect_from_f32_corners))
    })
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_set_page_media_box(
    resource: ResourceArc<EditorResource>,
    page_index: usize,
    rect: RectNif,
) -> NifResult<Atom> {
    let corners = corners(rect).map_err(unrepresentable)?;

    resource.editor.with_lock(|editor| {
        editor.write_media_box(page_index, corners)?;

        Ok(atoms::ok())
    })
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_set_page_crop_box(
    resource: ResourceArc<EditorResource>,
    page_index: usize,
    rect: RectNif,
) -> NifResult<Atom> {
    let corners = corners(rect).map_err(unrepresentable)?;

    resource.editor.with_lock(|editor| {
        editor.write_crop_box(page_index, corners)?;

        Ok(atoms::ok())
    })
}

// Resolve every crop before writing so a failure leaves all pages unchanged.
#[rustler::nif(schedule = "DirtyCpu")]
fn editor_crop_margins(
    resource: ResourceArc<EditorResource>,
    margins: MarginsNif,
) -> NifResult<Atom> {
    resource.editor.with_lock(|editor| {
        let crops = (0..editor.visible_page_count())
            .map(|page_index| {
                let media_box = editor.effective_media_box(page_index)?;

                crop_from_margins(media_box, margins).map_err(|refusal| {
                    let why = match refusal {
                        CropRefusal::NotFinite => "the corners must fit a 32-bit float",
                        CropRefusal::Empty => "the margins leave no area",
                    };
                    tagged_err(
                        atoms::other(),
                        format!("page {page_index}: {why} inside its media box {media_box:?}"),
                    )
                })
            })
            .collect::<NifResult<Vec<_>>>()?;

        for (page_index, crop) in crops.into_iter().enumerate() {
            editor.write_crop_box(page_index, crop)?;
        }

        Ok(atoms::ok())
    })
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_erase_regions(
    resource: ResourceArc<EditorResource>,
    page_index: usize,
    rects: Vec<RectNif>,
) -> NifResult<Atom> {
    let corners = erase_corners(rects).map_err(unrepresentable)?;

    resource.editor.with_lock(|editor| {
        ensure_editor_page_in_range(editor, page_index)?;

        editor
            .erase_regions(page_index, &corners)
            .map_err(edit_err)?;

        Ok(atoms::ok())
    })
}

// No upstream bounds check; this one stands alone.
#[rustler::nif(schedule = "DirtyCpu")]
fn editor_clear_erase_regions(
    resource: ResourceArc<EditorResource>,
    page_index: usize,
) -> NifResult<Atom> {
    resource.editor.with_lock(|editor| {
        ensure_editor_page_in_range(editor, page_index)?;

        editor.clear_erase_regions(page_index);

        Ok(atoms::ok())
    })
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_flatten_forms(resource: ResourceArc<EditorResource>) -> NifResult<Atom> {
    resource.editor.with_lock(|editor| {
        editor.flatten_forms().map_err(edit_err)?;
        editor.mark_form_flatten(None);

        Ok(atoms::ok())
    })
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_flatten_forms_on_page(
    resource: ResourceArc<EditorResource>,
    page_index: usize,
) -> NifResult<Atom> {
    resource.editor.with_lock(|editor| {
        // Inside the guard, per `Closable::with_lock`.
        ensure_editor_page_in_range(editor, page_index)?;
        // Validate before marking: a cyclic hierarchy can overflow the stack during writing.
        editor.resolved_fields()?;

        let source_page = editor.source_page(page_index)?;

        editor.flatten_forms_on_page(page_index).map_err(edit_err)?;
        editor.mark_form_flatten(Some(source_page));

        Ok(atoms::ok())
    })
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_flatten_all_annotations(resource: ResourceArc<EditorResource>) -> NifResult<Atom> {
    resource.editor.with_lock(|editor| {
        editor.flatten_all_annotations().map_err(edit_err)?;

        Ok(atoms::ok())
    })
}

#[rustler::nif(schedule = "DirtyCpu")]
fn editor_flatten_page_annotations(
    resource: ResourceArc<EditorResource>,
    page_index: usize,
) -> NifResult<Atom> {
    resource.editor.with_lock(|editor| {
        ensure_editor_page_in_range(editor, page_index)?;

        editor
            .flatten_page_annotations(page_index)
            .map_err(edit_err)?;

        Ok(atoms::ok())
    })
}

// Shared: `all_flatten_warnings` takes `&self` and returns an owned list.
#[rustler::nif(schedule = "DirtyCpu")]
fn editor_flatten_warnings(resource: ResourceArc<EditorResource>) -> NifResult<Vec<String>> {
    resource
        .editor
        .with_read(|editor| Ok(editor.all_flatten_warnings()))
}

#[cfg(test)]
mod tests {
    use pdf_oxide::{
        editor::{EncryptionAlgorithm, EncryptionConfig, SaveOptions},
        object::ObjectRef,
        PdfDocument,
    };

    use super::*;

    #[test]
    fn writable_pdf_date_holds_the_shared_grammar_to_the_whole_input() {
        for date in [
            "D:2024",
            "D:20240115120000",
            "D:20240115120000Z",
            "D:20240115120000+03",
            "D:20240115120000+03'",
            "D:20240115120000+0300",
            "D:20240115120000+03'00",
            "D:20240115120000-05'00'",
        ] {
            assert!(writable_pdf_date(date), "{date}");
        }
        for date in [
            "D:20240115120000Zgarbage",
            "D:20240421120000Z00'00'",
            "D:20240115120000+03'00'x",
            "D:20240115120000+03x",
            "D:20240115120000Zжж",
            "2024-01-15",
            "D:20240231000000Z",
            "",
        ] {
            assert!(!writable_pdf_date(date), "{date}");
        }
    }

    fn fixture(name: &str) -> String {
        format!(
            "{}/../../test/fixtures/{}",
            env!("CARGO_MANIFEST_DIR"),
            name
        )
    }

    fn page_tree_kids(doc: &PdfDocument) -> Vec<ObjectRef> {
        let catalog = doc.catalog().expect("reads the catalog");
        let pages = doc
            .resolve_object(
                catalog
                    .as_dict()
                    .and_then(|d| d.get("Pages"))
                    .expect("/Pages"),
            )
            .expect("resolves /Pages");
        let kids = doc
            .resolve_object(pages.as_dict().and_then(|d| d.get("Kids")).expect("/Kids"))
            .expect("resolves /Kids");

        kids.as_array()
            .expect("/Kids is an array")
            .iter()
            .map(|kid| kid.as_reference().expect("each kid is a reference"))
            .collect()
    }

    fn with_merged_pages() -> DocumentEditor {
        let mut editor = DocumentEditor::open(fixture("sample.pdf")).expect("fixture opens");
        let bytes = std::fs::read(fixture("sample.pdf")).expect("fixture reads");
        editor.merge_from_bytes(&bytes).expect("merges");
        assert_eq!(editor.current_page_count(), 6);

        editor
    }

    #[test]
    fn upstream_still_writes_a_dead_null_per_merged_page() {
        let mut editor = with_merged_pages();
        let bytes = editor.save_to_bytes().expect("full rewrite");
        let doc = PdfDocument::from_bytes(bytes.clone()).expect("reopens");
        let id = page_tree_kids(&doc)[3].id;

        let header = format!("\n{id} 0 obj");
        let definitions = bytes
            .windows(header.len())
            .filter(|w| *w == header.as_bytes())
            .count();

        assert_eq!(definitions, 2, "a merged page is now written once");
    }

    // Not a canary: `OpenEditor::merge`'s snapshot relies on this.
    #[test]
    fn a_save_and_reopen_still_makes_merged_pages_ordinary() {
        let mut editor = with_merged_pages();
        let snapshot = editor.save_to_bytes().expect("full rewrite");

        let mut normalized = DocumentEditor::from_bytes(snapshot).expect("reopens");
        normalized
            .move_page(4, 0)
            .expect("moves a formerly merged page");
        normalized
            .remove_page(5)
            .expect("removes a formerly merged page");
        assert_eq!(normalized.current_page_count(), 5);

        let bytes = normalized.save_to_bytes().expect("full rewrite");
        let doc = PdfDocument::from_bytes(bytes).expect("reopens");
        assert_eq!(doc.page_count().expect("counts pages"), 5);
        assert_eq!(doc.extract_text(1).expect("extracts").trim(), "Page One");
    }

    #[test]
    fn upstream_still_double_escapes_an_embedded_file_mime_type() {
        let mut editor = DocumentEditor::open(fixture("sample.pdf")).expect("fixture opens");

        editor
            .embed_file_with_options(
                pdf_oxide::writer::EmbeddedFile::new("data.csv", b"a,b".to_vec())
                    .with_mime_type("text/csv"),
            )
            .expect("embeds");
        let bytes = editor.save_to_bytes().expect("full rewrite");

        assert!(
            !String::from_utf8_lossy(&bytes).contains("/Subtype /text#2Fcsv"),
            "upstream now serializes the embedded-file media type correctly"
        );
    }

    #[test]
    fn upstream_still_marks_every_page_without_a_deletion() {
        let mut editor = DocumentEditor::open(fixture("flatten.pdf")).expect("fixture opens");

        editor.move_page(0, 1).expect("reorders the pages");

        editor.flatten_all_annotations().expect("marks every page");
        editor.flatten_forms().expect("marks every page");

        for page in 0..editor.current_page_count() {
            assert!(
                editor.is_page_marked_for_flatten(page),
                "the bulk annotation flatten missed output page {page} with nothing deleted"
            );
            assert!(
                editor.is_page_marked_for_form_flatten(page),
                "the bulk form flatten missed output page {page} with nothing deleted"
            );
        }
    }

    #[test]
    fn round_to_quadrant_still_matches_upstreams_rotate_page_by() {
        // `sample.pdf` has no /Rotate and keeps source order in this test.
        for degrees in [90, -90, 450] {
            let mut editor = DocumentEditor::open(fixture("sample.pdf")).expect("fixture opens");

            editor.rotate_page_by(0, degrees).expect("rotates");

            assert_eq!(
                editor.get_page_rotation(0).expect("reads"),
                round_to_quadrant(0, degrees),
                "upstream retuned its rounding for a delta of {degrees}"
            );
        }
    }

    #[test]
    fn the_quadrant_backstop_never_yields_a_non_quadrant() {
        assert_eq!(round_to_quadrant(45, 0), 0);
        assert_eq!(round_to_quadrant(45, 90), 90);

        assert_eq!(round_to_quadrant(-90, 90), 0);

        assert_eq!(round_to_quadrant(0, 44), 0);
        assert_eq!(round_to_quadrant(0, 45), 90);
        assert_eq!(round_to_quadrant(0, 134), 90);
        assert_eq!(round_to_quadrant(0, 135), 180);
        assert_eq!(round_to_quadrant(0, 224), 180);
        assert_eq!(round_to_quadrant(0, 225), 270);
        assert_eq!(round_to_quadrant(0, 314), 270);
        assert_eq!(round_to_quadrant(0, 315), 0);
        assert_eq!(round_to_quadrant(270, 90), 0);
        assert_eq!(round_to_quadrant(0, -90), 270);
        assert_eq!(round_to_quadrant(0, 450), 90);

        assert_eq!(
            round_to_quadrant(270, i32::MAX),
            round_to_quadrant(270, i32::MAX % 360),
            "the reduction before the sum is what keeps the addition from overflowing"
        );
    }

    #[test]
    fn upstream_still_places_an_image_in_its_local_frame() {
        let mut editor =
            DocumentEditor::open(fixture("image_placement.pdf")).expect("fixture opens");
        editor
            .set_image_bounds(0, "Im1", 100.0, 200.0, 50.0, 40.0)
            .expect("bounds are queued");
        let bytes = editor.save_to_bytes().expect("full rewrite");

        let doc = PdfDocument::from_bytes(bytes).expect("output reopens");
        let images = doc.extract_images(0).expect("images extract");
        assert_eq!(images.len(), 1);

        // The requested bounds replace the inner `cm` only, so the outer
        // `2 0 0 2 10 10` still scales and shifts them.
        assert_eq!(images[0].matrix(), [100.0, 0.0, 0.0, 80.0, 210.0, 410.0]);
    }

    fn encryption_config(algorithm: EncryptionAlgorithm) -> EncryptionConfig {
        EncryptionConfig::new("secret", "owner").with_algorithm(algorithm)
    }

    fn temp_path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "pdf_elixide_drift_{name}_{}.pdf",
            std::process::id()
        ))
    }

    #[test]
    fn upstream_still_ignores_encryption_on_an_incremental_save() {
        let mut editor = DocumentEditor::open(fixture("sample.pdf")).expect("fixture opens");
        let path = temp_path("incremental");

        editor
            .save_with_options(
                &path,
                SaveOptions {
                    incremental: true,
                    ..SaveOptions::with_encryption(encryption_config(EncryptionAlgorithm::Aes128))
                },
            )
            .expect("incremental save");

        let bytes = std::fs::read(&path).expect("reads back");
        let _ = std::fs::remove_file(&path);

        assert!(
            !bytes.windows(8).any(|w| w == b"/Encrypt"),
            "upstream now carries encryption into an incremental update"
        );
    }

    // `sample.pdf` declares PDF 1.4, below AESV2's PDF 1.6 requirement.
    #[test]
    fn upstream_still_writes_the_source_version_when_encrypting() {
        let mut editor = DocumentEditor::open(fixture("sample.pdf")).expect("fixture opens");
        let bytes = editor
            .save_to_bytes_with_options(SaveOptions::with_encryption(encryption_config(
                EncryptionAlgorithm::Aes128,
            )))
            .expect("full rewrite");

        assert!(
            bytes.starts_with(b"%PDF-1.4"),
            "upstream now raises the header version when encrypting"
        );
        assert!(
            bytes.windows(11).any(|w| w == b"/CFM /AESV2"),
            "the write really did use the PDF 1.6 crypt filter"
        );
        assert!(
            !bytes.windows(8).any(|w| w == b"/Version"),
            "upstream now writes a catalog /Version override"
        );
    }

    #[test]
    fn crop_from_margins_measures_from_the_normalized_box() {
        let margins = MarginsNif {
            left: 10.0,
            right: 20.0,
            top: 30.0,
            bottom: 40.0,
        };

        assert_eq!(
            crop_from_margins([0.0, 0.0, 612.0, 792.0], margins),
            Ok([10.0, 40.0, 592.0, 762.0])
        );
        assert_eq!(
            crop_from_margins([612.0, 792.0, 0.0, 0.0], margins),
            Ok([10.0, 40.0, 592.0, 762.0])
        );
        assert_eq!(
            crop_from_margins([10.0, 20.0, 622.0, 812.0], margins),
            Ok([20.0, 60.0, 602.0, 782.0])
        );
    }

    #[test]
    fn crop_from_margins_refuses_an_empty_or_unrepresentable_crop() {
        let all = |m| MarginsNif {
            left: m,
            right: m,
            top: m,
            bottom: m,
        };

        assert_eq!(
            crop_from_margins([0.0, 0.0, 100.0, 100.0], all(50.0)),
            Err(CropRefusal::Empty)
        );
        assert_eq!(
            crop_from_margins([0.0, 0.0, 100.0, 300.0], all(50.0)),
            Err(CropRefusal::Empty)
        );
        assert_eq!(
            crop_from_margins([0.0, 0.0, 100.0, 100.0], all(49.0)),
            Ok([49.0, 49.0, 51.0, 51.0])
        );
        assert_eq!(
            crop_from_margins([-3.0e38, 0.0, 3.0e38, 10.0], all(0.0)),
            Err(CropRefusal::NotFinite)
        );
    }

    #[test]
    fn erase_corners_refuses_a_sum_that_overflows() {
        let rect = |x, y, width, height| RectNif {
            x,
            y,
            width,
            height,
        };

        assert_eq!(
            erase_corners(vec![rect(1.0, 2.0, 3.0, 4.0)]),
            Ok(vec![[1.0, 2.0, 4.0, 6.0]])
        );
        assert!(erase_corners(vec![rect(2.0e38, 0.0, 2.0e38, 10.0)]).is_err());
        assert!(erase_corners(vec![rect(0.0, -2.0e38, 10.0, -2.0e38)]).is_err());
    }
}
