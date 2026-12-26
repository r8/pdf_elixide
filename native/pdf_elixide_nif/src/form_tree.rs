// Validates AcroForm trees and resolves inherited attributes, options and widgets.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    iter::successors,
};

use pdf_oxide::{
    editor::form_fields::FormFieldWrapper,
    extractors::{
        forms::{FieldType, FormExtractor},
        FormField,
    },
    fonts::font_dict::pdfdoc_encoding_lookup,
    object::{Object, ObjectRef},
    optional_content::decode_pdf_text_string,
    PdfDocument,
};
use rustler::{NifResult, NifUntaggedEnum};

use crate::{
    atoms,
    error::{tagged_err, to_nif_err},
};

// One `/Opt` entry (Table 231): a bare export value, or an `[export, display]`
// pair whose second element is what a viewer shows. Untagged so a bare entry
// encodes as a string and a pair as a two-tuple, with no wrapping tag.
#[derive(NifUntaggedEnum, Clone, Debug, PartialEq)]
pub enum ChoiceOptionNif {
    Pair((String, String)),
    Export(String),
}

impl ChoiceOptionNif {
    pub fn exports(&self, value: &str) -> bool {
        match self {
            Self::Pair((export, _)) | Self::Export(export) => export == value,
        }
    }
}

// Bound the native recursion before handing the tree to the uncapped extractor.
const MAX_FIELD_DEPTH: usize = 256;

// Depth alone does not bound a DAG whose shared subtrees are reached by many paths.
const MAX_FIELD_NODES: usize = 100_000;

// Match `FormExtractor`'s private decoder so inline names pair with its rows.
fn field_name(bytes: &[u8]) -> Option<String> {
    match bytes {
        [0xFE, 0xFF, rest @ ..] => {
            let pairs: Vec<u16> = rest
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_be_bytes(*pair))
                .collect();

            String::from_utf16(&pairs).ok()
        }
        _ => Some(
            bytes
                .iter()
                .copied()
                .filter_map(pdfdoc_encoding_lookup)
                .collect(),
        ),
    }
}

// Upstream's `full_name` rule, so the two spellings cannot drift.
fn full_name_of(parent: &str, partial: &str) -> String {
    match (parent.is_empty(), partial.is_empty()) {
        (true, _) => partial.to_string(),
        (_, true) => parent.to_string(),
        _ => format!("{parent}.{partial}"),
    }
}

// Object identity preserves DAG aliases; visit identity separates inline
// fields that share a name.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Owner {
    Ref(ObjectRef),
    Inline(usize),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Widget {
    // Source-page index, not the editor's current page position.
    pub page: Option<usize>,
    pub rect: Option<[f64; 4]>,
    pub on_states: Vec<String>,
    // The widget's own `/T`, which is what a flatten matches a set value by.
    pub title: Option<String>,
    // Whether it carries a normal appearance.
    pub appears: bool,
    // Hidden or NoView (Table 165).
    pub hidden: bool,
}

impl Widget {
    pub fn titled(&self, name: &str) -> bool {
        self.title
            .as_deref()
            .is_some_and(|title| title == name || title == leaf(name))
    }
}

const HIDDEN_FLAGS: i64 = 2 | 32;

fn leaf(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

// Counts page widgets, orphans included: a flatten matches those too.
pub fn widget_titles(doc: &PdfDocument) -> HashMap<String, usize> {
    let mut titles = HashMap::new();

    for index in 0..doc.page_count().unwrap_or_default() {
        let Ok(page) = doc.get_page(index) else {
            continue;
        };
        let Some(annots) = page
            .as_dict()
            .and_then(|dict| dict.get("Annots"))
            .and_then(|raw| resolve(doc, raw))
        else {
            continue;
        };

        for annot in annots.as_array().into_iter().flatten() {
            let Some(annot) = resolve(doc, annot) else {
                continue;
            };
            let Some(dict) = annot.as_dict() else {
                continue;
            };

            if dict.get("Subtype").and_then(Object::as_name) != Some("Widget") {
                continue;
            }

            if let Some(title) = title_of(doc, dict) {
                *titles.entry(title).or_default() += 1;
            }
        }
    }

    titles
}

pub fn claimed_by(titles: &HashMap<String, usize>, name: &str) -> usize {
    let count = |title: &str| titles.get(title).copied().unwrap_or_default();

    match leaf(name) {
        last if last == name => count(name),
        last => count(name) + count(last),
    }
}

fn title_of(doc: &PdfDocument, dict: &HashMap<String, Object>) -> Option<String> {
    dict.get("T")
        .and_then(|raw| resolve(doc, raw))
        .as_ref()
        .and_then(Object::as_string)
        .and_then(field_name)
        .filter(|title| !title.is_empty())
}

// Keep the walk BEAM-independent; build reason atoms only at its boundary.
#[derive(Debug, PartialEq)]
enum Refused {
    Cycle,
    TooDeep,
    TooLarge,
    Unreadable,
}

// Names, rather than object references, are the common key available to both
// document and editor form APIs — `get_form_fields` builds every wrapper with
// `object_ref: None`.
#[derive(Debug, Default)]
pub struct Resolved {
    // Every name the editor's write can match, signatures included.
    names: HashSet<String>,
    signatures: HashSet<String>,
    buttons: HashSet<String>,
    refs: HashMap<String, ObjectRef>,
    options: HashMap<String, usize>,
    option_lists: Vec<Vec<ChoiceOptionNif>>,
    on_states: HashMap<Owner, Vec<String>>,
    widgets: HashMap<Owner, Vec<Widget>>,
    // The visit that upstream's first row of each inline name pairs with.
    inline_owners: HashMap<String, usize>,
    // One per extracted field, in upstream's order, for reads: a name can repeat.
    rows: Vec<Row>,
    // Later fields of a repeated name, by row.
    repeated: HashMap<usize, Repeated>,
}

#[derive(Debug)]
struct Repeated {
    field: FormField,
    // An ancestor of the first field, which a write to that one sets as well.
    written: bool,
}

#[derive(Debug)]
struct Row {
    signature: bool,
    owner: Option<Owner>,
    options: Option<usize>,
}

// How a field with widgets is laid out, to tell whether a merge changed it.
#[derive(Debug, Eq, Hash, PartialEq)]
pub struct FieldRow {
    pub name: String,
    pub widgets: usize,
    // Of those, the ones on a page.
    pub placed: usize,
}

impl Resolved {
    // `fields` are the ones this was resolved with.
    pub fn placed_rows(&self, fields: &[FormField]) -> Vec<FieldRow> {
        fields
            .iter()
            .enumerate()
            .map(|(row, field)| {
                let widgets = self.row_widgets(row);

                FieldRow {
                    name: field.full_name.clone(),
                    widgets: widgets.len(),
                    placed: widgets.iter().filter(|w| w.page.is_some()).count(),
                }
            })
            .filter(|row| row.widgets > 0)
            .collect()
    }

    pub fn is_signature(&self, name: &str) -> bool {
        self.signatures.contains(name)
    }

    pub fn is_writable(&self, name: &str) -> bool {
        self.names.contains(name) && !self.is_signature(name)
    }

    pub fn is_button(&self, name: &str) -> bool {
        self.buttons.contains(name)
    }

    pub fn options(&self, name: &str) -> Option<&[ChoiceOptionNif]> {
        self.options
            .get(name)
            .map(|id| self.option_lists[*id].as_slice())
    }

    fn owner(&self, name: &str) -> Option<Owner> {
        match (self.refs.get(name), self.inline_owners.get(name)) {
            (Some(obj_ref), _) => Some(Owner::Ref(*obj_ref)),
            (None, Some(id)) => Some(Owner::Inline(*id)),
            (None, None) => None,
        }
    }

    pub fn on_states(&self, name: &str) -> &[String] {
        self.owner(name)
            .and_then(|owner| self.on_states.get(&owner))
            .map_or(&[], Vec::as_slice)
    }

    pub fn object(&self, name: &str) -> Option<ObjectRef> {
        self.refs.get(name).copied()
    }

    pub fn widgets(&self, name: &str) -> &[Widget] {
        self.owner(name)
            .and_then(|owner| self.widgets.get(&owner))
            .map_or(&[], Vec::as_slice)
    }

    // Not by name: a signature field and an ordinary one can share it.
    pub fn is_signature_row(&self, row: usize) -> bool {
        self.rows.get(row).is_none_or(|row| row.signature)
    }

    fn row_owner(&self, row: usize) -> Option<Owner> {
        self.rows.get(row).and_then(|row| row.owner)
    }

    pub fn row_options(&self, row: usize) -> Option<&[ChoiceOptionNif]> {
        self.rows
            .get(row)
            .and_then(|row| row.options)
            .map(|id| self.option_lists[id].as_slice())
    }

    pub fn row_on_states(&self, row: usize) -> &[String] {
        self.row_owner(row)
            .and_then(|owner| self.on_states.get(&owner))
            .map_or(&[], Vec::as_slice)
    }

    pub fn row_widgets(&self, row: usize) -> &[Widget] {
        self.row_owner(row)
            .and_then(|owner| self.widgets.get(&owner))
            .map_or(&[], Vec::as_slice)
    }

    // Upstream answers every row of a name with the value written to the first.
    pub fn own_row(&self, row: usize, wrapper: FormFieldWrapper) -> FormFieldWrapper {
        let Some(Repeated { field, written }) = self.repeated.get(&row) else {
            return wrapper;
        };

        let mut own = FormFieldWrapper::from_read(field.clone(), 0, field.object_ref);
        if *written {
            own.set_value(wrapper.value());
        }

        own
    }
}

// What a write to a button accepts, which is narrower than the states a reader
// sees: one state per immediate kid, and the field's own `/Opt` by position.
#[derive(Debug, Default)]
pub struct ButtonChoices {
    states: Vec<Option<String>>,
    exports: Vec<Option<String>>,
}

impl ButtonChoices {
    pub fn distinct(&self) -> Vec<&str> {
        let mut distinct: Vec<&str> = Vec::new();
        for state in self.states.iter().flatten() {
            if !distinct.contains(&state.as_str()) {
                distinct.push(state);
            }
        }

        distinct
    }

    pub fn takes(&self, requested: &str) -> bool {
        let distinct = self.distinct();
        if distinct.is_empty() || distinct.contains(&requested) {
            return true;
        }

        self.exports
            .iter()
            .position(|export| export.as_deref() == Some(requested))
            .and_then(|index| self.states.get(index))
            .is_some_and(Option::is_some)
    }
}

pub fn button_choices(doc: &PdfDocument, field: ObjectRef) -> ButtonChoices {
    let Ok(field) = doc.load_object(field) else {
        return ButtonChoices::default();
    };
    let Some(dict) = field.as_dict() else {
        return ButtonChoices::default();
    };

    let kids = dict.get("Kids").and_then(|raw| resolve(doc, raw));
    let states = match kids.as_ref().and_then(Object::as_array) {
        Some(kids) => kids
            .iter()
            .map(|kid| {
                // An inline kid counts as a widget with no states.
                kid.as_reference()
                    .and_then(|kid| doc.load_object(kid).ok())
                    .as_ref()
                    .and_then(Object::as_dict)
                    .and_then(|kid| first_state(doc, kid))
            })
            .collect(),
        None => vec![first_state(doc, dict)],
    };
    let exports = dict
        .get("Opt")
        .and_then(|raw| resolve(doc, raw))
        .as_ref()
        .and_then(Object::as_array)
        .into_iter()
        .flatten()
        .map(|entry| match resolve(doc, entry) {
            Some(Object::String(bytes)) => Some(decode_pdf_text_string(&bytes)),
            _ => None,
        })
        .collect();

    ButtonChoices { states, exports }
}

fn first_state(doc: &PdfDocument, widget: &HashMap<String, Object>) -> Option<String> {
    let ap = resolve(doc, widget.get("AP")?)?;
    let ap = ap.as_dict()?;

    // `as_dict` takes an appearance stream's dictionary too, as the write does.
    ["N", "D"].into_iter().find_map(|key| {
        let states = resolve(doc, ap.get(key)?)?;
        let first = states.as_dict()?.keys().filter(|key| *key != "Off").min();

        first.cloned()
    })
}

// Return fields and what the walk adds to them together to avoid repeating
// extraction.
pub fn extract_fields(doc: &PdfDocument) -> NifResult<(Vec<FormField>, Resolved)> {
    let walked = walk(doc, Strictness::Tolerant).map_err(refused_err)?;

    let fields = FormExtractor::extract_fields(doc).map_err(to_nif_err)?;
    let resolved = resolved_of(&fields, walked);

    Ok((fields, resolved))
}

pub fn resolved(doc: &PdfDocument) -> NifResult<Resolved> {
    extract_fields(doc).map(|(_fields, resolved)| resolved)
}

// By name, only the first of a repeated one counts: the editor writes that one.
//
// Takes `Walked` by value so the interned option lists move across rather than
// being cloned per field; nothing reads the walk again afterwards.
fn resolved_of(fields: &[FormField], walked: Walked) -> Resolved {
    let mut resolved = Resolved {
        option_lists: walked.option_lists,
        on_states: walked.on_states,
        widgets: walked.widgets,
        ..Resolved::default()
    };
    let mut inline_slots: HashMap<String, VecDeque<usize>> = HashMap::new();

    for (name, id) in walked.inline_order {
        inline_slots.entry(name).or_default().push_back(id);
    }

    for (row, field) in fields.iter().enumerate() {
        // Consume before deduplication so later rows do not shift visits.
        let inline_slot = match field.object_ref {
            None => inline_slots
                .get_mut(&field.full_name)
                .and_then(VecDeque::pop_front),
            Some(_) => None,
        };

        resolved.rows.push(Row {
            signature: field.field_type == FieldType::Signature,
            owner: field
                .object_ref
                .map(Owner::Ref)
                .or(inline_slot.map(Owner::Inline)),
            options: field
                .object_ref
                .and_then(|obj_ref| walked.options.get(&obj_ref).copied()),
        });

        if !resolved.names.insert(field.full_name.clone()) {
            let first = resolved.refs.get(&field.full_name).copied();
            let written = field.object_ref.is_some_and(|own| {
                successors(first, |child| walked.parents.get(child).copied())
                    .any(|ancestor| ancestor == own)
            });

            resolved.repeated.insert(
                row,
                Repeated {
                    field: field.clone(),
                    written,
                },
            );
            continue;
        }

        if let Some(id) = inline_slot {
            resolved.inline_owners.insert(field.full_name.clone(), id);
        }

        match field.field_type {
            FieldType::Signature => {
                resolved.signatures.insert(field.full_name.clone());
            }
            FieldType::Button => {
                resolved.buttons.insert(field.full_name.clone());
            }
            _ => {}
        }

        if let Some(obj_ref) = field.object_ref {
            resolved.refs.insert(field.full_name.clone(), obj_ref);

            if let Some(options) = walked.options.get(&obj_ref) {
                resolved.options.insert(field.full_name.clone(), *options);
            }
        }
    }

    resolved
}

// Do not let an unreadable object turn into a false "no signatures" result.
pub fn signature_values(doc: &PdfDocument) -> NifResult<Vec<Object>> {
    walk(doc, Strictness::Strict)
        .map(|walked| {
            walked
                .signature_values
                .into_iter()
                .map(|(value, _obj_ref)| value)
                .collect()
        })
        .map_err(refused_err)
}

#[derive(Clone, Copy, Debug)]
pub struct Signing {
    // `None` when the tree cannot be read in full and what could be read holds
    // no signature.
    pub signed: Option<bool>,
    // A signature the writer's own detection misses, or may, so its bytes are
    // not protected there.
    pub overlooked: bool,
    // A signature may lock fields that the writer does not know are locked.
    pub locks_unread: bool,
    // One the writer does see, which makes it append to the signed bytes.
    pub kept: bool,
}

pub fn signing(doc: &PdfDocument) -> Signing {
    let strict = walk(doc, Strictness::Strict);
    let readable = strict.is_ok();
    let walked = strict
        .or_else(|_| walk(doc, Strictness::Partial))
        .unwrap_or_default();
    let hidden = walked.incomplete && holds_byte_range(doc);

    let catalog = doc.catalog().ok();
    let perms = catalog
        .as_ref()
        .and_then(Object::as_dict)
        .and_then(|catalog| catalog.get("Perms"))
        .and_then(|raw| resolve(doc, raw));
    let named = |key: &str| perms.as_ref()?.as_dict()?.get(key);

    // A certification needs no form field. Usage rights alone are not a
    // signature a rewrite has to keep.
    let certified = named("DocMDP").is_some_and(|value| covers_bytes(doc, value));
    let usage_rights = [named("UR3"), named("UR")];

    let mut overlooked = hidden;
    let mut kept = certified;
    let certifies = named("DocMDP").filter(|_| certified);
    let mut locks_unread = hidden
        || certifies.is_some_and(|value| {
            !walked.signature_values.iter().any(|(v, _)| v == value)
                && (walked.incomplete || has_field_lock(doc, value))
        });
    for (position, (value, field)) in walked.signature_values.iter().enumerate() {
        if usage_rights.contains(&Some(value)) || !covers_bytes(doc, value) {
            continue;
        }

        let walked_to = match value.as_reference() {
            Some(value_ref) => walked.writer_refs.contains(&value_ref),
            None => walked.writer_direct.contains(&position),
        };
        let seen = walked_to || named("DocMDP") == Some(value);
        locks_unread |= !walked_to || !reads_locks(doc, value, *field);
        overlooked |= !seen;
        kept |= seen;
    }

    let signed = if certified || !walked.signature_values.is_empty() {
        Some(true)
    } else {
        readable.then_some(false)
    };

    Signing {
        signed,
        overlooked,
        locks_unread,
        kept,
    }
}

// The transforms of a signature dictionary as (method, parameters), unresolved.
fn transforms(doc: &PdfDocument, value: &Object) -> Vec<(Option<Object>, Option<Object>)> {
    let Some(Object::Dictionary(signature)) = resolve(doc, value) else {
        return Vec::new();
    };
    let Some(Object::Array(references)) =
        signature.get("Reference").and_then(|raw| resolve(doc, raw))
    else {
        return Vec::new();
    };

    references
        .iter()
        .filter_map(|raw| match resolve(doc, raw)? {
            Object::Dictionary(dict) => Some((
                dict.get("TransformMethod").cloned(),
                dict.get("TransformParams").cloned(),
            )),
            _ => None,
        })
        .collect()
}

fn has_field_lock(doc: &PdfDocument, value: &Object) -> bool {
    transforms(doc, value).iter().any(|(method, _)| {
        method
            .as_ref()
            .and_then(|method| resolve(doc, method))
            .is_some_and(|method| method.as_name() == Some("FieldMDP"))
    })
}

// The writer reads a lock only where its method and action stand in place.
fn reads_locks(doc: &PdfDocument, value: &Object, field: Option<ObjectRef>) -> bool {
    let readable = |lock: Option<Object>| {
        matches!(
            lock.as_ref()
                .and_then(Object::as_dict)
                .and_then(|lock| lock.get("Action"))
                .and_then(Object::as_name),
            Some("All" | "Include" | "Exclude")
        )
    };

    let transforms_read = transforms(doc, value).into_iter().all(|(method, params)| {
        let method = match method {
            Some(Object::Reference(_)) => return false,
            method => method,
        };

        method.as_ref().and_then(Object::as_name) != Some("FieldMDP")
            || readable(params.and_then(|params| resolve(doc, &params)))
    });
    let field_read = field
        .and_then(|field| doc.load_object(field).ok())
        .as_ref()
        .and_then(Object::as_dict)
        .and_then(|field| field.get("Lock"))
        .is_none_or(|lock| readable(resolve(doc, lock)));

    transforms_read && field_read
}

// A signature's bytes are covered in place, so it is never compressed away.
fn holds_byte_range(doc: &PdfDocument) -> bool {
    doc.source_bytes().map_or(true, |bytes| {
        bytes.windows(10).any(|window| window == b"/ByteRange")
    })
}

// Whether a field written inside another object, or one below it, holds an
// action. A scrub follows references only, so it reaches none of them.
pub fn inline_field_acts(doc: &PdfDocument) -> bool {
    let Ok(Some(fields)) = root_fields(doc, Strictness::Tolerant) else {
        return false;
    };

    let mut stack: Vec<(Object, bool)> = fields.into_iter().map(|field| (field, false)).collect();
    let mut seen = HashSet::new();

    while let Some((field, below)) = stack.pop() {
        let inline = match field.as_reference() {
            Some(field_ref) if !seen.insert((field_ref, below)) => continue,
            Some(_) => below,
            None => true,
        };
        let Some(Object::Dictionary(dict)) = resolve(doc, &field) else {
            continue;
        };

        if inline && (dict.contains_key("AA") || dict.contains_key("A")) {
            return true;
        }
        if let Some(Object::Array(kids)) = dict.get("Kids").and_then(|raw| resolve(doc, raw)) {
            stack.extend(kids.into_iter().map(|kid| (kid, inline)));
        }
    }

    false
}

fn covers_bytes(doc: &PdfDocument, value: &Object) -> bool {
    resolve(doc, value)
        .as_ref()
        .and_then(Object::as_dict)
        .is_some_and(|dict| dict.contains_key("ByteRange"))
}

#[derive(Debug, Default)]
pub struct Signatures {
    // Effective `/V` values paired with their full field names.
    pub values: Vec<(Object, Option<String>)>,
    // Full names of terminal signature fields carrying no signature.
    pub unsigned: Vec<String>,
}

pub fn signatures(doc: &PdfDocument) -> NifResult<Signatures> {
    let walked = walk(doc, Strictness::Strict).map_err(refused_err)?;

    if walked.signature_values.is_empty() && !walked.has_signature_field {
        return Ok(Signatures::default());
    }

    let fields = FormExtractor::extract_fields(doc).map_err(to_nif_err)?;

    let mut names: HashMap<ObjectRef, String> = HashMap::new();
    let mut seen = HashSet::new();
    let mut unsigned = Vec::new();

    for field in &fields {
        // Upstream represents a field with no `/T` as an empty full name.
        let named = !field.full_name.is_empty();

        if let (Some(obj_ref), true) = (field.object_ref, named) {
            names
                .entry(obj_ref)
                .or_insert_with(|| field.full_name.clone());
        }

        // Claim the name before filtering so duplicates match `resolved_of`.
        if !seen.insert(&field.full_name) {
            continue;
        }

        // The walk cannot establish vacancy for an inline, unreferenced field.
        let Some(obj_ref) = field.object_ref else {
            continue;
        };

        let is_signature = field.field_type == FieldType::Signature;

        // A terminal field can inherit a signature from an ancestor, so both
        // structure and signing state determine whether it is vacant.
        let vacant = !walked.grouping.contains(&obj_ref) && !walked.signed.contains(&obj_ref);

        if is_signature && named && vacant {
            unsigned.push(field.full_name.clone());
        }
    }

    let values = walked
        .signature_values
        .into_iter()
        .map(|(value, obj_ref)| {
            let name = obj_ref.and_then(|obj_ref| names.get(&obj_ref).cloned());

            (value, name)
        })
        .collect();

    Ok(Signatures { values, unsigned })
}

fn refused_err(refused: Refused) -> rustler::Error {
    match refused {
        // A cycle is a malformed document; the caps are this binding declining.
        Refused::Cycle => tagged_err(
            atoms::invalid_pdf(),
            "AcroForm field tree contains a /Kids cycle",
        ),
        Refused::TooDeep => tagged_err(
            atoms::unsupported(),
            format!("AcroForm field nesting exceeds the supported depth of {MAX_FIELD_DEPTH}"),
        ),
        Refused::TooLarge => tagged_err(
            atoms::unsupported(),
            format!("AcroForm field tree exceeds the supported size of {MAX_FIELD_NODES} nodes"),
        ),
        Refused::Unreadable => tagged_err(
            atoms::invalid_pdf(),
            "AcroForm field tree contains an unreadable object",
        ),
    }
}

// How deep the writer looks for a signature.
const WRITER_DEPTH: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Strictness {
    Strict,
    Tolerant,
    // Tolerant, and steps over what the other two refuse to walk.
    Partial,
}

// What one walk of the field tree yields, keyed by object reference.
#[derive(Debug, Default, PartialEq)]
struct Walked {
    // Whether a partial walk left part of the tree unread.
    incomplete: bool,
    // Whether any field's effective `/FT` is `/Sig`.
    has_signature_field: bool,
    // Effective `/V` values in the document order `Signature.list/1` reports,
    // each with the field object that carried it.
    signature_values: Vec<(Object, Option<ObjectRef>)>,
    // Those the writer finds too: it reads `/FT` without resolving it, and
    // `/V` only where it stands.
    writer_refs: HashSet<ObjectRef>,
    // The same for direct values, by position in `signature_values`.
    writer_direct: HashSet<usize>,
    // A field and its widget kids commonly share one signature dictionary.
    signature_value_refs: HashSet<ObjectRef>,
    // Field objects with a field kid rather than only widget kids.
    grouping: HashSet<ObjectRef>,
    // Each field object's immediate parent, by the first path to it.
    parents: HashMap<ObjectRef, ObjectRef>,
    // Signature fields carrying a signature, and every ancestor of one.
    signed: HashSet<ObjectRef>,
    // Each field object's effective `/Opt`, as an index into `option_lists`.
    options: HashMap<ObjectRef, usize>,
    // Interned. `Inherited` carries an index rather than the list itself
    // because a choice field may list thousands of options and the node budget
    // would multiply them, exactly as it would a direct `/V`.
    option_lists: Vec<Vec<ChoiceOptionNif>>,
    // Non-`Off` `/AP` `/N` names, owned by the nearest reported field.
    on_states: HashMap<Owner, Vec<String>>,
    // In `/Kids` order, owned the way `on_states` is.
    widgets: HashMap<Owner, Vec<Widget>>,
    // Inline rows in upstream's kids-first order, paired with their visits.
    inline_order: Vec<(String, usize)>,
}

fn walk(doc: &PdfDocument, strictness: Strictness) -> Result<Walked, Refused> {
    let Some(fields) = root_fields(doc, strictness)? else {
        return Ok(Walked::default());
    };

    let mut walker = Walker {
        doc,
        path: Vec::new(),
        walked: Walked::default(),
        budget: MAX_FIELD_NODES,
        strictness,
        option_ids: HashMap::new(),
        state_seen: HashSet::new(),
        widget_seen: HashSet::new(),
        // The signature listing reads no widget, so the strict walk skips it.
        widget_pages: match strictness {
            Strictness::Tolerant => widget_pages(doc),
            Strictness::Strict | Strictness::Partial => HashMap::new(),
        },
        visits: 0,
    };

    for field in &fields {
        walker.node(field, Inherited::default(), 0)?;
    }

    Ok(walker.walked)
}

// Missing `/AcroForm` or `/Fields` means no form; unreadable values follow the
// requested strictness.
fn root_fields(doc: &PdfDocument, strictness: Strictness) -> Result<Option<Vec<Object>>, Refused> {
    let unreadable = || match strictness {
        Strictness::Strict => Err(Refused::Unreadable),
        Strictness::Tolerant | Strictness::Partial => Ok(None),
    };

    let Ok(catalog) = doc.catalog() else {
        return unreadable();
    };
    let Some(catalog) = catalog.as_dict() else {
        return unreadable();
    };

    let Some(raw_acroform) = catalog.get("AcroForm") else {
        return Ok(None);
    };
    let Some(acroform) = resolve(doc, raw_acroform) else {
        return unreadable();
    };
    let Some(acroform) = acroform.as_dict() else {
        return unreadable();
    };

    let Some(raw_fields) = acroform.get("Fields") else {
        return Ok(None);
    };
    let Some(fields) = resolve(doc, raw_fields) else {
        return unreadable();
    };
    let Some(fields) = fields.as_array() else {
        return unreadable();
    };

    Ok(Some(fields.clone()))
}

fn resolve(doc: &PdfDocument, obj: &Object) -> Option<Object> {
    doc.resolve_object(obj).ok()
}

// First `/Annots` membership wins; unreadable pages leave positions unknown.
fn widget_pages(doc: &PdfDocument) -> HashMap<ObjectRef, usize> {
    let mut pages = HashMap::new();

    for index in 0..doc.page_count().unwrap_or_default() {
        let Ok(page) = doc.get_page(index) else {
            continue;
        };
        let Some(annots) = page
            .as_dict()
            .and_then(|dict| dict.get("Annots"))
            .and_then(|raw| resolve(doc, raw))
        else {
            continue;
        };
        let Some(annots) = annots.as_array() else {
            continue;
        };

        for annot_ref in annots.iter().filter_map(Object::as_reference) {
            pages.entry(annot_ref).or_insert(index);
        }
    }

    pages
}

// Reads `/Rect` exactly as the field's own box is read, so a merged field and
// its widget cannot report different boxes.
fn rect_of(doc: &PdfDocument, dict: &HashMap<String, Object>) -> Option<[f64; 4]> {
    let rect = dict.get("Rect").and_then(|raw| resolve(doc, raw))?;
    let corners = rect.as_array()?;

    if corners.len() != 4 {
        return None;
    }

    let mut out = [0.0; 4];

    for (slot, corner) in out.iter_mut().zip(corners) {
        *slot = match corner {
            Object::Integer(i) => *i as f64,
            Object::Real(f) => *f,
            _ => return None,
        };
    }

    Some(out)
}

fn is_widget(dict: &HashMap<String, Object>) -> bool {
    dict.contains_key("Rect") || dict.get("Subtype").and_then(Object::as_name) == Some("Widget")
}

// The ancestors' verdict, which a node declaring neither attribute adopts.
#[derive(Clone, Copy, Debug, Default)]
struct Inherited<'n> {
    signature: bool,
    writer_signature: bool,
    // Carry only references; copying a direct `/V` through the tree could
    // multiply a large signature dictionary by the node budget.
    value: Option<ObjectRef>,
    // An index into `Walked::option_lists`, for the same reason.
    options: Option<usize>,
    // Immediate parent; unlike the attributes above, this is not inherited.
    parent: Option<ObjectRef>,
    // Borrowed from the parent frame to spell inline names as upstream does.
    parent_name: &'n str,
    // The nearest reported ancestor that owns an unreported node's states.
    owner: Option<Owner>,
}

struct Walker<'a> {
    doc: &'a PdfDocument,
    // The references on the path from a root field to the current node — an
    // ancestor stack, not a visited set. A node reached twice by *different*
    // paths is a DAG, which upstream expands rather than looping on; only a
    // back edge is a cycle, and `MAX_FIELD_NODES` is what bounds the former.
    path: Vec<ObjectRef>,
    walked: Walked,
    budget: usize,
    strictness: Strictness,
    // One decode per *declaring* object, however many paths reach it. Keyed by
    // the `/Opt` array when indirect and by the declaring field otherwise, so
    // first-write-wins is correct here where it would not be for a value.
    option_ids: HashMap<ObjectRef, usize>,
    // Membership for `Walked::on_states`, which keeps `/Kids` order in a `Vec`;
    // a `contains` there would make one large radio group quadratic.
    state_seen: HashSet<(Owner, String)>,
    // A widget reached again by another DAG path is still one widget.
    widget_seen: HashSet<(Owner, ObjectRef)>,
    widget_pages: HashMap<ObjectRef, usize>,
    // Counts node visits, which is the identity an inline node has.
    visits: usize,
}

impl Walker<'_> {
    fn resolve_or_refuse(&self, obj: &Object) -> Result<Option<Object>, Refused> {
        match resolve(self.doc, obj) {
            Some(resolved) => Ok(Some(resolved)),
            None => match self.strictness {
                Strictness::Strict => Err(Refused::Unreadable),
                Strictness::Tolerant | Strictness::Partial => Ok(None),
            },
        }
    }

    fn entry(&self, dict: &HashMap<String, Object>, key: &str) -> Result<Option<Object>, Refused> {
        match dict.get(key) {
            Some(raw) => self.resolve_or_refuse(raw),
            None => Ok(None),
        }
    }

    // Reuses the entry already decoded for the same declaring object.
    fn intern_options(
        &mut self,
        raw: &Object,
        owner: Option<ObjectRef>,
    ) -> Result<Option<usize>, Refused> {
        // An `ObjectRef` names one object, which is either the array or the
        // field dictionary, so the two key spaces cannot collide.
        let key = raw.as_reference().or(owner);

        if let Some(id) = key.and_then(|key| self.option_ids.get(&key)) {
            return Ok(Some(*id));
        }

        let Some(resolved) = self.resolve_or_refuse(raw)? else {
            return Ok(None);
        };
        // A non-array `/Opt` is malformed; upstream would drop it too, and this
        // walk does not decide whether a document is readable.
        let Some(entries) = resolved.as_array() else {
            return Ok(None);
        };

        let options = entries
            .iter()
            .filter_map(|entry| self.choice_option(entry))
            .collect();

        self.walked.option_lists.push(options);
        let id = self.walked.option_lists.len() - 1;

        if let Some(key) = key {
            self.option_ids.insert(key, id);
        }

        Ok(Some(id))
    }

    // One `/Opt` entry (Table 231). A malformed entry is skipped rather than
    // failing the array, so the options around it survive.
    fn choice_option(&self, entry: &Object) -> Option<ChoiceOptionNif> {
        match resolve(self.doc, entry)? {
            Object::Array(pair) if pair.len() == 2 => Some(ChoiceOptionNif::Pair((
                self.option_text(&pair[0])?,
                self.option_text(&pair[1])?,
            ))),
            other => Some(ChoiceOptionNif::Export(self.option_text(&other)?)),
        }
    }

    fn option_text(&self, obj: &Object) -> Option<String> {
        match resolve(self.doc, obj)? {
            Object::String(bytes) => Some(decode_pdf_text_string(&bytes)),
            Object::Name(name) => Some(name),
            _ => None,
        }
    }

    // Use tolerant resolution: an unreadable appearance must not make the
    // shared strict walk refuse a signature listing.
    fn appearance_states(&self, dict: &HashMap<String, Object>) -> Vec<String> {
        let Some(Object::Dictionary(ap)) = dict.get("AP").and_then(|raw| resolve(self.doc, raw))
        else {
            return Vec::new();
        };
        // `as_dict()` also accepts a push button's appearance stream.
        let Some(Object::Dictionary(states)) = ap.get("N").and_then(|raw| resolve(self.doc, raw))
        else {
            return Vec::new();
        };

        let mut names: Vec<String> = states.keys().filter(|key| *key != "Off").cloned().collect();
        // `states` is a `HashMap`, so sorting is the only stable order within
        // one widget; `record_on_states` keeps `/Kids` order across widgets.
        names.sort_unstable();

        names
    }

    fn record_widget(&mut self, owner: Owner, obj_ref: Option<ObjectRef>, widget: Widget) {
        if let Some(obj_ref) = obj_ref {
            if !self.widget_seen.insert((owner, obj_ref)) {
                return;
            }
        }

        self.walked.widgets.entry(owner).or_default().push(widget);
    }

    fn record_on_states(&mut self, owner: Owner, names: Vec<String>) {
        if names.is_empty() {
            return;
        }

        let known = self.walked.on_states.entry(owner).or_default();

        // DAG paths and radios in unison must not duplicate a name.
        for name in names {
            if self.state_seen.insert((owner, name.clone())) {
                known.push(name);
            }
        }
    }

    fn node(
        &mut self,
        obj: &Object,
        inherited: Inherited<'_>,
        depth: usize,
    ) -> Result<(), Refused> {
        let partial = self.strictness == Strictness::Partial;
        if partial && (depth >= MAX_FIELD_DEPTH || self.budget == 0) {
            self.walked.incomplete = true;
            return Ok(());
        }
        if depth >= MAX_FIELD_DEPTH {
            return Err(Refused::TooDeep);
        }

        self.budget = self.budget.checked_sub(1).ok_or(Refused::TooLarge)?;

        let obj_ref = obj.as_reference();

        if let Some(obj_ref) = obj_ref {
            if self.path.contains(&obj_ref) {
                if partial {
                    return Ok(());
                }
                return Err(Refused::Cycle);
            }

            self.path.push(obj_ref);
        }

        let result = self.kids(obj, obj_ref, inherited, depth);

        if obj_ref.is_some() {
            self.path.pop();
        }

        result
    }

    // Split from `node` so the ancestor stack is popped on every exit
    // without a `?` in sight having to remember to do it.
    fn kids(
        &mut self,
        obj: &Object,
        obj_ref: Option<ObjectRef>,
        inherited: Inherited<'_>,
        depth: usize,
    ) -> Result<(), Refused> {
        let Some(field) = self.resolve_or_refuse(obj)? else {
            return Ok(());
        };
        // Upstream resolves a dangling reference to null, so strictness must
        // also apply when the resolved field is not a dictionary.
        let Some(dict) = field.as_dict() else {
            return match self.strictness {
                Strictness::Strict => Err(Refused::Unreadable),
                Strictness::Tolerant | Strictness::Partial => Ok(()),
            };
        };

        // An own declaration settles it in both directions: a `/Tx` leaf under a
        // `/Sig` parent is a text field, not an inherited signature. A `/FT`
        // that is not a name is malformed and blocks inheritance rather than
        // falling through to the ancestor.
        let own_type = self.entry(dict, "FT")?;
        // An empty name is not a field type for upstream's emitted-row test.
        let own_typed = own_type
            .as_ref()
            .and_then(Object::as_name)
            .is_some_and(|name| !name.is_empty());
        let signature = match own_type {
            Some(object) => object.as_name() == Some("Sig"),
            None => inherited.signature,
        };
        self.walked.has_signature_field |= signature;
        let writer_signature = match dict.get("FT").and_then(Object::as_name) {
            Some(name) => name == "Sig",
            None => inherited.writer_signature,
        };

        // The one attribute §12.7.3.1 does *not* make inheritable, carried down
        // anyway because generators emit forms relying on it and because this
        // is its only reader — a leaf would otherwise report no options at all.
        let options = match dict.get("Opt") {
            Some(raw) => self.intern_options(raw, obj_ref)?,
            None => inherited.options,
        };

        // `/V` inherits by the same clause as `/FT` (§12.7.3.1), so a
        // leaf typed `/Sig` can take its signature dictionary from an ancestor.
        let own_value = dict.get("V");
        let value = match own_value {
            Some(raw) => Some(raw.clone()),
            None => inherited.value.map(Object::Reference),
        };

        // Resolve and decode `/T` as upstream does when deciding field ownership.
        let title = title_of(self.doc, dict);
        let partial = title.clone().unwrap_or_default();
        let named = !partial.is_empty();

        if let Some(parent) = inherited.parent {
            if named {
                self.walked.grouping.insert(parent);
            }
        }

        if let (Some(obj_ref), Some(parent)) = (obj_ref, inherited.parent) {
            self.walked.parents.entry(obj_ref).or_insert(parent);
        }

        let full_name = full_name_of(inherited.parent_name, &partial);

        // States belong to the nearest node upstream reports as a field.
        let emitted = named || own_typed;
        let id = self.visits;
        self.visits += 1;

        let owner = if emitted {
            Some(obj_ref.map_or(Owner::Inline(id), Owner::Ref))
        } else {
            inherited.owner
        };

        if self.strictness == Strictness::Tolerant {
            if let Some(owner) = owner {
                let names = self.appearance_states(dict);

                if is_widget(dict) {
                    let widget = Widget {
                        page: obj_ref.and_then(|r| self.widget_pages.get(&r).copied()),
                        rect: rect_of(self.doc, dict),
                        on_states: names.clone(),
                        title,
                        appears: matches!(
                            dict.get("AP").and_then(|raw| resolve(self.doc, raw)),
                            Some(Object::Dictionary(ap)) if ap.contains_key("N")
                        ),
                        hidden: matches!(
                            dict.get("F").and_then(|raw| resolve(self.doc, raw)),
                            Some(Object::Integer(flags)) if flags & HIDDEN_FLAGS != 0
                        ),
                    };

                    self.record_widget(owner, obj_ref, widget);
                }

                self.record_on_states(owner, names);
            }
        }

        if let (Some(obj_ref), Some(options)) = (obj_ref, options) {
            self.walked.options.insert(obj_ref, options);
        }

        let writer_reads = own_value.is_some() && writer_signature && depth <= WRITER_DEPTH;
        if let Some(value_ref) = own_value.and_then(Object::as_reference) {
            if writer_reads {
                self.walked.writer_refs.insert(value_ref);
            }
        }

        if signature {
            if let Some(value) = value {
                // A literal null clears the field and must not mark it taken.
                if !matches!(value, Object::Null) {
                    // Mark before dedup: a widget re-reaching the value still
                    // marks itself and its ancestors as signed.
                    self.walked.signed.extend(self.path.iter().copied());
                }

                // Dedup on the reference, so a field and its widget `/Kids`
                // contribute the signature they share exactly once.
                let fresh = match value.as_reference() {
                    Some(value_ref) => self.walked.signature_value_refs.insert(value_ref),
                    None => true,
                };

                if fresh {
                    if writer_reads && value.as_reference().is_none() {
                        let position = self.walked.signature_values.len();
                        self.walked.writer_direct.insert(position);
                    }
                    self.walked.signature_values.push((value, obj_ref));
                }
            }
        }

        let kids = self.entry(dict, "Kids")?;

        if let Some(kids) = kids.as_ref().and_then(Object::as_array) {
            let inherited = Inherited {
                signature,
                writer_signature,
                value: own_value
                    .and_then(|raw| raw.as_reference())
                    .or(inherited.value),
                options,
                parent: obj_ref,
                parent_name: &full_name,
                owner,
            };

            for kid in kids {
                self.node(kid, inherited, depth + 1)?;
            }
        }

        // Upstream pushes a field after its kids; pairing depends on this order.
        if emitted && obj_ref.is_none() {
            self.walked.inline_order.push((full_name, id));
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> PdfDocument {
        let path = format!(
            "{}/../../test/fixtures/{}",
            env!("CARGO_MANIFEST_DIR"),
            name
        );

        PdfDocument::open(path).expect("fixture opens")
    }

    fn resolved_of_fixture(doc: &PdfDocument) -> Resolved {
        let walked = walk(doc, Strictness::Tolerant).expect("a well-formed tree");
        let fields = FormExtractor::extract_fields(doc).expect("fields extract");

        resolved_of(&fields, walked)
    }

    #[test]
    fn resolves_a_signature_typed_only_on_an_ancestor() {
        let resolved = resolved_of_fixture(&fixture("form_signature_edge.pdf"));

        assert!(resolved.is_signature("inherited.leaf"));
        // The parent carries the `/FT` and no value, and is a field of its own
        // in upstream's output, so it is refused too.
        assert!(resolved.is_signature("inherited"));
    }

    #[test]
    fn an_own_field_type_overrides_an_inherited_signature() {
        let resolved = resolved_of_fixture(&fixture("form_signature_edge.pdf"));

        assert!(!resolved.is_signature("inherited.typed"));
    }

    #[test]
    fn only_the_first_field_of_a_name_decides() {
        let resolved = resolved_of_fixture(&fixture("form_signature_edge.pdf"));

        assert!(!resolved.is_signature("shadowed"));
    }

    #[test]
    fn finds_a_signature_typed_on_the_field_itself() {
        let resolved = resolved_of_fixture(&fixture("form_signature.pdf"));

        assert!(resolved.is_signature("signature"));
        assert!(!resolved.is_signature("signer_name"));
    }

    #[test]
    fn a_form_with_no_signature_refuses_nothing() {
        for name in ["form.pdf", "form_hierarchical.pdf"] {
            let doc = fixture(name);
            let resolved = resolved_of_fixture(&doc);
            let fields = FormExtractor::extract_fields(&doc).expect("fields extract");

            assert!(!fields.is_empty(), "{name} has fields");

            for field in &fields {
                assert!(
                    !resolved.is_signature(&field.full_name),
                    "{name}: {field:?}"
                );
            }
        }
    }

    #[test]
    fn upstream_still_reports_named_or_typed_nodes_kids_first() {
        for name in [
            "form_on_states.pdf",
            "form_hierarchical.pdf",
            "form_metadata.pdf",
            "form_signature_edge.pdf",
        ] {
            let doc = fixture(name);
            let fields = FormExtractor::extract_fields(&doc).expect("fields extract");
            let walked = walk(&doc, Strictness::Tolerant).expect("a well-formed tree");

            let upstream: Vec<&str> = fields
                .iter()
                .filter(|field| field.object_ref.is_none())
                .map(|field| field.full_name.as_str())
                .collect();
            let ours: Vec<&str> = walked
                .inline_order
                .iter()
                .map(|(name, _id)| name.as_str())
                .collect();

            assert_eq!(ours, upstream, "{name}");
        }

        let walked = walk(&fixture("form_on_states.pdf"), Strictness::Tolerant).expect("walks");

        assert!(
            !walked.inline_order.is_empty(),
            "the fixture no longer has inline fields"
        );
    }

    #[test]
    fn upstream_still_reads_an_empty_field_type_name_as_no_type() {
        let doc = fixture("form_on_states.pdf");
        let fields = FormExtractor::extract_fields(&doc).expect("fields extract");
        let rows = fields
            .iter()
            .filter(|field| field.full_name == "empty_typed")
            .count();

        assert_eq!(
            rows, 1,
            "upstream now reports a node whose only /FT is the empty name"
        );
    }

    #[test]
    fn upstream_still_decodes_field_names_through_pdfdoc() {
        let doc = fixture("form_on_states.pdf");
        let fields = FormExtractor::extract_fields(&doc).expect("fields extract");
        let names: HashSet<&str> = fields.iter().map(|f| f.full_name.as_str()).collect();

        for raw in [
            b"na\xc3\xafve".as_slice(),
            b"\xFE\xFF\x00n\x00a\x00\xef\x00v\x00e",
        ] {
            let decoded = field_name(raw).expect("decodes");

            assert!(
                names.contains(decoded.as_str()),
                "upstream no longer decodes {raw:?} as {decoded:?}: {names:?}"
            );
        }
    }

    #[test]
    fn a_kid_named_through_an_indirect_t_marks_its_parent_grouping() {
        let walked =
            walk(&fixture("form_on_states.pdf"), Strictness::Tolerant).expect("a well-formed tree");

        assert!(walked.grouping.contains(&ObjectRef::new(16, 0)));
    }

    #[test]
    fn refuses_a_cyclic_kids_chain() {
        assert_eq!(
            walk(&fixture("form_cyclic.pdf"), Strictness::Tolerant),
            Err(Refused::Cycle)
        );
    }

    #[test]
    fn a_document_with_no_form_walks_to_nothing() {
        assert_eq!(
            walk(&fixture("sample.pdf"), Strictness::Tolerant),
            Ok(Walked::default())
        );
    }

    mod limits {
        use super::*;

        fn chain(levels: usize) -> Object {
            (1..levels).fold(leaf(), |kid, _| {
                Object::Dictionary(HashMap::from([(
                    String::from("Kids"),
                    Object::Array(vec![kid]),
                )]))
            })
        }

        fn leaf() -> Object {
            Object::Dictionary(HashMap::new())
        }

        fn bush(levels: usize, width: usize) -> Object {
            (0..levels).fold(leaf(), |kid, _| {
                Object::Dictionary(HashMap::from([(
                    String::from("Kids"),
                    Object::Array(vec![kid; width]),
                )]))
            })
        }

        fn walk_detached(root: &Object, budget: usize) -> Result<(), Refused> {
            walked_detached(root, budget).map(|_walked| ())
        }

        fn walked_detached(root: &Object, budget: usize) -> Result<Walked, Refused> {
            // A `PdfDocument` is needed only to resolve references, and these
            // trees hold none.
            let doc = fixture("sample.pdf");

            let mut walker = Walker {
                doc: &doc,
                path: Vec::new(),
                walked: Walked::default(),
                budget,
                strictness: Strictness::Tolerant,
                option_ids: HashMap::new(),
                state_seen: HashSet::new(),
                widget_seen: HashSet::new(),
                widget_pages: HashMap::new(),
                visits: 0,
            };

            walker.node(root, Inherited::default(), 0)?;

            Ok(walker.walked)
        }

        fn dict(entries: &[(&str, Object)]) -> Object {
            Object::Dictionary(
                entries
                    .iter()
                    .map(|(key, value)| (key.to_string(), value.clone()))
                    .collect(),
            )
        }

        #[test]
        fn a_widget_typed_with_an_empty_name_passes_its_states_to_the_group() {
            let states = dict(&[("Yes", Object::Null), ("Off", Object::Null)]);
            let widget = dict(&[
                ("FT", Object::Name(String::new())),
                ("AP", dict(&[("N", states)])),
            ]);
            let group = dict(&[
                ("T", Object::String(b"g".to_vec())),
                ("FT", Object::Name(String::from("Btn"))),
                ("Kids", Object::Array(vec![widget])),
            ]);

            let walked = walked_detached(&group, MAX_FIELD_NODES).expect("walks");

            assert_eq!(
                walked.on_states.get(&Owner::Inline(0)),
                Some(&vec![String::from("Yes")])
            );
            assert_eq!(walked.inline_order, vec![(String::from("g"), 0)]);
        }

        #[test]
        fn accepts_a_tree_exactly_at_the_depth_cap() {
            assert_eq!(
                walk_detached(&chain(MAX_FIELD_DEPTH), MAX_FIELD_NODES),
                Ok(())
            );
        }

        #[test]
        fn refuses_a_tree_one_level_past_the_depth_cap() {
            assert_eq!(
                walk_detached(&chain(MAX_FIELD_DEPTH + 1), MAX_FIELD_NODES),
                Err(Refused::TooDeep)
            );
        }

        #[test]
        fn refuses_a_tree_that_exhausts_the_node_budget() {
            // 2^12 paths against a budget of 100, well inside the depth cap —
            // the case the depth cap alone would let through.
            assert_eq!(walk_detached(&bush(12, 2), 100), Err(Refused::TooLarge));
        }

        #[test]
        fn counts_one_node_against_the_budget_per_path_that_reaches_it() {
            // A three-level binary bush is 1 + 2 + 4 + 8 = 15 visits.
            assert_eq!(walk_detached(&bush(3, 2), 15), Ok(()));
            assert_eq!(walk_detached(&bush(3, 2), 14), Err(Refused::TooLarge));
        }
    }
}
