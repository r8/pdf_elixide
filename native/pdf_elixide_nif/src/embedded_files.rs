// File attachments — the catalog's `/Names /EmbeddedFiles` name tree, read
// locally and written through upstream's editor.

use pdf_oxide::{
    object::{encode_pdf_text_string, Object, ObjectRef},
    optional_content::decode_pdf_text_string,
    writer::{AFRelationship, EmbeddedFile},
    PdfDocument,
};
use rustler::{Env, NifMap, NifResult, NifUnitEnum, ResourceArc, Term};

use crate::{
    atoms,
    binary::binary_term,
    error::{tagged_err, to_nif_err},
    resource::DocumentResource,
};

// PDF 2.0 associated-file relationships (ISO 32000-2 table 43).
#[derive(NifUnitEnum, Debug, Clone, Copy, PartialEq)]
pub enum RelationshipNif {
    Source,
    Data,
    Alternative,
    Supplement,
    EncryptedPayload,
    FormData,
    Schema,
    Unspecified,
}

impl From<RelationshipNif> for AFRelationship {
    fn from(r: RelationshipNif) -> Self {
        match r {
            RelationshipNif::Source => AFRelationship::Source,
            RelationshipNif::Data => AFRelationship::Data,
            RelationshipNif::Alternative => AFRelationship::Alternative,
            RelationshipNif::Supplement => AFRelationship::Supplement,
            RelationshipNif::EncryptedPayload => AFRelationship::EncryptedPayload,
            RelationshipNif::FormData => AFRelationship::FormData,
            RelationshipNif::Schema => AFRelationship::Schema,
            RelationshipNif::Unspecified => AFRelationship::Unspecified,
        }
    }
}

fn relationship_to_nif(relationship: AFRelationship) -> RelationshipNif {
    match relationship {
        AFRelationship::Source => RelationshipNif::Source,
        AFRelationship::Data => RelationshipNif::Data,
        AFRelationship::Alternative => RelationshipNif::Alternative,
        AFRelationship::Supplement => RelationshipNif::Supplement,
        AFRelationship::EncryptedPayload => RelationshipNif::EncryptedPayload,
        AFRelationship::FormData => RelationshipNif::FormData,
        AFRelationship::Schema => RelationshipNif::Schema,
        AFRelationship::Unspecified => RelationshipNif::Unspecified,
    }
}

fn relationship_from_name(name: &str) -> Option<RelationshipNif> {
    match name {
        "Source" => Some(RelationshipNif::Source),
        "Data" => Some(RelationshipNif::Data),
        "Alternative" => Some(RelationshipNif::Alternative),
        "Supplement" => Some(RelationshipNif::Supplement),
        "EncryptedPayload" => Some(RelationshipNif::EncryptedPayload),
        "FormData" => Some(RelationshipNif::FormData),
        "Schema" => Some(RelationshipNif::Schema),
        "Unspecified" => Some(RelationshipNif::Unspecified),
        _ => None,
    }
}

// The plain upstream constructor cannot carry the optional fields.
pub fn embedded_file(
    name: String,
    data: Vec<u8>,
    description: Option<String>,
    relationship: Option<RelationshipNif>,
) -> EmbeddedFile {
    let mut file = EmbeddedFile::new(name, data);
    file.description = description;
    file.af_relationship = relationship.map(AFRelationship::from);

    file
}

// The writer rebuilds the name tree from what it can read, dropping the other
// files, and replaces by stored key, which need not match the name shown.
pub fn ensure_name_is_attachable(doc: &PdfDocument, name: &str) -> NifResult<()> {
    let key = encode_pdf_text_string(name);
    let tree = file_specs(doc)?;

    if !tree.rebuildable {
        return Err(tagged_err(
            atoms::unsupported(),
            "The document stores its list of attachments in a way that adding one would \
             drop the others. Nothing has been attached.",
        ));
    }

    let associated = associated_files(doc);

    for spec in tree.specs {
        let same_key = spec.key.as_deref() == Some(key.as_slice());

        if spec.name == name && !same_key {
            return Err(tagged_err(
                atoms::unsupported(),
                format!(
                    "The attachment {name:?} is stored in a way that attaching a file \
                     of the same name would not replace, leaving both in the document. \
                     Attach it under another name."
                ),
            ));
        }
        if spec.name != name && same_key {
            return Err(would_replace_err(name, &spec.name));
        }
        if same_key && associated.contains(&spec.entry) {
            return Err(still_associated_err(name));
        }
    }

    Ok(())
}

// Distinct names can encode to the same key.
pub fn ensure_key_is_free(pending: &[EmbeddedFile], name: &str) -> NifResult<()> {
    let key = encode_pdf_text_string(name);

    match pending
        .iter()
        .find(|file| file.name != name && encode_pdf_text_string(&file.name) == key)
    {
        Some(file) => Err(would_replace_err(name, &file.name)),
        None => Ok(()),
    }
}

fn would_replace_err(name: &str, shown: &str) -> rustler::Error {
    tagged_err(
        atoms::unsupported(),
        format!(
            "Attaching {name:?} would replace the attachment shown as {shown:?}. \
             Attach it under another name."
        ),
    )
}

// The writer adds to the catalog's /AF without taking the replaced file out.
pub fn still_associated_err(name: &str) -> rustler::Error {
    tagged_err(
        atoms::unsupported(),
        format!(
            "The attachment {name:?} is associated with the document through its \
             relationship, so attaching a file of the same name would leave the old one \
             in the document. Attach it under another name."
        ),
    )
}

fn associated_files(doc: &PdfDocument) -> Vec<Object> {
    doc.catalog()
        .ok()
        .as_ref()
        .and_then(Object::as_dict)
        .and_then(|catalog| catalog.get("AF"))
        .and_then(|raw| doc.resolve_object(raw).ok())
        .and_then(|files| files.as_array().cloned())
        .unwrap_or_default()
}

// A file and its name-tree key, which need not be the encoding of its name.
pub type KeyedFile<'a> = (Vec<u8>, EmbeddedFileNif<'a>);

// As a write does: a pending file replaces by key, and the result is sorted by it.
pub fn with_pending<'a>(
    env: Env<'a>,
    mut files: Vec<KeyedFile<'a>>,
    pending: &[EmbeddedFile],
) -> NifResult<Vec<KeyedFile<'a>>> {
    if pending.is_empty() {
        return Ok(files);
    }

    for file in pending {
        let key = encode_pdf_text_string(&file.name);
        files.retain(|(kept, _)| *kept != key);
        files.push((key, pending_to_nif(env, file)?));
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));

    Ok(files)
}

pub fn without_keys(files: Vec<KeyedFile<'_>>) -> Vec<EmbeddedFileNif<'_>> {
    files.into_iter().map(|(_, file)| file).collect()
}

// Refuse rather than silently truncate excessively deep trees.
const MAX_NAME_TREE_DEPTH: u8 = 32;

// A depth cap alone does not bound repeated expansion of a shared child.
const MAX_NAME_TREE_NODES: usize = 100_000;

// Keep the walk BEAM-independent; build the reason atom outside.
#[derive(Debug)]
enum Refused {
    Cycle,
    TooDeep,
    TooLarge,
}

fn refused_err(refused: Refused) -> rustler::Error {
    match refused {
        // Same split as `form_tree::refused_err`.
        Refused::Cycle => tagged_err(
            atoms::invalid_pdf(),
            "Embedded-file name tree contains a /Kids cycle",
        ),
        Refused::TooDeep => tagged_err(
            atoms::unsupported(),
            format!(
                "Embedded-file name tree nesting exceeds the supported depth of \
                 {MAX_NAME_TREE_DEPTH}"
            ),
        ),
        Refused::TooLarge => tagged_err(
            atoms::unsupported(),
            format!(
                "Embedded-file name tree exceeds the supported size of \
                 {MAX_NAME_TREE_NODES} nodes"
            ),
        ),
    }
}

// One attachment's metadata, in the order upstream's own walk yields it.
struct FileSpec {
    // The name tree's own key, which may differ from `name`.
    key: Option<Vec<u8>>,
    // As the tree holds it, usually a reference.
    entry: Object,
    name: String,
    description: Option<String>,
    mime_type: Option<String>,
    relationship: Option<RelationshipNif>,
    size: Option<i64>,
    checksum: Option<Vec<u8>>,
    creation_date: Option<String>,
    modification_date: Option<String>,
}

#[derive(NifMap)]
pub struct EmbeddedFileNif<'a> {
    name: String,
    data: Term<'a>,
    description: Option<String>,
    mime_type: Option<String>,
    relationship: Option<RelationshipNif>,
    size: Option<i64>,
    checksum: Option<Term<'a>>,
    creation_date: Option<String>,
    modification_date: Option<String>,
}

fn text(doc: &PdfDocument, value: Option<&Object>) -> Option<String> {
    let resolved = doc.resolve_object(value?).ok()?;

    resolved.as_string().map(decode_pdf_text_string)
}

// The byte sibling of `text`: `as_string` borrows the resolved object, so the
// copy has to happen before it is dropped.
fn bytes(doc: &PdfDocument, value: Option<&Object>) -> Option<Vec<u8>> {
    let resolved = doc.resolve_object(value?).ok()?;

    resolved.as_string().map(<[u8]>::to_vec)
}

struct Walker<'a> {
    doc: &'a PdfDocument,
    // Track ancestors so valid DAG reuse remains possible; the budget bounds
    // repeated expansion.
    path: Vec<ObjectRef>,
    budget: usize,
    // Cleared by a shape the writer skips when it rebuilds the tree.
    rebuildable: bool,
    out: Vec<FileSpec>,
}

struct FileSpecs {
    specs: Vec<FileSpec>,
    rebuildable: bool,
}

impl Walker<'_> {
    // Preserve the decoder's leaf-before-children order for positional pairing.
    fn node(&mut self, node: &Object, depth: u8) -> Result<(), Refused> {
        if depth > MAX_NAME_TREE_DEPTH {
            return Err(Refused::TooDeep);
        }
        self.budget = self.budget.checked_sub(1).ok_or(Refused::TooLarge)?;

        let node_ref = node.as_reference();
        if let Some(node_ref) = node_ref {
            if self.path.contains(&node_ref) {
                return Err(Refused::Cycle);
            }

            self.path.push(node_ref);
        }

        let walked = self.walk(node, depth);

        if node_ref.is_some() {
            self.path.pop();
        }

        walked
    }

    fn walk(&mut self, node: &Object, depth: u8) -> Result<(), Refused> {
        let Ok(node) = self.doc.resolve_object(node) else {
            return Ok(());
        };
        let Some(dict) = node.as_dict() else {
            return Ok(());
        };

        for key in ["Names", "Kids"] {
            self.rebuildable &= !matches!(dict.get(key), Some(Object::Reference(_)));
        }

        if let Some(names) = dict
            .get("Names")
            .and_then(|n| self.doc.resolve_object(n).ok())
        {
            if let Some(array) = names.as_array() {
                for [key, entry] in array.as_chunks::<2>().0 {
                    // A filespec costs as much to read as an interior node, so
                    // the budget has to cover the leaves too.
                    self.budget = self.budget.checked_sub(1).ok_or(Refused::TooLarge)?;
                    self.rebuildable &= matches!(key, Object::String(_));

                    let Ok(spec) = self.doc.resolve_object(entry) else {
                        continue;
                    };
                    if let Some(spec) = file_spec(self.doc, &spec) {
                        self.out.push(FileSpec {
                            key: key.as_string().map(<[u8]>::to_vec),
                            entry: entry.clone(),
                            ..spec
                        });
                    }
                }
            }
        }

        if let Some(kids) = dict
            .get("Kids")
            .and_then(|k| self.doc.resolve_object(k).ok())
        {
            if let Some(array) = kids.as_array() {
                for kid in array {
                    self.node(kid, depth + 1)?;
                }
            }
        }

        Ok(())
    }
}

// Match the decoder's skipped filespecs so metadata and bytes stay aligned.
fn file_spec(doc: &PdfDocument, spec: &Object) -> Option<FileSpec> {
    let dict = spec.as_dict()?;

    // Prefer the Unicode name, falling back when it is unreadable.
    let name = text(doc, dict.get("UF"))
        .or_else(|| text(doc, dict.get("F")))
        .unwrap_or_else(|| "attachment".to_string());

    let ef = doc.resolve_object(dict.get("EF")?).ok()?;
    let ef = ef.as_dict()?;
    let stream_ref: ObjectRef = ef
        .get("F")
        .or_else(|| ef.get("UF"))
        .and_then(|r| r.as_reference())?;
    let stream = doc.load_object(stream_ref).ok()?;

    // `/Subtype` and `/Params` sit on the embedded-file stream, not the filespec.
    let stream_dict = stream.as_dict();
    let mime_type = stream_dict
        .and_then(|d| d.get("Subtype"))
        .and_then(|s| doc.resolve_object(s).ok())
        .and_then(|s| s.as_name().map(str::to_string));
    let params = stream_dict
        .and_then(|d| d.get("Params"))
        .and_then(|p| doc.resolve_object(p).ok());
    let params = params.as_ref().and_then(|p| p.as_dict());

    Some(FileSpec {
        key: None,
        entry: Object::Null,
        name,
        description: text(doc, dict.get("Desc")),
        mime_type,
        relationship: dict
            .get("AFRelationship")
            .and_then(|r| doc.resolve_object(r).ok())
            .and_then(|r| r.as_name().and_then(relationship_from_name)),
        // A negative declared size is malformed, and `non_neg_integer()` is what
        // the struct promises, so report it as absent rather than as a value.
        size: params
            .and_then(|p| p.get("Size"))
            .and_then(|s| doc.resolve_object(s).ok())
            .and_then(|s| s.as_integer())
            .filter(|size| *size >= 0),
        checksum: params.and_then(|p| bytes(doc, p.get("CheckSum"))),
        creation_date: params.and_then(|p| text(doc, p.get("CreationDate"))),
        modification_date: params.and_then(|p| text(doc, p.get("ModDate"))),
    })
}

// Writer-generated metadata is absent until the attachment is serialized.
fn pending_to_nif<'a>(env: Env<'a>, file: &EmbeddedFile) -> NifResult<EmbeddedFileNif<'a>> {
    Ok(EmbeddedFileNif {
        name: file.name.clone(),
        data: binary_term(env, &file.data, "embedded file")?,
        description: file.description.clone(),
        mime_type: file.mime_type.clone(),
        relationship: file.af_relationship.map(relationship_to_nif),
        size: None,
        checksum: None,
        creation_date: None,
        modification_date: None,
    })
}

fn file_specs(doc: &PdfDocument) -> NifResult<FileSpecs> {
    let catalog = doc.catalog().map_err(to_nif_err)?;
    let root = catalog
        .as_dict()
        .and_then(|dict| dict.get("Names"))
        .and_then(|names| doc.resolve_object(names).ok())
        .and_then(|names| {
            names
                .as_dict()
                .and_then(|d| d.get("EmbeddedFiles"))
                .cloned()
        });

    let mut walker = Walker {
        doc,
        path: Vec::new(),
        budget: MAX_NAME_TREE_NODES,
        rebuildable: true,
        out: Vec::new(),
    };
    if let Some(root) = root {
        // Enforce the bounds before calling the unbounded decoder walk.
        walker.node(&root, 0).map_err(refused_err)?;
    }

    Ok(FileSpecs {
        specs: walker.out,
        rebuildable: walker.rebuildable,
    })
}

pub fn read_embedded_files<'a>(env: Env<'a>, doc: &PdfDocument) -> NifResult<Vec<KeyedFile<'a>>> {
    let specs = file_specs(doc)?.specs;

    // Stream decoding is private upstream, so metadata and bytes need two walks.
    let decoded = doc.extract_embedded_files().map_err(to_nif_err)?;
    if decoded.len() != specs.len() {
        // A skipped decode cannot be paired safely with positional metadata.
        return Err(tagged_err(
            atoms::invalid_pdf(),
            format!(
                "Document declares {} embedded files but {} could be decoded",
                specs.len(),
                decoded.len()
            ),
        ));
    }

    specs
        .into_iter()
        .zip(decoded)
        .map(|(spec, (_name, data))| {
            let file = EmbeddedFileNif {
                name: spec.name,
                data: binary_term(env, &data, "embedded file")?,
                description: spec.description,
                mime_type: spec.mime_type,
                relationship: spec.relationship,
                size: spec.size,
                checksum: spec
                    .checksum
                    .map(|bytes| binary_term(env, &bytes, "embedded file checksum"))
                    .transpose()?,
                creation_date: spec.creation_date,
                modification_date: spec.modification_date,
            };

            Ok((spec.key.unwrap_or_default(), file))
        })
        .collect()
}

#[rustler::nif(schedule = "DirtyCpu")]
fn document_embedded_files<'a>(
    env: Env<'a>,
    resource: ResourceArc<DocumentResource>,
) -> NifResult<Vec<EmbeddedFileNif<'a>>> {
    resource
        .doc
        .with_read(|doc| Ok(without_keys(read_embedded_files(env, doc)?)))
}
