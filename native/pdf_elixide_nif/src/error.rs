use std::{
    any::Any,
    panic::{catch_unwind, AssertUnwindSafe},
};

use pdf_oxide::Error as PdfError;
use rustler::{Atom, Error, NifResult};

use crate::{atoms, deep_stack::on_deep_stack};

// The NIF returns this as `{:error, {reason, message}}`; the Elixir side
// (`PdfElixide.Native.Wrap`) turns it into a `%PdfElixide.Error{}` struct so
// callers can pattern-match on `reason`.
pub fn tagged_err(reason: Atom, message: impl Into<String>) -> Error {
    Error::Term(Box::new((reason, message.into())))
}

pub fn to_nif_err(e: PdfError) -> Error {
    tagged_err(classify(&e), e.to_string())
}

// Preserve the per-page reason atom while adding the page index to its message.
pub fn to_nif_page_err(page_index: usize, e: PdfError) -> Error {
    tagged_err(classify(&e), format!("page {page_index}: {e}"))
}

// The prefix `TextSearcher::build_regex` puts on a rejected pattern.
const INVALID_PATTERN_PREFIX: &str = "Invalid regex pattern: ";

// Same as `to_nif_err`, but reports a rejected search pattern as
// `:invalid_pattern`. Upstream raises it as an `InvalidPdf` like any other, so
// the message is the only thing separating the two; a reworded one degrades to
// `:invalid_pdf`.
pub fn to_search_err(e: PdfError) -> Error {
    match &e {
        PdfError::InvalidPdf(message) if message.starts_with(INVALID_PATTERN_PREFIX) => {
            tagged_err(atoms::invalid_pattern(), e.to_string())
        }
        _ => to_nif_err(e),
    }
}

// `Closable::with_lock` and `with_read` contain panics before they can poison a
// guard, so this is only a defensive fallback.
pub fn lock_err() -> Error {
    tagged_err(atoms::lock_poisoned(), "Lock is poisoned")
}

// Reports a caught panic as `:panic` rather than Rustler's opaque
// `:nif_panicked`. `AssertUnwindSafe` deliberately keeps whatever the closure
// touched alive.
pub fn contain_panic<R>(f: impl FnOnce() -> NifResult<R>) -> NifResult<R> {
    catch_unwind(AssertUnwindSafe(|| on_deep_stack(f)))
        .unwrap_or_else(|payload| Err(panic_err(&*payload)))
}

pub fn panic_err(payload: &(dyn Any + Send)) -> Error {
    tagged_err(
        atoms::panic(),
        format!("native panic: {}", panic_message(payload)),
    )
}

// Extracts the message from a caught panic payload. `panic!` and the
// `expect`/`unwrap` family box either a `&str` or a `String`; anything else
// (a custom payload from `panic_any`) has no message to report.
fn panic_message(payload: &(dyn Any + Send)) -> &str {
    if let Some(message) = payload.downcast_ref::<&str>() {
        message
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message
    } else {
        "unknown payload"
    }
}

// `label` names the handle, e.g. `"Document"`; see `crate::resource::Closable`.
pub fn closed_err(label: &str) -> Error {
    tagged_err(atoms::closed(), format!("{label} is closed"))
}

// `:wrong_password` is synthesized while applying open options because a
// rejected password is `Ok(false)`, not a `pdf_oxide::Error` variant.
fn classify(e: &PdfError) -> Atom {
    match e {
        PdfError::EncryptedPdf => atoms::encrypted(),
        PdfError::InvalidHeader(_)
        | PdfError::InvalidPdf(_)
        | PdfError::ParseError { .. }
        | PdfError::ParseWarning { .. }
        | PdfError::InvalidXref
        | PdfError::UnexpectedEof
        | PdfError::InvalidObjectType { .. }
        | PdfError::ResourceUnreadable { .. } => atoms::invalid_pdf(),
        PdfError::UnsupportedVersion(_)
        | PdfError::Unsupported(_)
        | PdfError::UnsupportedFilter(_) => atoms::unsupported(),
        PdfError::ObjectNotFound(_, _) => atoms::not_found(),
        PdfError::Io(_) => atoms::io(),
        PdfError::Utf8Error(_)
        | PdfError::Decode(_)
        | PdfError::Encode(_)
        | PdfError::Font(_)
        | PdfError::Image(_)
        | PdfError::CircularReference(_)
        | PdfError::RecursionLimitExceeded(_)
        | PdfError::InvalidOperation(_)
        | PdfError::LayoutAnalysis(_)
        | PdfError::Barcode(_)
        | PdfError::OcrUnavailable { .. }
        | PdfError::Type4Runtime(_) => atoms::other(),
    }
}

// An edit or a write the editor's state rules out, such as one a signature
// forbids, is a refusal rather than a failure.
pub fn edit_err(e: PdfError) -> rustler::Error {
    match e {
        PdfError::InvalidOperation(message) => tagged_err(
            atoms::unsupported(),
            message.replace(
                "Call allow_invalidating_signatures(true)",
                "Call PdfElixide.Editor.allow_invalidating_signatures/1",
            ),
        ),
        other => to_nif_err(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Only `panic_message` is unit-testable here: everything that builds a
    // tagged error needs a live BEAM to make its atom.
    #[test]
    fn reports_the_message_of_a_string_payload() {
        let literal: Box<dyn Any + Send> = Box::new("boom");
        let owned: Box<dyn Any + Send> = Box::new(String::from("boom, formatted"));

        assert_eq!(panic_message(&*literal), "boom");
        assert_eq!(panic_message(&*owned), "boom, formatted");
    }

    #[test]
    fn falls_back_for_a_payload_that_is_not_a_string() {
        let payload: Box<dyn Any + Send> = Box::new(42_u8);

        assert_eq!(panic_message(&*payload), "unknown payload");
    }
}
