use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    ops::{Deref, DerefMut},
    path::Path,
    sync::OnceLock,
};

use pdf_oxide::{
    compliance::PdfALevel,
    editor::{form_fields::FormFieldValue, DocumentEditor, SaveOptions},
    fonts::encoding::unicode_to_winansi,
    writer::EmbeddedFile,
};
use rustler::NifResult;

use crate::{
    form_tree::{self, Resolved, Signing, Widget},
    merge::{Incoming, MergeError},
    metadata::{read_metadata, to_document_info, MetadataNif},
    pages::{indirect_subtypes, read_crop_box, removes_marked_content},
};

// Upstream's editor plus the mirrors that compensate for what it keeps private
// or drops on a write, inside the `Closable` so every mirror shares its guard.
pub(crate) struct OpenEditor {
    editor: DocumentEditor,
    // Cacheable while no bound operation mutates the source document or fields.
    resolved_fields: OnceLock<Resolved>,
    // Visible pages in output order, including pending rotations and boxes.
    pages: Vec<PageEdits>,
    // Upstream keeps its own list private.
    embedded: Vec<EmbeddedFile>,
    // Caller-visible `/Info` values once a setter has run; `None` answers from
    // the source.
    info: Option<MetadataNif>,
    // Source pages carrying a queued region, which cannot be withdrawn.
    redaction_regions: HashSet<usize>,
    // Set once a sanitization has scrubbed the catalog, which only a collecting
    // write completes.
    sanitized: bool,
    // Set once a destructive pass has run, whether asked for or carried out by a
    // write; a second one is refused from here on.
    applied: bool,
    // Set once sanitization dropped the source's embedded-file name tree, which
    // the editor otherwise keeps listing from `source()`.
    embedded_scrubbed: bool,
    // Records staged XMP removal; the source catalog is unchanged until save.
    xmp_scrubbed: bool,
    // Set once a merge or conversion has replaced the editor with one built from
    // bytes, which an incremental save cannot append to. Never cleared.
    rebuilt: Option<Rebuild>,
    // The replacement starts unmodified; this reports the rebuild until a full
    // write carries it.
    rebuild_unsaved: bool,
    // Preserve modified state if writing succeeds but publishing fails.
    write_unpublished: bool,
    // The PDF/A level a conversion declared. A merge keeps the catalog, and so
    // the declaration, unless a scrub had already removed it.
    pdf_a: Option<PdfALevel>,
    // The replaced editor's flatten warnings, which upstream offers no way to
    // hand to its successor.
    carried_warnings: Vec<String>,
    // The last write's warnings, held over a snapshot that did not land and
    // replaced them.
    held_warnings: Option<Vec<String>>,
    // Set once the caller has accepted losing the document's signatures.
    signatures_may_go: bool,
    // Text values set in this editor, by field name.
    field_texts: BTreeMap<String, String>,
    // Whether any field value has been set here, cleared ones included.
    filled: bool,
    // Set once a destructive pass failed with options of its own, which the
    // retry on a write would replace with the defaults.
    refused_pass: bool,
    // The source never changes, so neither does the answer.
    signing: OnceLock<Signing>,
    // Set once a page has been marked for redaction, or a pass has run.
    redacting: bool,
    form_flatten: FormFlatten,
    // Fields whose stored text no single-byte font may show.
    unshown: Option<BTreeSet<String>>,
    // Lazy because population loads every page's annotations.
    widget_titles: OnceLock<HashMap<String, usize>>,
}

// Source-page indices survive moves and deletions.
#[derive(Default)]
struct FormFlatten {
    all: bool,
    pages: HashSet<usize>,
}

impl FormFlatten {
    fn covers(&self, source: usize) -> bool {
        self.all || self.pages.contains(&source)
    }
}

fn in_winansi(c: char) -> bool {
    unicode_to_winansi(c as u32).is_some()
}

// What last replaced the editor with one built from bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rebuild {
    Merge,
    Conversion(PdfALevel),
}

// A visible page's source identity and pending properties in output order.
struct PageEdits {
    source: usize,
    rotation: Option<i32>,
    media_box: Option<[f32; 4]>,
    crop_box: Option<[f32; 4]>,
}

// A visible index the mirror does not hold. Carried as data so the atom is
// built at the NIF boundary.
#[derive(Debug, PartialEq)]
pub(crate) struct OutOfRange {
    pub(crate) index: usize,
    pub(crate) count: usize,
}

#[derive(Debug)]
pub(crate) enum PageError {
    OutOfRange(OutOfRange),
    BadSelection,
    Upstream(pdf_oxide::Error),
}

impl From<OutOfRange> for PageError {
    fn from(e: OutOfRange) -> Self {
        PageError::OutOfRange(e)
    }
}

impl From<pdf_oxide::Error> for PageError {
    fn from(e: pdf_oxide::Error) -> Self {
        PageError::Upstream(e)
    }
}

impl OpenEditor {
    // At open, visible and source page indices are identical.
    pub(crate) fn new(editor: DocumentEditor) -> Self {
        let pages = (0..editor.current_page_count())
            .map(|source| PageEdits {
                source,
                rotation: None,
                media_box: None,
                crop_box: None,
            })
            .collect();

        Self {
            editor,
            resolved_fields: OnceLock::new(),
            pages,
            embedded: Vec::new(),
            info: None,
            redaction_regions: HashSet::new(),
            sanitized: false,
            applied: false,
            embedded_scrubbed: false,
            xmp_scrubbed: false,
            rebuilt: None,
            rebuild_unsaved: false,
            write_unpublished: false,
            pdf_a: None,
            carried_warnings: Vec::new(),
            held_warnings: None,
            signatures_may_go: false,
            field_texts: BTreeMap::new(),
            filled: false,
            refused_pass: false,
            signing: OnceLock::new(),
            redacting: false,
            form_flatten: FormFlatten::default(),
            unshown: None,
            widget_titles: OnceLock::new(),
        }
    }

    pub(crate) fn modified(&self) -> bool {
        self.editor.is_modified() || self.rebuild_unsaved || self.write_unpublished
    }

    pub(crate) fn allow_signatures_to_go(&mut self) {
        self.signatures_may_go = true;
        self.editor.allow_invalidating_signatures(true);
        self.editor.allow_changes_certification_forbids(true);
    }

    pub(crate) fn signatures_may_go(&self) -> bool {
        self.signatures_may_go
    }

    pub(crate) fn signing(&self) -> Signing {
        *self
            .signing
            .get_or_init(|| form_tree::signing(self.editor.source()))
    }

    // The first of `names` a signature locks. Upstream checks each write alone,
    // too late for a batch that must apply whole.
    pub(crate) fn locked_field<'a>(
        &self,
        mut names: impl Iterator<Item = &'a str>,
    ) -> Option<&'a str> {
        if self.signatures_may_go {
            return None;
        }

        let certification = self.editor.source().certification();

        names.find(|name| certification.locks(name))
    }

    pub(crate) fn rebuilt(&self) -> Option<Rebuild> {
        self.rebuilt
    }

    // Only a successful full write clears pending changes.
    pub(crate) fn record_full_write(&mut self) {
        self.rebuild_unsaved = false;
        self.write_unpublished = false;
        self.held_warnings = None;
    }

    // Whether this editor's output is meant to lack something a redaction names.
    pub(crate) fn redacts(&self) -> bool {
        self.applied || self.awaits_redaction()
    }

    fn awaits_redaction(&self) -> bool {
        (0..self.pages.len()).any(|index| self.page_awaits_redaction(index))
    }

    fn page_awaits_redaction(&self, index: usize) -> bool {
        self.editor.is_page_marked_for_redaction(index)
            || self
                .pages
                .get(index)
                .is_some_and(|page| self.redaction_regions.contains(&page.source))
    }

    // Recorded before the write: an error can leave earlier pages rewritten.
    fn record_implicit_pass(&mut self, mut written: impl Iterator<Item = usize>) {
        if written.any(|index| self.page_awaits_redaction(index)) {
            self.begin_redaction();
        }
    }

    pub(crate) fn record_refused_pass(&mut self) {
        self.refused_pass = true;
    }

    fn ensure_no_refused_pass(&self) -> pdf_oxide::error::Result<()> {
        if self.refused_pass && self.awaits_redaction() {
            return Err(pdf_oxide::Error::Unsupported(
                "apply_redactions failed on this editor, and a write would redact with \
                 the default options instead of the ones it was given. Nothing has been \
                 written. Close the editor and reopen the source"
                    .to_string(),
            ));
        }

        Ok(())
    }

    // Upstream reads an annotation's `/Subtype` only where it stands, so it would
    // pass over the mark, or leave the field of a widget it removes.
    pub(crate) fn ensure_redactions_seen(
        &self,
        mut indices: impl Iterator<Item = usize>,
        every_mark: bool,
    ) -> pdf_oxide::error::Result<()> {
        let source = self.editor.source();
        let unseen = indices.any(|index| {
            let Some(page) = self.pages.get(index).map(|page| page.source) else {
                return false;
            };
            let queued = self.redaction_regions.contains(&page);
            let marked = every_mark || self.editor.is_page_marked_for_redaction(index);

            (queued || (marked && removes_marked_content(source, page)))
                && indirect_subtypes(source, page)
                    .iter()
                    .any(|subtype| subtype == "Widget" || subtype == "Redact")
        });
        if unseen {
            return Err(pdf_oxide::Error::Unsupported(
                "a page to redact has a form field or a redaction mark whose type is stored \
                 as a separate object, so its content could stay readable. Nothing has been \
                 redacted"
                    .to_string(),
            ));
        }

        Ok(())
    }

    fn prepare_write(&mut self, options: &SaveOptions) -> pdf_oxide::error::Result<()> {
        self.ensure_no_refused_pass()?;

        // Usage rights alone would still turn this into an update that keeps the
        // scrubbed bytes; the caller has already cleared any real signature.
        if self.sanitized && !options.incremental {
            self.editor.allow_invalidating_signatures(true);
        }

        // Neither an update nor a write refused for its signatures redacts.
        let rewrites = !options.incremental && (self.signatures_may_go || !self.signing().kept);
        if rewrites {
            self.ensure_redactions_seen(0..self.pages.len(), false)?;
            self.ensure_fill_can_be_collected()?;
            self.record_implicit_pass(0..self.pages.len());
        }

        Ok(())
    }

    pub(crate) fn write(&mut self, options: SaveOptions) -> pdf_oxide::error::Result<Vec<u8>> {
        self.prepare_write(&options)?;

        if options.incremental || !self.leaves_orphans() {
            return self.editor.save_to_bytes_with_options(options);
        }

        let modified = self.modified();
        let bytes = self
            .editor
            .save_to_bytes_with_options(SaveOptions::full_rewrite())?;

        self.without_orphans(bytes, options, self.signatures_may_go)
            .inspect_err(|_| {
                if modified {
                    self.write_unpublished = true;
                }
            })
    }

    pub(crate) fn write_file(
        &mut self,
        path: &Path,
        options: SaveOptions,
    ) -> pdf_oxide::error::Result<()> {
        self.prepare_write(&options)?;

        if options.incremental || !self.leaves_orphans() {
            return self.editor.save_with_options(path, options);
        }

        let modified = self.modified();
        let bytes = self.write(options)?;
        std::fs::write(path, bytes).inspect_err(|_| self.write_unpublished |= modified)?;

        Ok(())
    }

    // Redacting a filled widget can orphan its value and appearance.
    fn leaves_orphans(&self) -> bool {
        self.filled && self.redacting
    }

    // Reopening a page-less document can recover the deleted pages.
    fn ensure_fill_can_be_collected(&self) -> pdf_oxide::error::Result<()> {
        if self.leaves_orphans() && self.pages.is_empty() {
            return Err(pdf_oxide::Error::Unsupported(
                "this editor has filled in form fields, redacted and then deleted every \
                 page, and the values could stay readable in the file. Nothing has been \
                 written"
                    .to_string(),
            ));
        }

        Ok(())
    }

    // A second write drops the orphaned objects. It must collect garbage whatever
    // the caller asked, and may drop signatures only if the first write could.
    fn without_orphans(
        &self,
        bytes: Vec<u8>,
        options: SaveOptions,
        signatures_may_go: bool,
    ) -> pdf_oxide::error::Result<Vec<u8>> {
        if !self.leaves_orphans() {
            return Ok(bytes);
        }

        let mut written = DocumentEditor::from_bytes(bytes)?;
        written.allow_invalidating_signatures(signatures_may_go);
        written.allow_changes_certification_forbids(signatures_may_go);

        written.save_to_bytes_with_options(SaveOptions {
            garbage_collect: true,
            ..options
        })
    }

    pub(crate) fn record_unpublished_write(&mut self) {
        self.write_unpublished = true;
    }

    pub(crate) fn all_flatten_warnings(&self) -> Vec<String> {
        let mut warnings = self.carried_warnings.clone();
        warnings.extend_from_slice(self.write_warnings());
        warnings.extend(self.text_warnings());

        warnings
    }

    fn write_warnings(&self) -> &[String] {
        self.held_warnings
            .as_deref()
            .unwrap_or_else(|| self.editor.flatten_warnings())
    }

    pub(crate) fn set_field_value(
        &mut self,
        name: &str,
        value: FormFieldValue,
    ) -> pdf_oxide::error::Result<()> {
        let text = match &value {
            FormFieldValue::Text(text) | FormFieldValue::Choice(text) if !text.is_empty() => {
                Some(text.clone())
            }
            _ => None,
        };

        self.editor.set_form_field_value(name, value)?;
        self.filled = true;

        if let Some(unshown) = &mut self.unshown {
            unshown.remove(name);
        }
        match text {
            Some(text) => self.field_texts.insert(name.to_string(), text),
            None => self.field_texts.remove(name),
        };

        Ok(())
    }

    // All or none: upstream checks a value only when it is set, against widgets a
    // redaction may have removed since the caller's own checks.
    pub(crate) fn set_field_values(
        &mut self,
        pairs: Vec<(String, FormFieldValue)>,
    ) -> pdf_oxide::error::Result<()> {
        let mut replaced: Vec<(String, FormFieldValue)> = Vec::with_capacity(pairs.len());

        for (name, value) in pairs {
            let before = self
                .editor
                .get_form_field_value(&name)?
                .unwrap_or(FormFieldValue::None);

            if let Err(e) = self.set_field_value(&name, value) {
                for (name, before) in replaced.into_iter().rev() {
                    if self.set_field_value(&name, before).is_err() {
                        self.set_field_value(&name, FormFieldValue::None)?;
                    }
                }

                return Err(e);
            }
            replaced.push((name, before));
        }

        Ok(())
    }

    // `source_page` is `None` for the whole document.
    pub(crate) fn mark_form_flatten(&mut self, source_page: Option<usize>) {
        match source_page {
            Some(page) => {
                self.form_flatten.pages.insert(page);
            }
            None => self.form_flatten.all = true,
        }

        // Reading fields walks the tree, which only a resolved one bounds.
        if self.unshown.is_some() || self.resolved_fields().is_err() {
            return;
        }

        let Ok(fields) = self.editor.get_form_fields() else {
            return;
        };

        self.unshown = Some(
            fields
                .iter()
                .filter(|field| match field.value() {
                    FormFieldValue::Text(text) | FormFieldValue::Choice(text) => {
                        text.chars().any(|c| !c.is_control() && !in_winansi(c))
                    }
                    _ => false,
                })
                .map(|field| field.name().to_string())
                .collect(),
        );
    }

    // Derived on each read, so a value set after its page was marked counts.
    fn text_warnings(&self) -> Vec<String> {
        let Some(resolved) = self.resolved_fields.get() else {
            return Vec::new();
        };

        let current: HashSet<usize> = self.pages.iter().map(|page| page.source).collect();
        let flattened = |name: &str| -> Vec<&Widget> {
            resolved
                .widgets(name)
                .iter()
                .filter(|widget| {
                    !widget.hidden
                        && widget.page.is_some_and(|page| {
                            current.contains(&page) && self.form_flatten.covers(page)
                        })
                })
                .collect()
        };

        // A flatten draws a value set here on every widget titled with the
        // field's name or its last segment, and on no other.
        let set = self.field_texts.keys().filter_map(|name| {
            let widgets = flattened(name);

            if widgets.is_empty() {
                None
            } else if !widgets.iter().all(|widget| widget.titled(name)) {
                Some(format!(
                    "field '{name}' holds a value that flattening could not draw into its \
                     appearance"
                ))
            } else if self.claims_others(name, resolved.widgets(name).len()) {
                Some(format!(
                    "field '{name}' shares its name with another widget, so flattening may draw \
                     its value there as well"
                ))
            } else {
                None
            }
        });
        let stored = self
            .unshown
            .iter()
            .flatten()
            .filter(|name| !self.field_texts.contains_key(*name))
            .filter(|name| flattened(name).iter().any(|widget| !widget.appears))
            .map(|name| {
                format!(
                    "field '{name}' holds characters outside Windows-1252, which flattening may \
                     not draw as written"
                )
            });

        set.chain(stored).collect()
    }

    fn claims_others(&self, name: &str, own: usize) -> bool {
        let titles = self
            .widget_titles
            .get_or_init(|| form_tree::widget_titles(self.editor.source()));

        form_tree::claimed_by(titles, name) > own
    }

    // Normalize imported pages through a snapshot so later page operations treat
    // them as ordinary pages.
    pub(crate) fn merge(&mut self, bytes: &[u8], incoming: &Incoming) -> Result<(), MergeError> {
        // A page-less snapshot reopens by scanning, which finds deleted pages.
        let count = self.pages.len();
        if count == 0 {
            return Err(MergeError::NoPages);
        }
        self.check_span(0, count - 1)?;
        // Before the snapshot, which carries out marked redactions for good.
        incoming.ensure_forms_stay_apart(self.editor.source(), &self.source_pages())?;

        self.rebuild(Rebuild::Merge, |mut scratch| {
            scratch.allow_invalidating_signatures(true);
            scratch.allow_changes_certification_forbids(true);
            let expected = count + scratch.merge_from_bytes(bytes)?;
            let fresh = DocumentEditor::from_bytes(scratch.save_to_bytes()?)?;

            let got = fresh.current_page_count();
            if got != expected {
                return Err(MergeError::Miscount { expected, got });
            }

            Ok(((), fresh))
        })
    }

    // Apply `transform` to a full-write snapshot and replace only on success.
    // Callers ensure every page is readable before taking the snapshot.
    pub(crate) fn rebuild<T, E: From<pdf_oxide::Error>>(
        &mut self,
        cause: Rebuild,
        transform: impl FnOnce(DocumentEditor) -> Result<(T, DocumentEditor), E>,
    ) -> Result<T, E> {
        self.ensure_no_refused_pass()?;

        self.ensure_redactions_seen(0..self.pages.len(), false)?;

        let every_page: Vec<usize> = (0..self.pages.len()).collect();
        let written = self.write_warnings().to_vec();
        self.record_implicit_pass(0..self.pages.len());

        let built = self
            .editor
            .extract_pages_to_bytes(&every_page)
            .and_then(|bytes| self.without_orphans(bytes, SaveOptions::full_rewrite(), true))
            .and_then(DocumentEditor::from_bytes)
            .map_err(E::from)
            .and_then(transform);

        match built {
            Ok((value, fresh)) => {
                self.replace(fresh, cause);

                Ok(value)
            }
            Err(e) => {
                self.held_warnings = Some(written);

                Err(e)
            }
        }
    }

    fn replace(&mut self, fresh: DocumentEditor, cause: Rebuild) {
        let carried_warnings = self.all_flatten_warnings();
        let pdf_a = match cause {
            Rebuild::Merge => self.pdf_a(),
            Rebuild::Conversion(level) => Some(level),
        };
        *self = Self {
            rebuilt: Some(cause),
            rebuild_unsaved: true,
            pdf_a,
            carried_warnings,
            ..Self::new(fresh)
        };

        // What was signed is not what the replacement holds.
        self.allow_signatures_to_go();
    }

    // Failed builds are not cached, so malformed trees fail consistently. The
    // `&mut` upstream half comes back too: every caller needs both, and one
    // borrow of `self` cannot give them.
    pub(crate) fn resolved_fields(&mut self) -> NifResult<(&Resolved, &mut DocumentEditor)> {
        let Self {
            editor,
            resolved_fields,
            ..
        } = self;

        let resolved = match resolved_fields.get() {
            Some(resolved) => resolved,
            None => {
                let built = form_tree::resolved(editor.source())?;

                resolved_fields.get_or_init(|| built)
            }
        };

        Ok((resolved, editor))
    }

    // The mirror's length, not `current_page_count`: every mirror-bounded write
    // is bounded by this.
    pub(crate) fn visible_page_count(&self) -> usize {
        self.pages.len()
    }

    // The visible pages as source indices, in output order — the index space
    // upstream keys its destructive redaction set by.
    pub(crate) fn source_pages(&self) -> Vec<usize> {
        self.pages.iter().map(|page| page.source).collect()
    }

    // Where each source page now sits; a deleted page has no entry.
    pub(crate) fn current_pages(&self) -> HashMap<usize, usize> {
        let mut current = HashMap::new();

        for (index, page) in self.pages.iter().enumerate() {
            current.entry(page.source).or_insert(index);
        }

        current
    }

    pub(crate) fn source_page(&self, page_index: usize) -> Result<usize, OutOfRange> {
        self.pending(page_index, |_| None::<()>)
            .map(|(source, _)| source)
    }

    fn pending<T: Copy>(
        &self,
        page_index: usize,
        pick: impl FnOnce(&PageEdits) -> Option<T>,
    ) -> Result<(usize, Option<T>), OutOfRange> {
        let page = self.pages.get(page_index).ok_or(OutOfRange {
            index: page_index,
            count: self.pages.len(),
        })?;

        Ok((page.source, pick(page)))
    }

    // Record only after a successful write.
    fn record<T: Copy>(
        &mut self,
        page_index: usize,
        value: T,
        write: impl FnOnce(&mut DocumentEditor, usize, T) -> pdf_oxide::error::Result<()>,
        slot: impl FnOnce(&mut PageEdits) -> &mut Option<T>,
    ) -> Result<(), PageError> {
        let count = self.pages.len();
        let page = self.pages.get_mut(page_index).ok_or(OutOfRange {
            index: page_index,
            count,
        })?;

        write(&mut self.editor, page_index, value)?;
        *slot(page) = Some(value);

        Ok(())
    }

    pub(crate) fn delete_page(&mut self, page_index: usize) -> pdf_oxide::error::Result<()> {
        self.editor.remove_page(page_index)?;
        self.pages.remove(page_index);

        Ok(())
    }

    // Shadows upstream's `move_page` on purpose: the mirror is indexed by
    // visible position, so it must take the same permutation, and a NIF must
    // not be able to call one half without the other.
    pub(crate) fn move_page(&mut self, from: usize, to: usize) -> pdf_oxide::error::Result<()> {
        self.editor.move_page(from, to)?;
        let page = self.pages.remove(from);
        self.pages.insert(to, page);

        Ok(())
    }

    // Validate before mutation: rebuilding the mirror requires unique indices,
    // and unreadable pages must not be silently omitted.
    pub(crate) fn check_selection(&self, pages: &[usize]) -> Result<(), PageError> {
        if pages.is_empty() {
            return Err(PageError::BadSelection);
        }

        let count = self.pages.len();
        let mut seen = HashSet::with_capacity(pages.len());
        for &index in pages {
            if index >= count {
                return Err(OutOfRange { index, count }.into());
            }
            if !seen.insert(index) {
                return Err(PageError::BadSelection);
            }
        }

        self.check_readable(pages.iter().copied())
    }

    // `check_selection` for the inclusive `first..=last`, without materializing
    // it: the bounds must be known before a caller-sized range is allocated.
    // Inclusive so a range ending at `usize::MAX` needs no `+ 1` to reach here.
    pub(crate) fn check_span(&self, first: usize, last: usize) -> Result<(), PageError> {
        if last < first {
            return Err(PageError::BadSelection);
        }

        let count = self.pages.len();
        if last >= count {
            return Err(OutOfRange {
                index: first.max(count),
                count,
            }
            .into());
        }

        self.check_readable(first..=last)
    }

    fn check_readable(&self, indices: impl Iterator<Item = usize>) -> Result<(), PageError> {
        for index in indices {
            self.editor.source().get_page(self.pages[index].source)?;
        }

        Ok(())
    }

    // Keep the upstream page order and binding mirror in one operation.
    pub(crate) fn keep_pages(&mut self, pages: &[usize]) -> Result<(), PageError> {
        self.check_selection(pages)?;
        self.editor.select_pages(pages)?;

        let mut entries: Vec<Option<PageEdits>> = std::mem::take(&mut self.pages)
            .into_iter()
            .map(Some)
            .collect();
        self.pages = pages
            .iter()
            .filter_map(|&index| entries[index].take())
            .collect();

        Ok(())
    }

    // Callers validate first, with `check_selection` or `check_span`, so a bad
    // selection is reported before the rewrite refusals they check in between; a
    // repeated index would reach upstream, which writes the page twice.
    pub(crate) fn extract_pages(&mut self, pages: &[usize]) -> Result<Vec<u8>, PageError> {
        self.ensure_no_refused_pass()?;
        self.ensure_redactions_seen(pages.iter().copied(), false)?;
        self.record_implicit_pass(pages.iter().copied());
        let bytes = self.editor.extract_pages_to_bytes(pages)?;

        Ok(self.without_orphans(bytes, SaveOptions::full_rewrite(), true)?)
    }

    // `source()` is the pre-edit document, so an unchanged rotation must be
    // read at the recorded source index rather than at the visible one.
    pub(crate) fn effective_rotation(&self, page_index: usize) -> Result<i32, PageError> {
        let (source, set) = self.pending(page_index, |page| page.rotation)?;

        match set {
            Some(rotation) => Ok(rotation),
            None => Ok(self.editor.source().get_page_rotation(source)?),
        }
    }

    pub(crate) fn write_rotation(
        &mut self,
        page_index: usize,
        degrees: i32,
    ) -> Result<(), PageError> {
        self.record(
            page_index,
            degrees,
            DocumentEditor::set_page_rotation,
            |page| &mut page.rotation,
        )
    }

    // Read unchanged boxes from the source to preserve inheritance and indirection.
    pub(crate) fn effective_media_box(&self, page_index: usize) -> Result<[f32; 4], PageError> {
        let (source, set) = self.pending(page_index, |page| page.media_box)?;

        match set {
            Some(media_box) => Ok(media_box),
            None => Ok(self
                .editor
                .source()
                .get_page_media_box(source)
                .map(|(llx, lly, urx, ury)| [llx, lly, urx, ury])?),
        }
    }

    pub(crate) fn effective_crop_box(
        &self,
        page_index: usize,
    ) -> Result<Option<[f32; 4]>, PageError> {
        let (source, set) = self.pending(page_index, |page| page.crop_box)?;

        match set {
            Some(crop_box) => Ok(Some(crop_box)),
            None => Ok(read_crop_box(self.editor.source(), source)?),
        }
    }

    pub(crate) fn write_media_box(
        &mut self,
        page_index: usize,
        corners: [f32; 4],
    ) -> Result<(), PageError> {
        self.record(
            page_index,
            corners,
            DocumentEditor::set_page_media_box,
            |page| &mut page.media_box,
        )
    }

    pub(crate) fn write_crop_box(
        &mut self,
        page_index: usize,
        corners: [f32; 4],
    ) -> Result<(), PageError> {
        self.record(
            page_index,
            corners,
            DocumentEditor::set_page_crop_box,
            |page| &mut page.crop_box,
        )
    }

    // `page_index` is `None` for every page.
    pub(crate) fn mark_redactions(
        &mut self,
        page_index: Option<usize>,
    ) -> pdf_oxide::error::Result<()> {
        match page_index {
            Some(page_index) => self.editor.apply_page_redactions(page_index)?,
            None => self.editor.apply_all_redactions()?,
        }
        self.redacting = true;

        Ok(())
    }

    // Marked as well as added: an added region alone is only painted over.
    pub(crate) fn queue_redaction(
        &mut self,
        page_index: usize,
        corners: [f32; 4],
        fill: Option<[f32; 3]>,
    ) -> pdf_oxide::error::Result<()> {
        self.editor.add_redaction(page_index, corners, fill)?;
        self.mark_redactions(Some(page_index))?;

        if let Some(page) = self.pages.get(page_index) {
            self.redaction_regions.insert(page.source);
        }

        Ok(())
    }

    pub(crate) fn has_queued_redaction(&self, page_index: usize) -> bool {
        self.pages
            .get(page_index)
            .is_some_and(|page| self.redaction_regions.contains(&page.source))
    }

    pub(crate) fn applied_redactions(&self) -> bool {
        self.applied
    }

    // Recorded before applying: an error can leave earlier pages rewritten.
    pub(crate) fn begin_redaction(&mut self) {
        self.redacting = true;
        self.applied = true;
    }

    pub(crate) fn sanitized(&self) -> bool {
        self.sanitized
    }

    // Mirror every successful scrub so reads match staged output.
    pub(crate) fn record_sanitize(&mut self, scrub_metadata: bool, remove_embedded_files: bool) {
        self.sanitized = true;

        if scrub_metadata {
            self.info = Some(MetadataNif::scrubbed());
            self.xmp_scrubbed = true;
        }
        if remove_embedded_files {
            self.editor.clear_embedded_files();
            self.embedded.clear();
            self.embedded_scrubbed = true;
        }
    }

    pub(crate) fn embedded_scrubbed(&self) -> bool {
        self.embedded_scrubbed
    }

    pub(crate) fn pdf_a(&self) -> Option<PdfALevel> {
        self.pdf_a.filter(|_| !self.xmp_scrubbed)
    }

    pub(crate) fn embedded_files(&self) -> &[EmbeddedFile] {
        &self.embedded
    }

    // Upstream first: it owns `is_modified`, and the mirror must not record an
    // attachment the editor rejected.
    pub(crate) fn attach_file(&mut self, file: EmbeddedFile) -> pdf_oxide::error::Result<()> {
        self.editor.embed_file_with_options(file.clone())?;
        self.embedded.push(file);

        Ok(())
    }

    pub(crate) fn info(&self) -> Option<&MetadataNif> {
        self.info.as_ref()
    }

    pub(crate) fn seeded_info(&self) -> MetadataNif {
        self.info
            .clone()
            .unwrap_or_else(|| read_metadata(self.editor.source()))
    }

    // Upstream first, as for `attach_file`. Always the whole struct, so clearing
    // the last field replaces the earlier dictionary rather than keeping it.
    pub(crate) fn write_info(&mut self, info: MetadataNif) -> pdf_oxide::error::Result<()> {
        let base = self.editor.get_info()?;
        self.editor.set_info(to_document_info(&info, base))?;
        self.info = Some(info);

        Ok(())
    }
}

impl Deref for OpenEditor {
    type Target = DocumentEditor;

    fn deref(&self) -> &Self::Target {
        &self.editor
    }
}

impl DerefMut for OpenEditor {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.editor
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> String {
        format!(
            "{}/../../test/fixtures/{}",
            env!("CARGO_MANIFEST_DIR"),
            name
        )
    }

    fn open(name: &str) -> OpenEditor {
        OpenEditor::new(DocumentEditor::open(fixture(name)).expect("fixture opens"))
    }

    #[test]
    fn a_visible_index_past_the_mirror_is_out_of_range() {
        let editor = open("sample.pdf");

        assert_eq!(editor.source_page(2), Ok(2));
        assert_eq!(
            editor.source_page(3),
            Err(OutOfRange { index: 3, count: 3 })
        );
    }

    #[test]
    fn an_undone_move_restores_source_order() {
        let mut editor = open("sample.pdf");
        editor.move_page(0, 2).expect("page moved");
        assert_eq!(editor.source_pages(), [1, 2, 0]);

        editor.move_page(2, 0).expect("page moved back");

        assert_eq!(editor.source_pages(), [0, 1, 2]);
    }

    #[test]
    fn a_selection_reorders_the_mirror() {
        let mut editor = open("sample.pdf");
        editor.write_rotation(0, 90).expect("rotation written");

        editor.keep_pages(&[2, 0]).expect("pages kept");

        assert_eq!(editor.source_pages(), [2, 0]);
        assert_eq!(editor.effective_rotation(1).ok(), Some(90));
    }

    #[test]
    fn a_repeated_or_empty_selection_is_refused_before_upstream_runs() {
        let mut editor = open("sample.pdf");

        assert!(matches!(
            editor.keep_pages(&[1, 1]),
            Err(PageError::BadSelection)
        ));
        assert!(matches!(
            editor.keep_pages(&[]),
            Err(PageError::BadSelection)
        ));
        assert!(matches!(
            editor.keep_pages(&[0, 3]),
            Err(PageError::OutOfRange(OutOfRange { index: 3, count: 3 }))
        ));
        assert_eq!(editor.source_pages(), [0, 1, 2]);
        assert!(!editor.is_modified());
    }

    #[test]
    fn a_span_is_bounded_without_being_materialized() {
        let editor = open("sample.pdf");

        assert!(editor.check_span(1, 2).is_ok());
        assert!(editor.check_span(2, 2).is_ok());
        assert!(matches!(
            editor.check_span(2, 1),
            Err(PageError::BadSelection)
        ));
        assert!(matches!(
            editor.check_span(0, usize::MAX),
            Err(PageError::OutOfRange(OutOfRange { index: 3, count: 3 }))
        ));
        assert!(matches!(
            editor.check_span(5, 9),
            Err(PageError::OutOfRange(OutOfRange { index: 5, count: 3 }))
        ));
    }

    #[test]
    fn a_page_the_source_cannot_resolve_is_refused() {
        let mut editor = open("broken_page.pdf");

        assert!(matches!(
            editor.keep_pages(&[0, 2]),
            Err(PageError::Upstream(_))
        ));
        assert_eq!(editor.source_pages(), [0, 1, 2]);
        assert!(editor.check_selection(&[1, 0]).is_ok());
    }

    #[test]
    fn a_failed_file_write_keeps_a_filled_and_redacted_editor_modified() {
        let mut editor = open("flatten.pdf");
        editor
            .set_field_value("full_name", FormFieldValue::Text("Ada".to_string()))
            .expect("the field is set");
        editor.mark_redactions(None).expect("pages marked");
        assert!(editor.leaves_orphans());

        let missing = Path::new(env!("CARGO_MANIFEST_DIR")).join("no/such/folder/out.pdf");
        assert!(editor
            .write_file(&missing, SaveOptions::full_rewrite())
            .is_err());
        assert!(editor.modified());
    }

    #[test]
    fn a_merge_failing_after_its_snapshot_discards_the_snapshot_flatten_warnings() {
        let mut editor = open("flatten_root_resources.pdf");
        editor.flatten_forms().expect("forms marked");

        assert!(editor.merge(b"not a pdf", &Incoming::default()).is_err());
        assert!(editor.all_flatten_warnings().is_empty());

        editor.save_to_bytes().expect("editor writes");
        editor.record_full_write();
        assert_eq!(editor.all_flatten_warnings().len(), 1);
    }

    #[test]
    fn a_rebuild_failing_after_its_snapshot_leaves_the_editor_as_it_was() {
        let mut editor = open("flatten_root_resources.pdf");
        editor.flatten_forms().expect("forms marked");

        let failed = editor.rebuild(Rebuild::Conversion(PdfALevel::A2b), |_| {
            Err::<((), DocumentEditor), _>(pdf_oxide::Error::InvalidPdf("refused".into()))
        });

        assert!(failed.is_err());
        assert_eq!(editor.rebuilt(), None);
        assert!(editor.all_flatten_warnings().is_empty());

        editor.save_to_bytes().expect("editor writes");
        editor.record_full_write();
        assert_eq!(editor.all_flatten_warnings().len(), 1);
    }
}
