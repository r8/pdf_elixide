# PDF/A conversion

`PdfElixide.Compliance.convert/3` converts the document held by an editor and
reports what it changed and what remains unresolved:

```elixir
alias PdfElixide.Compliance
alias PdfElixide.Editor

editor = Editor.open!("path/to/report.pdf")

try do
  conversion = Compliance.convert!(editor, :pdf_a_2b)

  if conversion.report.compliant? do
    Editor.save!(editor, "report-pdfa.pdf")
  end
after
  Editor.close(editor)
end
```

Conversion validates the document, applies the fixes it supports, and validates
the result again. `conversion.report` is that second report. It is subject to
the limitations described by `PdfElixide.Compliance` and is not a conformance
certification.

## What conversion fixes

Conversion can declare the requested level in XMP metadata, add an sRGB output
intent, remove JavaScript, remove attachments where the level forbids them, and
set the document language to `en` for a level `a` target that declares none. A
document already declaring another PDF/A level is redeclared. The options to
`PdfElixide.Compliance.convert/3` can disable some of these fixes.

Other detected problems stay in the report. In particular:

  * Missing fonts remain unembedded unless `embed_fonts: true` is given. That
    includes the standard PDF fonts such as Helvetica, so a document using one
    does not comply without it.
  * A level `a` target needs a tagged document, and conversion adds no tags.

Some requirements are not checked even with `compliant?: true`;
`conversion.report.unchecked` names them. See
[What a report establishes](`m:PdfElixide.Compliance#module-what-a-report-establishes`).

The conversion succeeds even when findings remain. Check
`conversion.report.compliant?`, `conversion.actions` and
`conversion.failures`.

## Convert last

Conversion starts from what a full write of the editor would produce, including
pending page edits, field values and attachments. It then replaces the editor's
document with the converted result. `PdfElixide.Editor.modified?/1` remains
`true` until a full write.

Convert after merging, extracting pages and making other edits:

  * Incremental saves are refused after conversion. Write a full rewrite.
  * Encryption is refused while the document declares PDF/A.
  * Merging into a PDF/A-1 editor is refused. Merge first, then convert.
    Merging into a PDF/A-2 or PDF/A-3 editor keeps the declaration and its
    restrictions.
  * Extracted pages keep the PDF/A declaration.

If edits after conversion are unavoidable, validate the bytes you write rather
than relying on the conversion report.

[`PdfElixide.Editor.sanitize/1,2`](`PdfElixide.Editor.sanitize/1`) with
`scrub_metadata: true` removes the PDF/A declaration and lifts the associated
write restrictions.

An editor opened with a password converts to an unencrypted document. Pending
redactions are carried out. Conversion is refused, without changing the editor,
when the editor has no pages, or when the document is signed and
`PdfElixide.Editor.allow_invalidating_signatures/1` has not been called. It is
also refused when a pending redaction cannot be carried out, and then earlier
pages may already be redacted: close the editor and reopen the source.

## Embedded fonts

With `embed_fonts: true`, conversion searches the fonts installed on the
machine and embeds the entire matching font file. It may substitute a similar
family for a standard PDF font.

The result can vary by machine, grow by megabytes per font, or contain a font
collection or format that another tool rejects despite a compliant report. The
first embedding conversion in a running node also scans installed fonts and can
take several seconds. Prefer embedding fonts when producing the source PDF.
