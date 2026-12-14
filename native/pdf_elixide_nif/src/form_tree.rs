// Validates AcroForm trees and resolves inherited attributes, options and widgets.

use std::collections::{HashMap, HashSet, VecDeque};

use pdf_oxide::{
    extractors::{
        forms::{FieldType, FormExtractor},
        FormField,
    },
    fonts::font_dict::pdfdoc_encoding_lookup,
    object::{Object, ObjectRef},
    PdfDocument,
};
use rustler::{NifResult, NifUntaggedEnum};

use crate::{
    atoms,
    error::{tagged_err, to_nif_err},
    text_string::decode_pdf_text_string,
};

// One `/Opt` entry (Table 231): a bare export value, or an `[export, display]`
// pair whose second element is what a viewer shows. Untagged so a bare entry
// encodes as a string and a pair as a two-tuple, with no wrapping tag.
#[derive(NifUntaggedEnum, Clone, Debug, PartialEq)]
pub enum ChoiceOptionNif {
    Pair((String, String)),
    Export(String),
}

// Bound the native recursion before handing the tree to the uncapped extractor.
const MAX_FIELD_DEPTH: usize = 256;

// Depth alone does not bound a DAG whose shared subtrees are reached by many paths.
const MAX_FIELD_NODES: usize = 100_000;

// Upstream's `FormExtractor::parse_field_type` is private, so the four names it
// recognizes are transcribed here.
fn field_type_of(name: &str) -> FieldType {
    match name {
        "Btn" => FieldType::Button,
        "Tx" => FieldType::Text,
        "Ch" => FieldType::Choice,
        "Sig" => FieldType::Signature,
        other => FieldType::Unknown(other.to_string()),
    }
}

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
    pub obj_ref: Option<ObjectRef>,
    // Match upstream flattening: direct `/T`, decoded as lossy UTF-8.
    pub title: Option<String>,
    pub generates: bool,
    // Hidden or NoView (Table 165).
    pub hidden: bool,
}

impl Widget {
    pub fn redraws_for(&self, name: &str) -> bool {
        self.generates
            && self
                .title
                .as_deref()
                .is_some_and(|title| title == name || title == leaf(name))
    }
}

// Count page widgets, including orphans: upstream matches those too.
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

            if let Some(Object::String(bytes)) = dict.get("T") {
                *titles
                    .entry(String::from_utf8_lossy(bytes).into_owned())
                    .or_default() += 1;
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

// Table 1: NUL, tab, line feed, form feed, carriage return and space.
fn is_pdf_space(byte: u8) -> bool {
    matches!(byte, 0 | 9 | 10 | 12 | 13 | 32)
}

const HIDDEN_FLAGS: i64 = 2 | 32;

// Match upstream's stricter lookup; resolving entries here would overpromise redraws.
fn generates_text(doc: &PdfDocument, dict: &HashMap<String, Object>) -> bool {
    let is_widget = dict.get("Subtype").and_then(Object::as_name) == Some("Widget");
    let has_rect = matches!(dict.get("Rect"), Some(Object::Array(corners)) if corners.len() == 4);

    if !is_widget || !has_rect {
        return false;
    }

    let mut field_type = dict.get("FT").and_then(Object::as_name).map(String::from);
    let mut parent = dict.get("Parent").and_then(Object::as_reference);
    let mut depth = 0;

    while let (None, Some(parent_ref), true) = (&field_type, parent, depth < 10) {
        depth += 1;

        let Ok(object) = doc.load_object(parent_ref) else {
            break;
        };
        let Some(parent_dict) = object.as_dict() else {
            break;
        };

        field_type = parent_dict
            .get("FT")
            .and_then(Object::as_name)
            .map(String::from);
        parent = parent_dict.get("Parent").and_then(Object::as_reference);
    }

    matches!(field_type.as_deref(), Some("Tx" | "Ch"))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Appearance {
    // No usable `/AP /N`; upstream generates from the stored value.
    Missing,
    Blank,
    // Preserve anything not known to be blank.
    Other,
}

pub fn appearance(doc: &PdfDocument, widget: ObjectRef) -> Appearance {
    let Ok(object) = doc.load_object(widget) else {
        return Appearance::Other;
    };
    let Some(dict) = object.as_dict() else {
        return Appearance::Other;
    };
    let Some(Object::Dictionary(ap)) = dict.get("AP").and_then(|raw| resolve(doc, raw)) else {
        return Appearance::Missing;
    };
    let Some(normal) = ap.get("N").and_then(|raw| resolve(doc, raw)) else {
        return Appearance::Missing;
    };

    if !matches!(normal, Object::Stream { .. }) {
        return Appearance::Other;
    }

    match normal.decode_stream_data() {
        Ok(content) if !shows_text(&content) => Appearance::Blank,
        _ => Appearance::Other,
    }
}

// Ambiguous content must preserve the appearance rather than risk replacing text.
// Not `parse_content_stream`: it returns a partial parse as a success.
fn shows_text(content: &[u8]) -> bool {
    let regular = |byte: u8| !is_pdf_space(byte) && !b"()<>[]{}/%".contains(&byte);
    let run = |from: usize| {
        content[from..]
            .iter()
            .position(|byte| !regular(*byte))
            .map_or(content.len(), |length| from + length)
    };
    let mut at = 0;

    while at < content.len() {
        at = match content[at] {
            b'%' => return true,
            b'(' if content.get(at + 1) == Some(&b')') => at + 2,
            b'(' => return true,
            b'<' if content.get(at + 1) == Some(&b'<') => at + 2,
            b'<' => {
                let Some(length) = content[at + 1..].iter().position(|byte| *byte == b'>') else {
                    return true;
                };
                let digits = &content[at + 1..at + 1 + length];

                if !digits.iter().all(|byte| is_pdf_space(*byte)) {
                    return true;
                }

                at + length + 2
            }
            b'/' => run(at + 1),
            byte if regular(byte) => {
                let end = run(at);

                if matches!(&content[at..end], b"Do" | b"BI") {
                    return true;
                }

                end
            }
            _ => at + 1,
        };
    }

    false
}

// Keep the walk BEAM-independent; build reason atoms only at its boundary.
#[derive(Debug, PartialEq)]
enum Refused {
    Cycle,
    TooDeep,
    TooLarge,
    Unreadable,
}

// Everything the walk decided about one field, as indices into the pools on
// `Walked` where the value is not a plain integer. An attribute the walk
// *rejected* is an absent `Option` on a present entry.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct FieldAttrs {
    field_type: Option<usize>,
    flags: Option<u32>,
    options: Option<usize>,
    max_length: Option<u32>,
    // The raw `/Q`, normalized to an alignment by the caller — an out-of-range
    // value must reach `alignment_nif` rather than being dropped here, so that
    // an own malformed `/Q` still shadows an inherited valid one.
    quadding: Option<u32>,
}

// Names, rather than object references, are the common key available to both
// document and editor form APIs — `get_form_fields` builds every wrapper with
// `object_ref: None`.
#[derive(Debug, Default)]
pub struct Resolved {
    // Every name the editor's write can match, signatures included.
    names: HashSet<String>,
    signatures: HashSet<String>,
    attrs: HashMap<String, (ObjectRef, FieldAttrs)>,
    option_lists: Vec<Vec<ChoiceOptionNif>>,
    field_types: Vec<FieldType>,
    on_states: HashMap<Owner, Vec<String>>,
    widgets: HashMap<Owner, Vec<Widget>>,
    // The visit that upstream's first row of each inline name pairs with.
    inline_owners: HashMap<String, usize>,
    leaves: HashMap<String, usize>,
}

fn leaf(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

impl Resolved {
    pub fn is_signature(&self, name: &str) -> bool {
        self.signatures.contains(name)
    }

    pub fn is_writable(&self, name: &str) -> bool {
        self.names.contains(name) && !self.is_signature(name)
    }

    // Every resolved attribute in one lookup, so the document and editor call
    // sites cannot fall out of step. `None` means the walk never reached this
    // field — an inline field dictionary, which has no object reference to key
    // on — and only then may the caller answer from the source's own reading.
    pub fn attrs(&self, name: &str) -> Option<ResolvedAttrs<'_>> {
        let (_, attrs) = self.attrs.get(name)?;

        Some(ResolvedAttrs {
            field_type: attrs.field_type.map(|id| self.field_types[id].clone()),
            flags: attrs.flags,
            options: attrs.options.map(|id| self.option_lists[id].as_slice()),
            max_length: attrs.max_length,
            quadding: attrs.quadding,
        })
    }

    fn owner(&self, name: &str) -> Option<Owner> {
        match (self.attrs.get(name), self.inline_owners.get(name)) {
            (Some((obj_ref, _)), _) => Some(Owner::Ref(*obj_ref)),
            (None, Some(id)) => Some(Owner::Inline(*id)),
            (None, None) => None,
        }
    }

    pub fn on_states(&self, name: &str) -> &[String] {
        self.owner(name)
            .and_then(|owner| self.on_states.get(&owner))
            .map_or(&[], Vec::as_slice)
    }

    // Upstream's last-segment fallback can overwrite another field's widget.
    pub fn shares_leaf(&self, name: &str) -> bool {
        self.leaves.get(leaf(name)).is_some_and(|count| *count > 1)
    }

    pub fn widgets(&self, name: &str) -> &[Widget] {
        self.owner(name)
            .and_then(|owner| self.widgets.get(&owner))
            .map_or(&[], Vec::as_slice)
    }
}

// What this walk resolves and neither upstream source does: `/FT`, `/Ff`,
// `/MaxLen` and `/Q`, which upstream reads off the own dictionary, and `/Opt`,
// which its forms path never reads.
#[derive(Clone, Debug, Default)]
pub struct ResolvedAttrs<'a> {
    pub field_type: Option<FieldType>,
    pub flags: Option<u32>,
    pub options: Option<&'a [ChoiceOptionNif]>,
    pub max_length: Option<u32>,
    pub quadding: Option<u32>,
}

// Return fields and their resolved attributes together to avoid repeating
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

// Only the first duplicate name matters because the editor writes the first match.
//
// Takes `Walked` by value so the interned option lists move across rather than
// being cloned per field; nothing reads the walk again afterwards.
fn resolved_of(fields: &[FormField], walked: Walked) -> Resolved {
    let mut resolved = Resolved {
        option_lists: walked.option_lists,
        field_types: walked.field_types,
        on_states: walked.on_states,
        widgets: walked.widgets,
        ..Resolved::default()
    };
    let mut inline_slots: HashMap<String, VecDeque<usize>> = HashMap::new();

    for (name, id) in walked.inline_order {
        inline_slots.entry(name).or_default().push_back(id);
    }

    for field in fields {
        // Consume before deduplication so later rows do not shift visits.
        let inline_slot = match field.object_ref {
            None => inline_slots
                .get_mut(&field.full_name)
                .and_then(VecDeque::pop_front),
            Some(_) => None,
        };

        // Count before deduplication so duplicate names still block redraws.
        *resolved
            .leaves
            .entry(leaf(&field.full_name).to_string())
            .or_default() += 1;

        if !resolved.names.insert(field.full_name.clone()) {
            continue;
        }

        if let Some(id) = inline_slot {
            resolved.inline_owners.insert(field.full_name.clone(), id);
        }

        let is_signature = field.field_type == FieldType::Signature
            || field
                .object_ref
                .is_some_and(|obj_ref| walked.signatures.contains(&obj_ref));

        if is_signature {
            resolved.signatures.insert(field.full_name.clone());
        }

        if let Some((obj_ref, attrs)) = field
            .object_ref
            .and_then(|obj_ref| walked.attrs.get(&obj_ref).map(|attrs| (obj_ref, attrs)))
        {
            resolved
                .attrs
                .insert(field.full_name.clone(), (obj_ref, *attrs));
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

#[derive(Debug, Default)]
pub struct Signatures {
    // Effective `/V` values paired with their full field names.
    pub values: Vec<(Object, Option<String>)>,
    // Full names of terminal signature fields carrying no signature.
    pub unsigned: Vec<String>,
}

pub fn signatures(doc: &PdfDocument) -> NifResult<Signatures> {
    let walked = walk(doc, Strictness::Strict).map_err(refused_err)?;

    if walked.signature_values.is_empty() && walked.signatures.is_empty() {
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

        let is_signature =
            field.field_type == FieldType::Signature || walked.signatures.contains(&obj_ref);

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

#[derive(Clone, Copy, Debug, PartialEq)]
enum Strictness {
    Strict,
    Tolerant,
}

// What one walk of the field tree yields, keyed by object reference.
#[derive(Debug, Default, PartialEq)]
struct Walked {
    // Every field object whose *effective* `/FT` is `/Sig`.
    signatures: HashSet<ObjectRef>,
    // Effective `/V` values in the document order `Signature.list/1` reports,
    // each with the field object that carried it.
    signature_values: Vec<(Object, Option<ObjectRef>)>,
    // A field and its widget kids commonly share one signature dictionary.
    signature_value_refs: HashSet<ObjectRef>,
    // Field objects with a field kid rather than only widget kids.
    grouping: HashSet<ObjectRef>,
    // Signature fields carrying a signature, and every ancestor of one.
    signed: HashSet<ObjectRef>,
    // One entry per field object the walk reached, holding its effective
    // attributes. Presence is load-bearing: it is what tells a field the walk
    // rejected a declaration on from one the walk never saw.
    attrs: HashMap<ObjectRef, FieldAttrs>,
    // Interned. `Inherited` carries an index rather than the list itself
    // because a choice field may list thousands of options and the node budget
    // would multiply them, exactly as it would a direct `/V`.
    option_lists: Vec<Vec<ChoiceOptionNif>>,
    // Interned for the same reason, and because it keeps `Inherited` `Copy`
    // where an owned `FieldType::Unknown(String)` would not.
    field_types: Vec<FieldType>,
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
        field_type_ids: HashMap::new(),
        state_seen: HashSet::new(),
        widget_seen: HashSet::new(),
        // The signature listing reads no widget, so the strict walk skips it.
        widget_pages: match strictness {
            Strictness::Tolerant => widget_pages(doc),
            Strictness::Strict => HashMap::new(),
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
        Strictness::Tolerant => Ok(None),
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
// §12.7.3.1 inherits each attribute whole, so `/Ff` is carried down as one
// value rather than merged bit by bit.
#[derive(Clone, Copy, Debug, Default)]
struct Inherited<'n> {
    // An index into `Walked::field_types`, so this stays `Copy`.
    field_type: Option<usize>,
    flags: Option<u32>,
    // Carry only references; copying a direct `/V` through the tree could
    // multiply a large signature dictionary by the node budget.
    value: Option<ObjectRef>,
    // An index into `Walked::option_lists`, for the same reason.
    options: Option<usize>,
    // Plain integers, so these are carried by value and `Inherited` stays `Copy`.
    max_length: Option<u32>,
    quadding: Option<u32>,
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
    // Keyed by the `/FT` name itself: a form declares a handful of distinct
    // types however many fields it has, so there is nothing to key per object.
    field_type_ids: HashMap<String, usize>,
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
                Strictness::Tolerant => Ok(None),
            },
        }
    }

    fn entry(&self, dict: &HashMap<String, Object>, key: &str) -> Result<Option<Object>, Refused> {
        match dict.get(key) {
            Some(raw) => self.resolve_or_refuse(raw),
            None => Ok(None),
        }
    }

    fn intern_field_type(&mut self, name: &str) -> usize {
        if let Some(&id) = self.field_type_ids.get(name) {
            return id;
        }

        self.walked.field_types.push(field_type_of(name));

        let id = self.walked.field_types.len() - 1;

        self.field_type_ids.insert(name.to_string(), id);

        id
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
        if depth >= MAX_FIELD_DEPTH {
            return Err(Refused::TooDeep);
        }

        self.budget = self.budget.checked_sub(1).ok_or(Refused::TooLarge)?;

        let obj_ref = obj.as_reference();

        if let Some(obj_ref) = obj_ref {
            if self.path.contains(&obj_ref) {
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
                Strictness::Tolerant => Ok(()),
            };
        };

        // An own declaration settles it in both directions: a `/Tx` leaf under a
        // `/Sig` parent is a text field, not an inherited signature. A `/FT`
        // that is not a name is malformed and blocks inheritance the way a
        // non-integer `/Ff` does, rather than falling through to the ancestor.
        let own_type = self.entry(dict, "FT")?;
        // An empty name is not a field type for upstream's emitted-row test.
        let own_typed = own_type
            .as_ref()
            .and_then(Object::as_name)
            .is_some_and(|name| !name.is_empty());
        let field_type = match own_type {
            Some(object) => object.as_name().map(|name| self.intern_field_type(name)),
            None => inherited.field_type,
        };

        let signature =
            field_type.is_some_and(|id| self.walked.field_types[id] == FieldType::Signature);

        let flags = match self.entry(dict, "Ff")? {
            Some(Object::Integer(bits)) => u32::try_from(bits).ok(),
            // A non-integer `/Ff` is malformed; upstream drops it too, and this
            // walk does not decide whether a document is readable.
            Some(_) => None,
            None => inherited.flags,
        };

        // `/MaxLen` (Table 229) and `/Q` (Table 222) take `/Ff`'s
        // malformed-is-dropped rule. `/Q` is carried raw: mapping an
        // out-of-range value to "none" here would let it inherit instead.
        let max_length = match self.entry(dict, "MaxLen")? {
            Some(Object::Integer(len)) => u32::try_from(len).ok(),
            Some(_) => None,
            None => inherited.max_length,
        };

        let quadding = match self.entry(dict, "Q")? {
            Some(Object::Integer(q)) => u32::try_from(q).ok(),
            Some(_) => None,
            None => inherited.quadding,
        };

        // The one attribute §12.7.3.1 does *not* make inheritable, carried down
        // anyway because generators emit forms relying on it and because this
        // is its only reader — a leaf would otherwise report no options at all.
        let options = match dict.get("Opt") {
            Some(raw) => self.intern_options(raw, obj_ref)?,
            None => inherited.options,
        };

        // `/V` inherits by the same clause as `/FT` and `/Ff` (§12.7.3.1), so a
        // leaf typed `/Sig` can take its signature dictionary from an ancestor.
        let own_value = dict.get("V");
        let value = match own_value {
            Some(raw) => Some(raw.clone()),
            None => inherited.value.map(Object::Reference),
        };

        // Resolve and decode `/T` as upstream does when deciding field ownership.
        let title = dict.get("T").and_then(|raw| resolve(self.doc, raw));
        let partial = title
            .as_ref()
            .and_then(Object::as_string)
            .and_then(field_name)
            .unwrap_or_default();
        let named = !partial.is_empty();

        if let Some(parent) = inherited.parent {
            if named {
                self.walked.grouping.insert(parent);
            }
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
                        obj_ref,
                        title: match dict.get("T") {
                            Some(Object::String(bytes)) => {
                                Some(String::from_utf8_lossy(bytes).into_owned())
                            }
                            _ => None,
                        },
                        generates: generates_text(self.doc, dict),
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

        if let Some(obj_ref) = obj_ref {
            if signature {
                self.walked.signatures.insert(obj_ref);
            }

            // Written whatever the attributes resolved to: the entry existing is
            // how the caller knows this field was reached at all.
            self.walked.attrs.insert(
                obj_ref,
                FieldAttrs {
                    field_type,
                    flags,
                    options,
                    max_length,
                    quadding,
                },
            );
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
                    self.walked.signature_values.push((value, obj_ref));
                }
            }
        }

        let kids = self.entry(dict, "Kids")?;

        if let Some(kids) = kids.as_ref().and_then(Object::as_array) {
            let inherited = Inherited {
                field_type,
                flags,
                value: own_value
                    .and_then(|raw| raw.as_reference())
                    .or(inherited.value),
                options,
                max_length,
                quadding,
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

    fn field_types_of(fields: &[FormField]) -> HashMap<&str, &FieldType> {
        fields
            .iter()
            .map(|field| (field.full_name.as_str(), &field.field_type))
            .collect()
    }

    fn resolved_of_fixture(doc: &PdfDocument) -> Resolved {
        let walked = walk(doc, Strictness::Tolerant).expect("a well-formed tree");
        let fields = FormExtractor::extract_fields(doc).expect("fields extract");

        resolved_of(&fields, walked)
    }

    #[test]
    fn upstream_still_types_an_inherited_signature_as_unknown() {
        let doc = fixture("form_signature_edge.pdf");
        let fields = FormExtractor::extract_fields(&doc).expect("fields extract");
        let types = field_types_of(&fields);

        assert_eq!(
            types.get("inherited.leaf"),
            Some(&&FieldType::Unknown(String::new())),
            "upstream now reads an inherited /FT: {types:?}"
        );
    }

    // After the walk resolves them, nothing caller-visible separates an
    // inherited `/Ff` from an own one, so only this can notice upstream
    // starting to walk the parent chain itself.
    #[test]
    fn upstream_still_reads_field_flags_off_the_own_dictionary() {
        let doc = fixture("form_flags.pdf");
        let fields = FormExtractor::extract_fields(&doc).expect("fields extract");

        let inherited = fields
            .iter()
            .find(|field| field.full_name == "group.a")
            .expect("the fixture's inheriting leaf");

        assert_eq!(
            inherited.flags, None,
            "upstream now inherits /Ff: {inherited:?}"
        );
    }

    #[test]
    fn carries_field_flags_down_to_a_kid_declaring_none() {
        let resolved = resolved_of_fixture(&fixture("form_flags.pdf"));

        assert_eq!(
            resolved.attrs("group.a").and_then(|a| a.flags),
            Some(0x8000)
        );
    }

    #[test]
    fn an_own_field_flags_overrides_an_inherited_one() {
        let resolved = resolved_of_fixture(&fixture("form_flags.pdf"));

        assert_eq!(
            resolved.attrs("group.b").and_then(|a| a.flags),
            Some(0x10000)
        );
    }

    // The whole fallback rule in one assertion: a name the walk never reached
    // resolves to nothing at all, which is the only thing `field_nif` may
    // answer from the source's own reading.
    #[test]
    fn a_field_the_walk_did_not_reach_resolves_nothing() {
        let resolved = resolved_of_fixture(&fixture("sample.pdf"));

        assert!(resolved.attrs("absent").is_none());
    }

    // The other side of it: the walk reached this field and *rejected* its
    // declaration, so the attribute is absent on a present entry and must not
    // fall back to upstream's `4294967295`.
    #[test]
    fn a_rejected_declaration_resolves_to_a_reached_field_with_no_value() {
        let resolved = resolved_of_fixture(&fixture("form_metadata.pdf"));
        let attrs = resolved.attrs("broken").expect("the walk reached it");

        assert_eq!((attrs.max_length, attrs.flags), (None, None));
    }

    #[test]
    fn upstream_still_reads_max_length_and_quadding_off_the_own_dictionary() {
        let doc = fixture("form_metadata.pdf");
        let fields = FormExtractor::extract_fields(&doc).expect("fields extract");

        let inherited = fields
            .iter()
            .find(|field| field.full_name == "limits.a")
            .expect("the fixture's inheriting leaf");

        assert_eq!(
            (inherited.max_length, inherited.alignment),
            (None, None),
            "upstream now inherits /MaxLen or /Q; delete the resolution, not \
             this assertion: {inherited:?}"
        );
    }

    // Why the walk is authoritative over every field it reached: upstream casts
    // `/MaxLen` and `/Ff` with a wrapping `i as u32`, so a `-1` comes back as a
    // length cap and as every flag bit set.
    #[test]
    fn upstream_still_wraps_a_negative_max_length_and_field_flags() {
        let doc = fixture("form_metadata.pdf");
        let fields = FormExtractor::extract_fields(&doc).expect("fields extract");

        let broken = fields
            .iter()
            .find(|field| field.full_name == "broken")
            .expect("the fixture's malformed field");

        assert_eq!(
            (broken.max_length, broken.flags),
            (Some(u32::MAX), Some(u32::MAX)),
            "upstream now range-checks /MaxLen or /Ff; delete the walk-wins \
             rule, not this assertion: {broken:?}"
        );
    }

    #[test]
    fn carries_max_length_and_quadding_down_to_a_kid_declaring_none() {
        let resolved = resolved_of_fixture(&fixture("form_metadata.pdf"));
        let attrs = resolved.attrs("limits.a").expect("the walk reached it");

        assert_eq!((attrs.max_length, attrs.quadding), (Some(12), Some(1)));
    }

    #[test]
    fn an_own_max_length_and_quadding_override_inherited_ones() {
        let resolved = resolved_of_fixture(&fixture("form_metadata.pdf"));
        let attrs = resolved.attrs("limits.b").expect("the walk reached it");

        assert_eq!((attrs.max_length, attrs.quadding), (Some(3), Some(2)));
    }

    // A declared zero must survive as a zero rather than reading as an absence.
    #[test]
    fn a_declared_zero_max_length_resolves_as_zero() {
        let resolved = resolved_of_fixture(&fixture("form_metadata.pdf"));

        assert_eq!(resolved.attrs("amount").and_then(|a| a.max_length), Some(0));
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

    // The four names upstream's private `parse_field_type` recognizes, which
    // `field_type_of` transcribes.
    #[test]
    fn upstream_still_maps_the_field_type_names() {
        let doc = fixture("form_metadata.pdf");
        let fields = FormExtractor::extract_fields(&doc).expect("fields extract");
        let types = field_types_of(&fields);

        for (name, declared) in [
            ("full_name", "Tx"),
            ("subscribe", "Btn"),
            ("country", "Ch"),
            ("legacy", "Barcode"),
        ] {
            assert_eq!(
                types.get(name),
                Some(&&field_type_of(declared)),
                "upstream no longer types /FT /{declared} as this walk does: {types:?}"
            );
        }

        let doc = fixture("form_signature.pdf");
        let fields = FormExtractor::extract_fields(&doc).expect("fields extract");

        assert_eq!(
            field_types_of(&fields).get("signature"),
            Some(&&field_type_of("Sig"))
        );
    }

    #[test]
    fn carries_the_field_type_down_to_a_kid_declaring_none() {
        let resolved = resolved_of_fixture(&fixture("form_metadata.pdf"));
        let attrs = resolved.attrs("typed.text").expect("the walk reached it");

        assert_eq!(attrs.field_type, Some(FieldType::Text));
    }

    #[test]
    fn an_own_field_type_overrides_an_inherited_one() {
        let resolved = resolved_of_fixture(&fixture("form_signature_edge.pdf"));
        let attrs = resolved
            .attrs("inherited.typed")
            .expect("the walk reached it");

        assert_eq!(attrs.field_type, Some(FieldType::Text));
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
                field_type_ids: HashMap::new(),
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

    #[test]
    fn an_appearance_shows_no_text_only_when_nothing_could_carry_any() {
        for blank in [
            &b""[..],
            b"q Q",
            b"/Tx BMC\nEMC\n",
            b"/Tx <</MCID 0>> BDC q 1 1 0.8 rg 0 0 10 10 re f Q EMC",
            b"/Tx BMC BT /Helv 10 Tf () Tj ET EMC",
            b"BT <> Tj < > Tj [() <>] TJ ET",
            b"q /Do gs /BI gs Q",
            b"q\0Q <\0> Tj",
        ] {
            assert!(!shows_text(blank), "{:?}", String::from_utf8_lossy(blank));
        }

        for shown in [
            &b"BT (Kept) Tj ET"[..],
            b"BT <4B657074> Tj ET",
            b"BT [(Ke) 20 (pt)] TJ ET",
            b"BT (Visual) %comment\n Tj ET",
            b"q % note\n Q",
            b"q /Fm0 Do Q",
            b"q/Fm0 Do\nQ",
            b"BT ( ) Tj ET",
            b"BT (\\051) Tj ET",
            b"BT <20> Tj ET",
            b"BT <4B",
            b"BT (",
            b"q BI /W 1 /H 1 ID x EI Q",
            b"q /Fm0 Do\0Q",
            b"q /Fm0\0Do Q",
        ] {
            assert!(shows_text(shown), "{:?}", String::from_utf8_lossy(shown));
        }
    }

    #[test]
    fn a_widget_redraws_for_its_own_title_alone() {
        let widget = |title: Option<&str>| Widget {
            title: title.map(String::from),
            generates: true,
            ..Widget::default()
        };

        assert!(widget(Some("city")).redraws_for("city"));
        assert!(widget(Some("city")).redraws_for("party.city"));
        assert!(widget(Some("party.city")).redraws_for("party.city"));
        assert!(!widget(Some("party")).redraws_for("party.city"));
        assert!(!widget(Some("\u{FFFD}\u{FFFD}\0b")).redraws_for("b"));
        assert!(!widget(None).redraws_for("city"));

        let ungenerated = Widget {
            generates: false,
            ..widget(Some("city"))
        };
        assert!(!ungenerated.redraws_for("city"));
    }

    #[test]
    fn a_set_value_claims_every_widget_titled_with_the_name_or_its_last_segment() {
        let titles = HashMap::from([
            (String::from("city"), 2),
            (String::from("party.city"), 1),
            (String::from("buyer"), 1),
        ]);

        assert_eq!(claimed_by(&titles, "buyer"), 1);
        assert_eq!(claimed_by(&titles, "city"), 2);
        assert_eq!(claimed_by(&titles, "party.city"), 3);
        assert_eq!(claimed_by(&titles, "absent"), 0);
    }
}
