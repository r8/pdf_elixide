use pdf_oxide::{Error as PdfError, PdfDocument};

use crate::open_editor::PageError;

// Carried as data so the atom is built at the NIF boundary.
#[derive(Debug)]
pub(crate) enum MergeError {
    Encrypted,
    NoPages,
    Miscount { expected: usize, got: usize },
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

// Whether the incoming document has a page to merge, checked before the editor's
// lock is taken.
pub(crate) fn has_pages(bytes: &[u8]) -> Result<bool, MergeError> {
    let doc = PdfDocument::from_bytes(bytes.to_vec())?;
    if doc.is_encrypted() && !doc.is_authenticated() {
        return Err(MergeError::Encrypted);
    }

    Ok(doc.page_count()? > 0)
}
