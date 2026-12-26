// Page lookups shared by the document, the editor and the renderer.

use std::{
    collections::{HashMap, HashSet},
    ops::ControlFlow,
};

use pdf_oxide::{
    error::{Error, Result},
    object::{Object, ObjectRef},
    PdfDocument,
};
use rustler::NifResult;

use crate::{
    atoms,
    error::{tagged_err, to_nif_err},
};

// Upstream reports a bad index as a generic `InvalidPdf`; this gives
// `:out_of_range`.
pub(crate) fn ensure_page_in_range(doc: &PdfDocument, page_index: usize) -> NifResult<()> {
    let count = doc.page_count().map_err(to_nif_err)?;
    if page_index >= count {
        return Err(tagged_err(
            atoms::out_of_range(),
            format!("Page index {page_index} out of range (document has {count} pages)"),
        ));
    }
    Ok(())
}

// Read the merged page dictionary and resolve the box and its elements so
// inherited and indirect spellings behave like `/MediaBox`; `null` is absent.
pub(crate) fn read_crop_box(doc: &PdfDocument, page_index: usize) -> Result<Option<[f32; 4]>> {
    let page = doc.get_page(page_index)?;
    let dict = page
        .as_dict()
        .ok_or_else(|| Error::InvalidPdf("Page is not a dictionary".to_string()))?;

    let Some(raw) = dict.get("CropBox") else {
        return Ok(None);
    };
    let resolved = doc.resolve_object(raw)?;
    if matches!(resolved, Object::Null) {
        return Ok(None);
    }
    let elements = resolved
        .as_array()
        .ok_or_else(|| Error::InvalidPdf("CropBox is not an array".to_string()))?;
    if elements.len() < 4 {
        return Err(Error::InvalidPdf(
            "CropBox must have at least 4 elements".to_string(),
        ));
    }

    let mut corners = [0.0f32; 4];
    for (corner, element) in corners.iter_mut().zip(elements) {
        *corner = match doc.resolve_object(element)? {
            Object::Integer(v) => v as f32,
            Object::Real(v) => v as f32,
            _ => 0.0,
        };
    }

    Ok(Some(corners))
}

const INHERITABLE: [&str; 4] = ["Resources", "MediaBox", "CropBox", "Rotate"];

// Visits each page-tree node once, in document order, until `visit` says to stop.
fn walk_page_tree(
    doc: &PdfDocument,
    mut visit: impl FnMut(Option<ObjectRef>, &HashMap<String, Object>) -> ControlFlow<()>,
) {
    let root = doc.catalog().ok().and_then(|catalog| {
        catalog
            .as_dict()
            .and_then(|dict| dict.get("Pages"))
            .cloned()
    });
    let mut pending: Vec<Object> = root.into_iter().collect();
    let mut seen = HashSet::new();

    while let Some(node) = pending.pop() {
        let node_ref = node.as_reference();
        if node_ref.is_some_and(|node_ref| !seen.insert(node_ref)) {
            continue;
        }

        let Ok(node) = doc.resolve_object(&node) else {
            continue;
        };
        let Some(dict) = node.as_dict() else {
            continue;
        };
        if visit(node_ref, dict).is_break() {
            return;
        }

        if let Some(kids) = dict
            .get("Kids")
            .and_then(|kids| doc.resolve_object(kids).ok())
        {
            pending.extend(kids.as_array().into_iter().flatten().rev().cloned());
        }
    }
}

pub fn has_inherited_page_attributes(doc: &PdfDocument) -> bool {
    let mut inherited = false;
    walk_page_tree(doc, |_, dict| {
        inherited =
            dict.contains_key("Kids") && INHERITABLE.iter().any(|key| dict.contains_key(*key));

        if inherited {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    });

    inherited
}

pub(crate) fn page_refs(doc: &PdfDocument) -> Vec<ObjectRef> {
    let mut pages = Vec::new();
    walk_page_tree(doc, |node_ref, dict| {
        if !dict.contains_key("Kids") {
            pages.extend(node_ref);
        }

        ControlFlow::Continue(())
    });

    pages
}
