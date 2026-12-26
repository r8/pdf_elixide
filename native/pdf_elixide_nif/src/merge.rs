use std::collections::{HashMap, HashSet};

use pdf_oxide::{
    editor::DocumentEditor,
    object::{Object, ObjectRef},
    optional_content::decode_pdf_text_string,
    Error as PdfError, PdfDocument,
};

use crate::{
    form_tree::{extract_fields, FieldRow},
    open_editor::PageError,
    pages::page_refs,
};

// Carried as data so the atom is built at the NIF boundary.
#[derive(Debug)]
pub(crate) enum MergeError {
    Encrypted,
    NoPages,
    Miscount { expected: usize, got: usize },
    // Upstream imports pages one at a time, dropping every reference from one to
    // another, and carries no named destinations.
    LinksToPage { page: usize },
    // A reset, submit, import or hide action of one document would reach the
    // other's fields.
    ActsOnFields,
    // Each imported page brings its own copy of a field that spans several.
    SplitsField { name: String },
    Form(rustler::Error),
    Page(PageError),
    Upstream(PdfError),
}

impl From<PdfError> for MergeError {
    fn from(e: PdfError) -> Self {
        match e {
            PdfError::EncryptedPdf => MergeError::Encrypted,
            e => MergeError::Upstream(e),
        }
    }
}

impl From<PageError> for MergeError {
    fn from(e: PageError) -> Self {
        MergeError::Page(e)
    }
}

#[derive(Default)]
pub(crate) struct Incoming {
    pub(crate) has_pages: bool,
    form: Form,
}

// Read before the editor's lock is taken: it needs nothing of the editor.
pub(crate) fn inspect(bytes: &[u8]) -> Result<Incoming, MergeError> {
    let doc = PdfDocument::from_bytes(bytes.to_vec())?;
    if doc.is_encrypted() && !doc.is_authenticated() {
        return Err(MergeError::Encrypted);
    }

    let count = doc.page_count()?;
    let mut scan = Scan::new(&doc);
    for page in 0..count {
        scan.page(page, true)?;
        if scan.leaves_page {
            return Err(MergeError::LinksToPage { page });
        }
    }

    let form = Form::read(&doc, scan.reach)?;
    if form.rows.iter().any(|row| row.placed > 0) {
        ensure_fields_whole(&form, bytes)?;
    }

    Ok(Incoming {
        has_pages: count > 0,
        form,
    })
}

// A trial merge detects split fields before modifying the editor.
fn ensure_fields_whole(form: &Form, bytes: &[u8]) -> Result<(), MergeError> {
    let mut trial = DocumentEditor::from_bytes(blank_document())?;
    trial.merge_from_bytes(bytes)?;
    let merged = PdfDocument::from_bytes(trial.save_to_bytes()?)?;
    let merged = Form::read(&merged, Reach::default())?;

    let mut counts: HashMap<&FieldRow, i64> = HashMap::new();
    // A widget outside the form becomes a field, which splits none.
    let names: HashSet<&String> = form.names.iter().collect();
    for row in merged.rows.iter().filter(|row| names.contains(&row.name)) {
        *counts.entry(row).or_default() += 1;
    }
    // A field on no page is not brought along.
    for row in form.rows.iter().filter(|row| row.placed > 0) {
        *counts.entry(row).or_default() -= 1;
    }

    match counts
        .iter()
        .filter(|(_, count)| **count != 0)
        .map(|(row, _)| &row.name)
        .min()
    {
        Some(name) => Err(MergeError::SplitsField { name: name.clone() }),
        None => Ok(()),
    }
}

fn blank_document() -> Vec<u8> {
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 10 10] /Resources << >> >>",
    ];
    let mut out = "%PDF-1.7\n".to_string();
    let mut table = "0000000000 65535 f \n".to_string();

    for (index, object) in objects.iter().enumerate() {
        table.push_str(&format!("{:010} 00000 n \n", out.len()));
        out.push_str(&format!("{} 0 obj\n{object}\nendobj\n", index + 1));
    }

    let start = out.len();
    let size = objects.len() + 1;
    out.push_str(&format!(
        "xref\n0 {size}\n{table}trailer\n<< /Size {size} /Root 1 0 R >>\n\
         startxref\n{start}\n%%EOF\n"
    ));

    out.into_bytes()
}

// A document's fields, and which of them its actions reach.
#[derive(Default)]
pub(crate) struct Form {
    names: Vec<String>,
    rows: Vec<FieldRow>,
    reach: Reach,
}

#[derive(Default)]
struct Reach {
    every_field: bool,
    names: HashSet<String>,
}

impl Reach {
    // A name covers the fields below it too.
    fn touches(&self, fields: &[String]) -> bool {
        fields.iter().any(|field| {
            self.every_field
                || self.names.iter().any(|name| {
                    field
                        .strip_prefix(name.as_str())
                        .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
                })
        })
    }
}

impl Form {
    fn read(doc: &PdfDocument, reach: Reach) -> Result<Self, MergeError> {
        let (fields, resolved) = extract_fields(doc).map_err(MergeError::Form)?;

        Ok(Self {
            rows: resolved.placed_rows(&fields),
            names: fields.into_iter().map(|field| field.full_name).collect(),
            reach,
        })
    }

    fn is_empty(&self) -> bool {
        self.names.is_empty() && !self.reach.every_field && self.reach.names.is_empty()
    }
}

impl Incoming {
    // `pages` are the source pages the editor still has.
    pub(crate) fn ensure_forms_stay_apart(
        &self,
        own: &PdfDocument,
        pages: &[usize],
    ) -> Result<(), MergeError> {
        if self.form.is_empty() {
            return Ok(());
        }

        let mut scan = Scan::new(own);
        for &page in pages {
            scan.page(page, false)?;
        }
        scan.catalog()?;
        let own = Form::read(own, scan.reach)?;

        if self.form.reach.touches(&own.names) || own.reach.touches(&self.form.names) {
            return Err(MergeError::ActsOnFields);
        }

        Ok(())
    }
}

const MAX_SCAN_NODES: usize = 10_000_000;

// Entries that lead to other pages' objects, or to nothing an action can be in.
const NOT_FOLLOWED: [&str; 7] = ["P", "Fields", "SD", "AP", "MK", "Resources", "Contents"];

// Stands for a page of a tree the two walks count differently: every link to a
// page then counts as leaving it.
const UNKNOWN_PAGE: ObjectRef = ObjectRef { id: 0, gen: 0 };

// Walks what a page, or the catalog, can run or jump to.
struct Scan<'a> {
    doc: &'a PdfDocument,
    pages: Vec<ObjectRef>,
    page_set: HashSet<ObjectRef>,
    budget: usize,
    reach: Reach,
    leaves_page: bool,
}

impl<'a> Scan<'a> {
    fn new(doc: &'a PdfDocument) -> Self {
        let pages = page_refs(doc);

        Self {
            doc,
            page_set: pages.iter().copied().collect(),
            pages,
            budget: MAX_SCAN_NODES,
            reach: Reach::default(),
            leaves_page: false,
        }
    }

    fn page(&mut self, index: usize, links: bool) -> Result<(), MergeError> {
        let page = self.doc.get_page(index)?;
        let roots = entries(&page, &["Annots", "AA", "PresSteps"]);
        let own = match self.pages.get(index) {
            Some(own) if self.pages.len() == self.doc.page_count()? => *own,
            _ => UNKNOWN_PAGE,
        };

        self.walk(roots, links.then_some(own))
    }

    fn catalog(&mut self) -> Result<(), MergeError> {
        let catalog = self.doc.catalog()?;
        let mut roots = entries(&catalog, &["OpenAction", "AA", "Outlines"]);
        if let Some(form) = entries(&catalog, &["AcroForm"])
            .first()
            .and_then(|form| self.resolve(form))
        {
            roots.extend(entries(&form, &["Fields"]));
        }

        self.walk(roots, None)
    }

    fn resolve(&self, object: &Object) -> Option<Object> {
        self.doc.resolve_object(object).ok()
    }

    fn entry(&self, dict: &HashMap<String, Object>, key: &str) -> Option<Object> {
        self.resolve(dict.get(key)?)
    }

    // `from` is the page whose links are checked. Its widgets' siblings, reached
    // through `/Kids`, belong to other pages.
    fn walk(&mut self, roots: Vec<Object>, from: Option<ObjectRef>) -> Result<(), MergeError> {
        let mut stack = roots;
        let mut seen = HashSet::new();

        while let Some(object) = stack.pop() {
            self.budget = self.budget.checked_sub(1).ok_or_else(|| {
                PdfError::InvalidPdf("page annotations exceed the supported size".to_string())
            })?;

            match object {
                Object::Reference(reference) => {
                    if !self.page_set.contains(&reference) && seen.insert(reference) {
                        stack.extend(self.doc.load_object(reference).ok());
                    }
                }
                Object::Array(items) => stack.extend(items),
                Object::Dictionary(dict) => {
                    self.action(&dict, from);
                    stack.extend(
                        dict.into_iter()
                            .filter(|(key, _)| {
                                !NOT_FOLLOWED.contains(&key.as_str())
                                    && !(from.is_some() && key == "Kids")
                            })
                            .map(|(_, value)| value),
                    );
                }
                _ => {}
            }
        }

        Ok(())
    }

    fn action(&mut self, dict: &HashMap<String, Object>, from: Option<ObjectRef>) {
        let kind = self.entry(dict, "S");
        let kind = kind.as_ref().and_then(Object::as_name);

        if let Some(from) = from {
            let goes_to = (kind == Some("GoTo")).then(|| dict.get("D")).flatten();
            self.leaves_page |= dict
                .get("Dest")
                .into_iter()
                .chain(goes_to)
                .any(|target| self.leaves(target, from));
        }

        match kind {
            Some("ResetForm" | "SubmitForm") => {
                // Set, the first flag makes `/Fields` the ones left out.
                let excludes = matches!(
                    self.entry(dict, "Flags"),
                    Some(Object::Integer(flags)) if flags & 1 != 0
                );
                let fields = self.entry(dict, "Fields");
                match fields.as_ref().and_then(Object::as_array) {
                    Some(fields) if !excludes && !fields.is_empty() => self.names_in(fields),
                    _ => self.reach.every_field = true,
                }
            }
            Some("ImportData") => self.reach.every_field = true,
            Some("Hide") => match self.entry(dict, "T") {
                Some(Object::Array(fields)) => self.names_in(&fields),
                Some(field) => self.names_in(&[field]),
                None => {}
            },
            _ => {}
        }
    }

    // A field given by reference stays that field.
    fn names_in(&mut self, fields: &[Object]) {
        for field in fields {
            if let Some(Object::String(name)) = self.resolve(field) {
                self.reach.names.insert(decode_pdf_text_string(&name));
            }
        }
    }

    fn leaves(&self, target: &Object, from: ObjectRef) -> bool {
        match self.resolve(target) {
            Some(Object::Name(_) | Object::String(_)) => true,
            Some(Object::Array(parts)) => match parts.first() {
                Some(Object::Reference(page)) => {
                    *page != from && (from == UNKNOWN_PAGE || self.page_set.contains(page))
                }
                Some(Object::Integer(_)) => true,
                _ => false,
            },
            _ => false,
        }
    }
}

fn entries(object: &Object, keys: &[&str]) -> Vec<Object> {
    let dict = object.as_dict();

    keys.iter()
        .filter_map(|key| dict?.get(*key).cloned())
        .collect()
}
