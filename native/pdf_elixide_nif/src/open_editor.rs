use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    ops::{Deref, DerefMut, Range},
    path::Path,
    sync::OnceLock,
};

use pdf_oxide::{
    compliance::PdfALevel,
    editor::{form_fields::FormFieldValue, DocumentEditor, DocumentInfo, EditableDocument},
    extractors::forms::FieldType,
    writer::EmbeddedFile,
    PdfDocument,
};
use rustler::NifResult;

use crate::{
    form_tree::{self, Appearance, Resolved, Widget},
    merge::{
        declares_structure, on_import_stack, root_declares_resources, Incoming, MergeError,
        PageAttrs,
    },
    metadata::{has_info_text, read_metadata, to_document_info, MetadataNif},
    pages::read_crop_box,
};

// Upstream's editor plus the mirrors that compensate for what it keeps private
// or drops on a write, inside the `Closable` so every mirror shares its guard.
pub(crate) struct OpenEditor {
    editor: DocumentEditor,
    // Cacheable while no bound operation mutates the source document or fields.
    resolved_fields: OnceLock<Resolved>,
    // Visible pages in output order, including pending rotations and boxes.
    pages: Vec<PageEdits>,
    // Re-supplied after full writes drain the editor's pending list.
    embedded: Vec<EmbeddedFile>,
    // Caller-visible `/Info` values once a setter has run; `None` answers from
    // the source.
    info: Option<MetadataNif>,
    // Source pages carrying a queued region — the half of upstream's destructive
    // page set nothing exposes. It only grows: a region cannot be withdrawn.
    redaction_regions: HashSet<usize>,
    // Pending erase overlays by source page; `clear_erase` removes entries.
    erased_regions: HashSet<usize>,
    // Set after a deletion so whole-document flattens re-mark surviving pages
    // through the mapped per-page methods.
    pages_deleted: bool,
    // Set once a destructive redaction or sanitization has rewritten content,
    // which an incremental save carries none of.
    redacted: bool,
    // Set once a sanitization has scrubbed the catalog, which only a collecting
    // write completes.
    sanitized: bool,
    // Set once a destructive pass has run; a second one is refused from here on.
    applied: Option<AppliedPass>,
    // Monotonic scan gates, not current marks: marks can be removed or their
    // pages deleted. Each flag skips a quadratic scan of an untouched category.
    redactions_marked: bool,
    annotations_marked: bool,
    forms_marked: bool,
    // Set once sanitization dropped the source's embedded-file name tree, which
    // the editor otherwise keeps listing from `source()`.
    embedded_scrubbed: bool,
    // Set once sanitization dropped the source's JavaScript name tree. With
    // `embedded_scrubbed`, the whole record of what the staged catalog lost.
    javascript_scrubbed: bool,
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
    // Set when the source path is not valid UTF-8, which an incremental save
    // cannot reopen.
    source_path_lossy: bool,
    // Upstream's flatten warnings from a snapshot that did not land, which
    // upstream never clears and the next write reports again.
    discarded_warnings: Vec<Range<usize>>,
    // `None` records a set value that is not a single string.
    field_texts: HashMap<String, Option<String>>,
    form_flatten: FormFlatten,
    // Stored values that could not be redrawn at mark time.
    undrawn: BTreeMap<String, Undrawn>,
    redrawn: usize,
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

#[derive(Clone, Copy, Debug, PartialEq)]
enum Undrawn {
    Stale,
    NonAscii,
    SharedName,
}

impl Undrawn {
    fn warning(self, name: &str) -> String {
        match self {
            Undrawn::Stale => format!(
                "field '{name}' holds a value that flattening could not draw into its appearance"
            ),
            Undrawn::NonAscii => format!(
                "field '{name}' holds non-ASCII text, which flattening does not draw as written"
            ),
            Undrawn::SharedName => format!(
                "field '{name}' shares its name with another widget, so flattening may draw \
                 its value there as well"
            ),
        }
    }
}

// Table 228, bit 14. Redrawing a password field would print its value.
const PASSWORD_FLAG: u32 = 1 << 13;

// Each setter re-extracts every field; bound automatic redraws' quadratic work.
const REDRAW_BUDGET: usize = 1_000_000;

fn redraw_allowance(fields: usize, redrawn: usize) -> usize {
    (REDRAW_BUDGET / fields.max(1)).saturating_sub(redrawn)
}

// Redrawing hidden widgets would expose values the form keeps off the page.
fn in_flatten(widget: &Widget, current: &HashSet<usize>, flatten: &FormFlatten) -> bool {
    !widget.hidden
        && widget
            .page
            .is_some_and(|page| current.contains(&page) && flatten.covers(page))
}

// What last replaced the editor with one built from bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rebuild {
    Merge,
    Conversion(PdfALevel),
}

// Upstream keeps every region and mark a pass applied, so what that pass covered
// has to be recorded to tell it from what was queued or marked since.
struct AppliedPass {
    // Source pages marked when the pass ran.
    marked: HashSet<usize>,
    // Source pages given a region after it.
    queued_since: HashSet<usize>,
    // False until the pass finishes; after an error its committed pages are unknown.
    completed: bool,
}

// A visible page's source identity and pending properties in output order.
struct PageEdits {
    source: usize,
    rotation: Option<i32>,
    media_box: Option<[f32; 4]>,
    crop_box: Option<[f32; 4]>,
}

pub(crate) enum Marked {
    Redactions,
    Annotations,
    Forms,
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
            erased_regions: HashSet::new(),
            pages_deleted: false,
            redacted: false,
            sanitized: false,
            applied: None,
            redactions_marked: false,
            annotations_marked: false,
            forms_marked: false,
            embedded_scrubbed: false,
            javascript_scrubbed: false,
            xmp_scrubbed: false,
            rebuilt: None,
            rebuild_unsaved: false,
            write_unpublished: false,
            pdf_a: None,
            carried_warnings: Vec::new(),
            discarded_warnings: Vec::new(),
            field_texts: HashMap::new(),
            form_flatten: FormFlatten::default(),
            undrawn: BTreeMap::new(),
            redrawn: 0,
            widget_titles: OnceLock::new(),
            source_path_lossy: false,
        }
    }

    pub(crate) fn from_path(editor: DocumentEditor, path: &Path) -> Self {
        Self {
            source_path_lossy: path.to_str().is_none(),
            ..Self::new(editor)
        }
    }

    pub(crate) fn source_path_lossy(&self) -> bool {
        self.source_path_lossy
    }

    pub(crate) fn modified(&self) -> bool {
        self.editor.is_modified() || self.rebuild_unsaved || self.write_unpublished
    }

    pub(crate) fn rebuilt(&self) -> Option<Rebuild> {
        self.rebuilt
    }

    // Only a successful full write clears pending changes.
    pub(crate) fn record_full_write(&mut self) {
        self.rebuild_unsaved = false;
        self.write_unpublished = false;
    }

    pub(crate) fn record_unpublished_write(&mut self) {
        self.write_unpublished = true;
    }

    pub(crate) fn all_flatten_warnings(&self) -> Vec<String> {
        let mut warnings = self.carried_warnings.clone();
        warnings.extend(
            self.editor
                .flatten_warnings()
                .iter()
                .enumerate()
                .filter(|(index, _)| !self.discarded_warnings.iter().any(|r| r.contains(index)))
                .map(|(_, warning)| warning.clone()),
        );
        warnings.extend(self.text_warnings());

        warnings
    }

    pub(crate) fn set_field_value(
        &mut self,
        name: &str,
        value: FormFieldValue,
    ) -> pdf_oxide::error::Result<()> {
        let text = match &value {
            FormFieldValue::Text(text) | FormFieldValue::Choice(text) => Some(text.clone()),
            _ => None,
        };

        self.editor.set_form_field_value(name, value)?;
        self.field_texts.insert(name.to_string(), text);

        Ok(())
    }

    // Re-setting a stored value enables upstream's generator for blank appearances.
    pub(crate) fn flatten_form_text(&mut self, source_page: Option<usize>) {
        match source_page {
            Some(page) => {
                self.form_flatten.pages.insert(page);
            }
            None => self.form_flatten.all = true,
        }

        // An unreadable tree is left to the write; walking it here is not safe.
        if self.resolved_fields().is_err() {
            return;
        }

        let current: HashSet<usize> = self.pages.iter().map(|page| page.source).collect();
        let Self {
            editor,
            resolved_fields,
            field_texts,
            form_flatten,
            undrawn,
            redrawn,
            widget_titles,
            ..
        } = self;
        let Some(resolved) = resolved_fields.get() else {
            return;
        };
        let Ok(fields) = editor.get_form_fields() else {
            return;
        };
        let allowed = redraw_allowance(fields.len(), *redrawn);

        let mut seen = HashSet::new();
        let mut redraw = Vec::new();

        for field in fields {
            let name = field.name();

            if !seen.insert(name.to_string())
                || field_texts.contains_key(name)
                || !resolved.is_writable(name)
            {
                continue;
            }

            let value = field.value();
            let (FormFieldValue::Text(text) | FormFieldValue::Choice(text)) = &value else {
                continue;
            };
            let attrs = resolved.attrs(name);
            let field_type = attrs.as_ref().and_then(|attrs| attrs.field_type.as_ref());

            if text.is_empty() || !matches!(field_type, Some(FieldType::Text | FieldType::Choice)) {
                continue;
            }

            let widgets: Vec<&Widget> = resolved
                .widgets(name)
                .iter()
                .filter(|widget| in_flatten(widget, &current, form_flatten))
                .collect();
            let appearances: Vec<Appearance> = widgets
                .iter()
                .map(|widget| {
                    widget.obj_ref.map_or(Appearance::Other, |obj_ref| {
                        form_tree::appearance(editor.source(), obj_ref)
                    })
                })
                .collect();

            let password = attrs
                .and_then(|attrs| attrs.flags)
                .is_some_and(|flags| flags & PASSWORD_FLAG != 0);
            let redrawable = text.is_ascii()
                && !password
                && widgets.iter().all(|widget| widget.redraws_for(name))
                && !resolved.shares_leaf(name);

            if appearances.contains(&Appearance::Blank) {
                // Every widget the value would land on has to be this field's.
                let unshared = redrawable && {
                    let titles =
                        widget_titles.get_or_init(|| form_tree::widget_titles(editor.source()));

                    form_tree::claimed_by(titles, name) == widgets.len()
                };

                if unshared && redraw.len() < allowed {
                    redraw.push((name.to_string(), value));
                } else {
                    undrawn.insert(name.to_string(), Undrawn::Stale);
                }
            } else if appearances.contains(&Appearance::Missing) && !text.is_ascii() {
                undrawn.insert(name.to_string(), Undrawn::NonAscii);
            }
        }

        for (name, value) in redraw {
            let text = match &value {
                FormFieldValue::Text(text) | FormFieldValue::Choice(text) => text.clone(),
                _ => continue,
            };

            if editor.set_form_field_value(&name, value).is_ok() {
                *redrawn += 1;
                field_texts.insert(name, Some(text));
            } else {
                undrawn.insert(name, Undrawn::Stale);
            }
        }
    }

    fn claims_others(&self, name: &str, own: &[&Widget]) -> bool {
        let titles = self
            .widget_titles
            .get_or_init(|| form_tree::widget_titles(self.editor.source()));

        form_tree::claimed_by(titles, name) != own.len()
    }

    // Derived on each read, so a value set after its page was marked counts.
    fn text_warnings(&self) -> Vec<String> {
        let Some(resolved) = self.resolved_fields.get() else {
            return Vec::new();
        };

        let current: HashSet<usize> = self.pages.iter().map(|page| page.source).collect();
        let names: BTreeSet<&String> = self.field_texts.keys().chain(self.undrawn.keys()).collect();

        names
            .into_iter()
            .filter_map(|name| {
                let widgets: Vec<&Widget> = resolved
                    .widgets(name)
                    .iter()
                    .filter(|widget| in_flatten(widget, &current, &self.form_flatten))
                    .collect();

                if widgets.is_empty() {
                    return None;
                }

                let undrawn = match self.field_texts.get(name) {
                    Some(Some(text)) if !text.is_empty() => {
                        if !widgets.iter().all(|widget| widget.redraws_for(name)) {
                            Some(Undrawn::Stale)
                        } else if resolved.shares_leaf(name) || self.claims_others(name, &widgets) {
                            Some(Undrawn::SharedName)
                        } else if !text.is_ascii() {
                            Some(Undrawn::NonAscii)
                        } else {
                            None
                        }
                    }
                    Some(_) => None,
                    None => self.undrawn.get(name).copied(),
                };

                undrawn.map(|undrawn| undrawn.warning(name))
            })
            .collect()
    }

    // Normalize imported pages through a snapshot so later page operations treat
    // them as ordinary pages.
    pub(crate) fn merge(&mut self, incoming: &Incoming) -> Result<usize, MergeError> {
        if incoming.pages.is_empty() {
            return Ok(0);
        }

        // A page-less snapshot reopens by scanning, which finds deleted pages.
        let count = self.pages.len();
        if count == 0 {
            return Err(MergeError::NoPages);
        }

        let every_page: Vec<usize> = (0..count).collect();
        self.check_selection(&every_page)?;
        // Decide before the snapshot, whose pending flattens append warnings.
        let takes_resources = incoming.pages.iter().position(|page| !page.owns_resources);
        if let Some(page) = takes_resources {
            if root_declares_resources(self.editor.source()) {
                return Err(MergeError::TakesDestinationResources { page });
            }
        }
        if let Some(page) = incoming.tagged_page {
            if declares_structure(self.editor.source()) {
                return Err(MergeError::CollidesWithStructure { page });
            }
        }
        let written = self.editor.flatten_warnings().len();
        let (added, fresh) = match self.merge_snapshot(incoming, &every_page, takes_resources) {
            Ok(merged) => merged,
            Err(e) => {
                self.discard_warnings_since(written);

                return Err(e);
            }
        };

        let fixes = inheritance_fixes(fresh.source(), count, &incoming.pages);
        self.replace(fresh, Rebuild::Merge);

        for (index, fix) in fixes {
            if let Some(rotation) = fix.rotation {
                self.write_rotation(index, rotation)?;
            }
            if let Some(media_box) = fix.media_box {
                self.write_media_box(index, media_box)?;
            }
            if let Some(crop_box) = fix.crop_box {
                self.write_crop_box(index, crop_box)?;
            }
        }

        Ok(added)
    }

    // Apply `transform` to a full-write snapshot and replace only on success.
    // Callers ensure every page is readable before taking the snapshot.
    pub(crate) fn rebuild<T, E: From<pdf_oxide::Error>>(
        &mut self,
        cause: Rebuild,
        transform: impl FnOnce(DocumentEditor) -> Result<(T, DocumentEditor), E>,
    ) -> Result<T, E> {
        let every_page: Vec<usize> = (0..self.pages.len()).collect();
        let written = self.editor.flatten_warnings().len();

        let built = self
            .snapshot(&every_page)
            .and_then(|(snapshot, info)| scratch_editor(snapshot, &self.embedded, info))
            .map_err(E::from)
            .and_then(transform);

        match built {
            Ok((value, fresh)) => {
                self.replace(fresh, cause);

                Ok(value)
            }
            Err(e) => {
                self.discard_warnings_since(written);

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
    }

    fn discard_warnings_since(&mut self, written: usize) {
        let now = self.editor.flatten_warnings().len();
        if now > written {
            self.discarded_warnings.push(written..now);
        }
    }

    // Avoid `extract_pages`, whose resupply would make a failed rebuild modified.
    // The attachments and `/Info` the snapshot drops go onto the scratch editor.
    fn snapshot(
        &mut self,
        every_page: &[usize],
    ) -> pdf_oxide::error::Result<(Vec<u8>, Option<DocumentInfo>)> {
        self.editor.clear_embedded_files();
        let snapshot = self.editor.extract_pages_to_bytes(every_page)?;

        let info = self.seeded_info();
        let info = has_info_text(&info).then(|| to_document_info(&info));

        Ok((snapshot, info))
    }

    // Every failure after the snapshot returns through here, so `merge` discards
    // its warnings in one place.
    fn merge_snapshot(
        &mut self,
        incoming: &Incoming,
        every_page: &[usize],
        takes_resources: Option<usize>,
    ) -> Result<(usize, DocumentEditor), MergeError> {
        let (snapshot, info) = self.snapshot(every_page)?;
        let embedded = &self.embedded;
        let (added, fresh) = on_import_stack(|| {
            let mut scratch = scratch_editor(snapshot, embedded, info)?;
            let added = scratch.merge_from_bytes(&incoming.bytes)?;
            let fresh = DocumentEditor::from_bytes(scratch.save_to_bytes()?)?;

            Ok((added, fresh))
        })?;

        let count = every_page.len();
        let expected = count + incoming.pages.len();
        let got = fresh.current_page_count();
        if added != incoming.pages.len() || got != expected {
            return Err(MergeError::Miscount { expected, got });
        }

        // Checked again on the written root: it, not the source's, is what a merged
        // page inherits from.
        if let Some(page) = takes_resources {
            if root_declares_resources(fresh.source()) {
                return Err(MergeError::TakesDestinationResources { page });
            }
        }

        Ok((added, fresh))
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
        self.pages_deleted = true;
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

        // Dropping a page leaves the same gap between output and source
        // indices a deletion does, which whole-document marks must re-map.
        if pages.len() < self.pages.len() {
            self.pages_deleted = true;
        }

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

    // Re-supply state that a full write drains or omits before every extraction.
    // Callers validate first, with `check_selection` or `check_span`, so a bad
    // selection is reported before the rewrite refusals they check in between; a
    // repeated index would reach upstream, which writes the page twice.
    pub(crate) fn extract_pages(&mut self, pages: &[usize]) -> Result<Vec<u8>, PageError> {
        self.resupply_embedded()?;
        self.resupply_info()?;

        Ok(self.editor.extract_pages_to_bytes(pages)?)
    }

    pub(crate) fn pages_deleted(&self) -> bool {
        self.pages_deleted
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

    // Every marking NIF must enable its category's scan.
    pub(crate) fn mark(&mut self, what: Marked) {
        let flag = match what {
            Marked::Redactions => &mut self.redactions_marked,
            Marked::Annotations => &mut self.annotations_marked,
            Marked::Forms => &mut self.forms_marked,
        };

        *flag = true;
    }

    pub(crate) fn erase(
        &mut self,
        page_index: usize,
        corners: &[[f32; 4]],
    ) -> pdf_oxide::error::Result<()> {
        self.editor.erase_regions(page_index, corners)?;

        // Mirror successful calls by source page, including empty slices:
        // upstream records those too. The mirror must match the visible pages.
        debug_assert_eq!(self.pages.len(), self.editor.current_page_count());
        if let Some(page) = self.pages.get(page_index) {
            self.erased_regions.insert(page.source);
        }

        Ok(())
    }

    pub(crate) fn clear_erase(&mut self, page_index: usize) {
        self.editor.clear_erase_regions(page_index);

        if let Some(page) = self.pages.get(page_index) {
            self.erased_regions.remove(&page.source);
        }
    }

    // Upstream keys the region by the source page and marks that page too;
    // only the mark can be taken back, so the region is the half `apply` cannot
    // rediscover.
    pub(crate) fn queue_redaction(
        &mut self,
        page_index: usize,
        corners: [f32; 4],
        fill: Option<[f32; 3]>,
    ) -> pdf_oxide::error::Result<()> {
        self.editor.add_redaction(page_index, corners, fill)?;

        if let Some(page) = self.pages.get(page_index) {
            self.redaction_regions.insert(page.source);
            if let Some(pass) = &mut self.applied {
                pass.queued_since.insert(page.source);
            }
        }
        self.mark(Marked::Redactions);

        Ok(())
    }

    pub(crate) fn queued_redactions(&self) -> &HashSet<usize> {
        &self.redaction_regions
    }

    // Visible pages carrying a queued region or a redaction mark no pass has
    // applied, as `(output, source, queued)`. The mark sweep is gated by
    // `redactions_marked`.
    pub(crate) fn pages_pending_redaction(&self) -> Vec<(usize, usize, bool)> {
        self.pages
            .iter()
            .enumerate()
            .filter_map(|(output, page)| {
                let queued = match &self.applied {
                    None => self.redaction_regions.contains(&page.source),
                    Some(pass) => pass.queued_since.contains(&page.source),
                };
                let marked = self.redactions_marked
                    && self.editor.is_page_marked_for_redaction(output)
                    && self
                        .applied
                        .as_ref()
                        .is_none_or(|pass| !pass.marked.contains(&page.source));

                (queued || marked).then_some((output, page.source, queued))
            })
            .collect()
    }

    pub(crate) fn applied_redactions(&self) -> bool {
        self.applied.is_some()
    }

    // Arm before applying: an error can leave pages rewritten.
    pub(crate) fn arm_redaction(&mut self) {
        let marked = self
            .pages
            .iter()
            .enumerate()
            .filter(|&(output, _)| {
                self.redactions_marked && self.editor.is_page_marked_for_redaction(output)
            })
            .map(|(_, page)| page.source)
            .collect();

        self.redacted = true;
        self.applied = Some(AppliedPass {
            marked,
            queued_since: HashSet::new(),
            completed: false,
        });
    }

    pub(crate) fn complete_redaction(&mut self) {
        if let Some(pass) = &mut self.applied {
            pass.completed = true;
        }
    }

    pub(crate) fn failed_redaction(&self) -> bool {
        self.applied.as_ref().is_some_and(|pass| !pass.completed)
    }

    pub(crate) fn redacted(&self) -> bool {
        self.redacted
    }

    pub(crate) fn sanitized(&self) -> bool {
        self.sanitized
    }

    // Mirror every successful scrub so reads and later resupply match staged output.
    pub(crate) fn record_sanitize(
        &mut self,
        scrub_metadata: bool,
        remove_javascript: bool,
        remove_embedded_files: bool,
    ) {
        self.redacted = true;
        self.sanitized = true;

        if scrub_metadata {
            self.info = Some(MetadataNif::scrubbed());
            self.xmp_scrubbed = true;
        }
        if remove_javascript {
            self.javascript_scrubbed = true;
        }
        if remove_embedded_files {
            self.editor.clear_embedded_files();
            self.embedded.clear();
            self.embedded_scrubbed = true;
        }
    }

    // The entries a sanitization dropped from the catalog the writer builds on.
    pub(crate) fn scrubbed_name_tree_entries(&self) -> Vec<&'static str> {
        let mut entries = Vec::new();
        if self.embedded_scrubbed {
            entries.push("EmbeddedFiles");
        }
        if self.javascript_scrubbed {
            entries.push("JavaScript");
        }

        entries
    }

    pub(crate) fn embedded_scrubbed(&self) -> bool {
        self.embedded_scrubbed
    }

    pub(crate) fn xmp_scrubbed(&self) -> bool {
        self.xmp_scrubbed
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

    // Full writes drain pending attachments, so restore them before repeats.
    pub(crate) fn resupply_embedded(&mut self) -> pdf_oxide::error::Result<()> {
        if self.editor.pending_embedded_files().len() == self.embedded.len() {
            return Ok(());
        }

        self.editor.clear_embedded_files();
        for file in &self.embedded {
            self.editor.embed_file_with_options(file.clone())?;
        }

        Ok(())
    }

    // Supply the source's values when no setter has populated the mirror. A
    // scrub leaves it `Some(scrubbed)`, which stops the resupply: re-reading the
    // source would write the very `/Info` the caller just had removed.
    pub(crate) fn resupply_info(&mut self) -> pdf_oxide::error::Result<()> {
        if self.info.is_some() {
            return Ok(());
        }

        let info = read_metadata(self.editor.source());
        if has_info_text(&info) {
            self.editor.set_info(to_document_info(&info))?;
        }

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
        self.editor.set_info(to_document_info(&info))?;
        self.info = Some(info);

        Ok(())
    }

    // The categories of pending edit the incremental writer silently omits, in
    // the order the editing guide lists them.
    pub(crate) fn dropped_by_an_incremental_save(&self) -> Vec<&'static str> {
        let mut dropped = Vec::new();
        let sources = self.source_pages();

        // Deleting the last page leaves survivors' source and output indices equal.
        if self.pages_deleted {
            dropped.push("page deletions");
        }

        // Deletions preserve source order; an undone move restores it.
        if !sources.is_sorted() {
            dropped.push("page moves");
        }
        if self.pages.iter().any(|page| page.rotation.is_some()) {
            dropped.push("page rotations");
        }
        if self.pages.iter().any(|page| page.media_box.is_some()) {
            dropped.push("page media boxes");
        }
        if self.pages.iter().any(|page| page.crop_box.is_some()) {
            dropped.push("page crop boxes");
        }

        // Region mirrors use source indices; ignore regions on deleted pages.
        if pending_on_a_visible_page(&sources, &self.erased_regions) {
            dropped.push("erased regions");
        }
        if pending_on_a_visible_page(&sources, &self.redaction_regions) {
            dropped.push("queued redaction regions");
        }

        // Each sweep is gated by its `*_marked` flag.
        let any_page = |gate: bool, ask: fn(&DocumentEditor, usize) -> bool| {
            gate && (0..sources.len()).any(|page| ask(&self.editor, page))
        };

        if any_page(
            self.redactions_marked,
            DocumentEditor::is_page_marked_for_redaction,
        ) {
            dropped.push("redaction marks");
        }

        if any_page(
            self.annotations_marked,
            DocumentEditor::is_page_marked_for_flatten,
        ) {
            dropped.push("annotation flatten marks");
        }

        // Check this first to avoid a sweep and catch flattening a page-less editor.
        if self.editor.will_remove_acroform()
            || any_page(
                self.forms_marked,
                DocumentEditor::is_page_marked_for_form_flatten,
            )
        {
            dropped.push("form flatten marks");
        }

        if !self.embedded.is_empty() {
            dropped.push("attachments");
        }

        dropped
    }
}

// Materialize inherited attributes that the destination would change.
struct PageFix {
    rotation: Option<i32>,
    media_box: Option<[f32; 4]>,
    crop_box: Option<[f32; 4]>,
}

fn scratch_editor(
    snapshot: Vec<u8>,
    embedded: &[EmbeddedFile],
    info: Option<DocumentInfo>,
) -> pdf_oxide::error::Result<DocumentEditor> {
    let mut scratch = DocumentEditor::from_bytes(snapshot)?;
    for file in embedded {
        scratch.embed_file_with_options(file.clone())?;
    }
    if let Some(info) = info {
        scratch.set_info(info)?;
    }

    Ok(scratch)
}

// Use the media box to cancel a crop box newly inherited from the destination.
fn inheritance_fixes(
    merged: &PdfDocument,
    first: usize,
    wanted: &[PageAttrs],
) -> Vec<(usize, PageFix)> {
    let mut fixes = Vec::new();

    for (offset, want) in wanted.iter().enumerate() {
        let index = first + offset;
        let rotation = merged.get_page_rotation(index).ok();
        let media_box = merged
            .get_page_media_box(index)
            .ok()
            .map(|(llx, lly, urx, ury)| [llx, lly, urx, ury]);
        let crop_box = read_crop_box(merged, index).ok();

        let fix = PageFix {
            rotation: (rotation != Some(want.rotation)).then_some(want.rotation),
            media_box: (media_box != Some(want.media_box)).then_some(want.media_box),
            crop_box: (crop_box != Some(want.crop_box))
                .then_some(want.crop_box.unwrap_or(want.media_box)),
        };

        if fix.rotation.is_some() || fix.media_box.is_some() || fix.crop_box.is_some() {
            fixes.push((index, fix));
        }
    }

    fixes
}

fn pending_on_a_visible_page(sources: &[usize], pending: &HashSet<usize>) -> bool {
    !pending.is_empty() && sources.iter().any(|source| pending.contains(source))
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
    fn the_redraw_allowance_shrinks_with_the_form_and_with_use() {
        assert_eq!(redraw_allowance(36, 0), REDRAW_BUDGET / 36);
        assert_eq!(redraw_allowance(1_000, 0), 1_000);
        assert_eq!(redraw_allowance(20_000, 0), 50);
        assert_eq!(redraw_allowance(20_000, 30), 20);
        assert_eq!(redraw_allowance(20_000, 80), 0);
        assert_eq!(redraw_allowance(0, 0), REDRAW_BUDGET);
    }

    #[test]
    fn a_fresh_editor_has_nothing_an_incremental_save_drops() {
        let editor = open("sample.pdf");

        assert_eq!(editor.visible_page_count(), 3);
        assert!(editor.dropped_by_an_incremental_save().is_empty());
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
        assert_eq!(editor.dropped_by_an_incremental_save(), ["page moves"]);

        editor.move_page(2, 0).expect("page moved back");

        assert_eq!(editor.source_pages(), [0, 1, 2]);
        assert!(editor.dropped_by_an_incremental_save().is_empty());
    }

    #[test]
    fn a_deletion_keeps_source_order_and_reports_only_itself() {
        let mut editor = open("sample.pdf");
        editor.delete_page(1).expect("page removed");

        assert_eq!(editor.source_pages(), [0, 2]);
        assert_eq!(editor.dropped_by_an_incremental_save(), ["page deletions"]);
    }

    // The region mirror is keyed by source page.
    #[test]
    fn a_queued_region_on_a_deleted_page_is_not_reported() {
        let mut editor = open("sample.pdf");
        editor
            .queue_redaction(1, [10.0, 10.0, 50.0, 50.0], None)
            .expect("region queued");
        assert_eq!(
            editor.dropped_by_an_incremental_save(),
            ["queued redaction regions", "redaction marks"]
        );

        editor.delete_page(1).expect("page removed");

        assert_eq!(editor.dropped_by_an_incremental_save(), ["page deletions"]);
    }

    #[test]
    fn a_selection_reorders_the_mirror_and_reports_what_it_dropped() {
        let mut editor = open("sample.pdf");
        editor.write_rotation(0, 90).expect("rotation written");

        editor.keep_pages(&[2, 0]).expect("pages kept");

        assert_eq!(editor.source_pages(), [2, 0]);
        assert_eq!(editor.effective_rotation(1).ok(), Some(90));
        assert!(editor.pages_deleted());
        assert_eq!(
            editor.dropped_by_an_incremental_save(),
            ["page deletions", "page moves", "page rotations"]
        );
    }

    #[test]
    fn selecting_every_page_in_order_leaves_nothing_to_report() {
        let mut editor = open("sample.pdf");

        editor.keep_pages(&[0, 1, 2]).expect("pages kept");

        assert!(!editor.pages_deleted());
        assert!(editor.dropped_by_an_incremental_save().is_empty());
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

    // No fixture fails a merge after its snapshot, so the incoming bytes are
    // ones `prepare` would never accept.
    #[test]
    fn a_merge_failing_after_its_snapshot_discards_the_snapshot_flatten_warnings() {
        let mut editor = open("flatten_root_resources.pdf");
        editor.flatten_forms().expect("forms marked");
        let incoming = Incoming {
            bytes: b"not a pdf".to_vec(),
            pages: vec![PageAttrs {
                rotation: 0,
                media_box: [0.0, 0.0, 612.0, 792.0],
                crop_box: None,
                owns_resources: true,
            }],
            tagged_page: None,
        };

        assert!(editor.merge(&incoming).is_err());
        assert!(editor.all_flatten_warnings().is_empty());

        editor.save_to_bytes().expect("editor writes");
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
        assert_eq!(editor.all_flatten_warnings().len(), 1);
    }

    #[test]
    fn page_properties_and_erases_are_reported_by_visible_page() {
        let mut editor = open("sample.pdf");
        editor.write_rotation(0, 90).expect("rotation written");
        editor
            .erase(2, &[[0.0, 0.0, 10.0, 10.0]])
            .expect("erase recorded");
        assert_eq!(
            editor.dropped_by_an_incremental_save(),
            ["page rotations", "erased regions"]
        );

        editor.clear_erase(2);

        assert_eq!(editor.dropped_by_an_incremental_save(), ["page rotations"]);
    }
}
