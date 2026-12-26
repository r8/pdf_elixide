// What a write is given, and what it must refuse rather than write a file
// that ignores a setting or the editor's state.

use pdf_oxide::editor::{EncryptionAlgorithm, EncryptionConfig, Permissions, SaveOptions};
use rustler::{Atom, NifMap, NifResult, NifUnitEnum};

use crate::{
    atoms,
    error::tagged_err,
    open_editor::{OpenEditor, Rebuild},
    pages::has_inherited_page_attributes,
};

// Variant spelling determines the public atom: `Rc4_128` yields `:rc4_128`.
#[allow(non_camel_case_types)]
#[derive(NifUnitEnum, Debug)]
pub enum EncryptionAlgorithmNif {
    Rc4_128,
    Aes128,
    Aes256,
}

impl From<EncryptionAlgorithmNif> for EncryptionAlgorithm {
    fn from(a: EncryptionAlgorithmNif) -> Self {
        match a {
            EncryptionAlgorithmNif::Rc4_128 => EncryptionAlgorithm::Rc4_128,
            EncryptionAlgorithmNif::Aes128 => EncryptionAlgorithm::Aes128,
            EncryptionAlgorithmNif::Aes256 => EncryptionAlgorithm::Aes256,
        }
    }
}

// The two print fields are renamed: upstream's bare `print` is the low-res bit,
// which the public names say and its own do not.
#[derive(NifMap, Debug)]
pub struct PermissionFlagsNif {
    pub print_low_res: bool,
    pub print_high_res: bool,
    pub modify: bool,
    pub copy: bool,
    pub annotate: bool,
    pub fill_forms: bool,
    pub accessibility: bool,
    pub assemble: bool,
}

impl From<PermissionFlagsNif> for Permissions {
    fn from(p: PermissionFlagsNif) -> Self {
        Permissions {
            print: p.print_low_res,
            print_high_quality: p.print_high_res,
            modify: p.modify,
            copy: p.copy,
            annotate: p.annotate,
            fill_forms: p.fill_forms,
            accessibility: p.accessibility,
            assemble: p.assemble,
        }
    }
}

// Do not derive `Debug` for this or containing types: they hold passwords.
#[derive(NifMap)]
pub struct EncryptionNif {
    pub user_password: String,
    pub owner_password: String,
    pub algorithm: EncryptionAlgorithmNif,
    pub permissions: PermissionFlagsNif,
}

impl From<EncryptionNif> for EncryptionConfig {
    fn from(e: EncryptionNif) -> Self {
        EncryptionConfig {
            user_password: e.user_password,
            owner_password: e.owner_password,
            algorithm: e.algorithm.into(),
            permissions: e.permissions.into(),
            encrypt_metadata: true,
        }
    }
}

// No `Debug`: this is a containing type in the sense of `EncryptionNif` above.
#[derive(NifMap)]
pub struct SaveOptionsNif {
    pub incremental: bool,
    pub compress: bool,
    pub garbage_collect: bool,
    pub linearize: bool,
    pub encryption: Option<EncryptionNif>,
}

impl From<SaveOptionsNif> for SaveOptions {
    fn from(o: SaveOptionsNif) -> Self {
        SaveOptions {
            incremental: o.incremental,
            compress: o.compress,
            linearize: o.linearize,
            garbage_collect: o.garbage_collect,
            encryption: o.encryption.map(Into::into),
            object_streams: false,
        }
    }
}

// Rustler argument decoding performs the validation.
#[rustler::nif]
fn save_options_valid(_options: SaveOptionsNif) -> Atom {
    atoms::ok()
}

// Incremental output copies the original bytes, retaining removed content.
pub(crate) fn ensure_scrub_is_not_incremental(
    editor: &OpenEditor,
    options: &SaveOptionsNif,
) -> NifResult<()> {
    if options.incremental && editor.sanitized() {
        return Err(tagged_err(
            atoms::unsupported(),
            "This editor has sanitized the document, which an incremental save does not \
             carry: the update would append to the original bytes and leave the removed \
             content readable. Save a full rewrite instead.",
        ));
    }

    Ok(())
}

// GC must drop orphaned /ObjStm containers or their scrubbed values survive.
pub(crate) fn ensure_scrub_survives_save(
    editor: &OpenEditor,
    options: &SaveOptionsNif,
) -> NifResult<()> {
    // A signed document is saved as an incremental update unless its signatures
    // may go, and an update keeps the original bytes.
    if editor.sanitized() && !editor.signatures_may_go() && editor.signing().signed != Some(false) {
        return Err(tagged_err(
            atoms::unsupported(),
            "This editor has sanitized a document that is signed, or whose signature \
             fields cannot all be read. Saving it while keeping its \
             signatures would leave the removed content in the file. Nothing has been \
             written. Call PdfElixide.Editor.allow_invalidating_signatures/1, then save.",
        ));
    }

    if !options.garbage_collect && editor.sanitized() {
        return Err(tagged_err(
            atoms::unsupported(),
            "This editor has sanitized the document, which a write with \
             garbage_collect: false does not carry: every object the source holds \
             is copied out, including the object stream that carried the scrubbed \
             /Info, JavaScript or embedded file. Write with garbage collection \
             instead.",
        ));
    }

    Ok(())
}

// A redacted widget or annotation can sit in an /ObjStm container, which only GC
// drops.
pub(crate) fn ensure_redaction_survives_save(
    editor: &OpenEditor,
    options: &SaveOptionsNif,
) -> NifResult<()> {
    if !options.incremental && !options.garbage_collect && editor.redacts() {
        return Err(tagged_err(
            atoms::unsupported(),
            "This editor has redactions, which a write with garbage_collect: false \
             does not carry in full: removed form values and annotations could stay \
             readable in the file. Write with garbage collection instead.",
        ));
    }

    Ok(())
}

// Each linearized page must state its own attributes, and the writer leaves
// inherited ones on the page tree.
pub(crate) fn ensure_linearizable(editor: &OpenEditor, options: &SaveOptionsNif) -> NifResult<()> {
    if options.linearize && has_inherited_page_attributes(editor.source()) {
        return Err(tagged_err(
            atoms::unsupported(),
            "This document keeps page settings, such as the page size, on the page tree \
             rather than on each page, which cannot be linearized. Nothing has been \
             written. Save without :linearize.",
        ));
    }

    Ok(())
}

// Upstream keeps the signatures it finds; this covers those it does not.
pub(crate) fn ensure_save_keeps_signatures(
    editor: &OpenEditor,
    options: &SaveOptionsNif,
) -> NifResult<()> {
    if options.incremental || editor.signatures_may_go() {
        return Ok(());
    }

    let signing = editor.signing();
    if signing.overlooked && !signing.kept {
        return Err(tagged_err(
            atoms::unsupported(),
            "A full rewrite of this signed document invalidates its signatures. \
             Nothing has been written. Save with incremental: true to keep them, or \
             call PdfElixide.Editor.allow_invalidating_signatures/1.",
        ));
    }

    Ok(())
}

// A merge or conversion rebuilds the editor from bytes of its own, so an update
// would follow those rather than the caller's file.
pub(crate) fn ensure_incremental_has_no_rebuild(
    editor: &OpenEditor,
    options: &SaveOptionsNif,
) -> NifResult<()> {
    if !options.incremental {
        return Ok(());
    }

    let done = match editor.rebuilt() {
        None => return Ok(()),
        Some(Rebuild::Merge) => "merged another document",
        Some(Rebuild::Conversion(_)) => "been converted to PDF/A",
    };

    Err(tagged_err(
        atoms::unsupported(),
        format!(
            "This editor has {done}, which an incremental save cannot carry: the \
             update is appended to a verbatim copy of the original file. Nothing has \
             been written. Save a full rewrite instead."
        ),
    ))
}

// Preserve the constraints declared by conversion unless XMP was scrubbed.
pub(crate) fn ensure_write_keeps_conversion(
    editor: &OpenEditor,
    options: &SaveOptionsNif,
) -> NifResult<()> {
    if editor.pdf_a().is_some() && options.encryption.is_some() {
        return Err(tagged_err(
            atoms::unsupported(),
            "This editor has been converted to PDF/A, which forbids encryption: the \
             written file would declare PDF/A and fail it. Nothing has been written. \
             Write without :encryption.",
        ));
    }

    Ok(())
}

// A signature covers the file's bytes, which a rebuilt editor no longer has.
pub(crate) fn ensure_signatures_may_go(editor: &OpenEditor, what: &str) -> NifResult<()> {
    if editor.signatures_may_go() {
        return Ok(());
    }

    let why = match editor.signing().signed {
        Some(false) => return Ok(()),
        Some(true) => "a signed document invalidates its signatures",
        None => {
            "a document whose signature fields cannot all be read could invalidate a \
             signature"
        }
    };

    Err(tagged_err(
        atoms::unsupported(),
        format!(
            "{what} {why}. Nothing has been changed. Call \
             PdfElixide.Editor.allow_invalidating_signatures/1 to do it anyway."
        ),
    ))
}
