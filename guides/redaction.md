# Redaction

Redaction removes text and draws a block over the cleared area.
`PdfElixide.Editor.add_redaction/3` queues a rectangle, and
`PdfElixide.Editor.mark_redactions/2` marks a page's `/Redact` annotations.
`PdfElixide.Editor.apply_redactions/1` handles both and returns a report.

```elixir
alias PdfElixide.Document
alias PdfElixide.Editor

editor = Editor.open!("path/to/report.pdf")
report = Editor.apply_redactions!(editor)

report.glyphs_removed
#=> 6

written =
  editor
  |> Editor.to_binary!()
  |> Document.from_binary!()

Document.text!(written, 0) =~ "Secret"
#=> false

Document.close(written)
Editor.close(editor)
```

**Only text is removed.** If a region covers an image, a drawing or text that
cannot be measured, the call fails instead of leaving the content under a block;
see [What is refused, and why](#what-is-refused-and-why).

Painting over content is something else: `PdfElixide.Editor.erase_region/3` hides
an area and leaves everything under it in the file. See
[Erasing regions](editing.md#erasing-regions).

## When the text is removed

| | [`mark_redactions/1,2`](`PdfElixide.Editor.mark_redactions/1`) | [`add_redaction/3,4`](`PdfElixide.Editor.add_redaction/3`) | [`apply_redactions/1,2`](`PdfElixide.Editor.apply_redactions/1`) |
|---|---|---|---|
| What it covers | Annotations on one page or all pages | A rectangle and the page's annotations | All queued regions and annotations, including on unmarked pages |
| When it runs | Next full write | Next full write | Immediately |
| Returns a report | No | No | Yes |
| Can be withdrawn | Yes, with `PdfElixide.Editor.unmark_redactions/2` | No | No |

Prefer `PdfElixide.Editor.apply_redactions/1`: it reports what it removed, and
content it cannot redact is refused there rather than by a later save.

Full writes, `PdfElixide.Editor.extract_pages/2` and
`PdfElixide.Editor.merge/2` apply pending redactions with default settings.
To apply only selected pages' annotations, mark those pages and save.

An incremental save is refused from the first mark or region on; see
[Incremental saves](editing.md#incremental-saves).

## Queuing your own regions

Pass a `PdfElixide.Geometry.Rect` in raw, unrotated page space. For a span,
use `:page_bbox` to cover the entire run, including rotated glyphs.
`PdfElixide.Editor.add_redaction/4` also takes an overlay color.

```elixir
doc = Document.open!("path/to/report.pdf")
[span | _] = Document.spans!(doc, 0)
Document.close(doc)

editor = Editor.open!("path/to/report.pdf")
Editor.add_redaction!(editor, 0, span.page_bbox)
Editor.apply_redactions!(editor)
Editor.save!(editor, "redacted.pdf")
Editor.close(editor)
```

On a rotated page, check whether the extractor's box needs converting.
A box in the wrong frame can silently redact the wrong area. See
[Rotated pages and extracted geometry](page-geometry.md#rotated-pages-and-extracted-geometry).

To discard a queued region, close the editor and reopen the source.

Regions are cleared with a margin — `:edge_padding` points past each edge, or
2% of the region's height, whichever is larger — so that a sliver of a glyph
cannot survive at the boundary. Expect slightly more to go than the rectangle
strictly covers.

`PdfElixide.Editor.redaction_count/2` counts the areas of the page's `/Redact`
annotations, one for each quadrilateral an annotation declares, plus the page's
queued regions.

## What is removed along with the text

  * **The replacement text of a tagged page.** `/ActualText` and similar entries
    for the removed words go too.
  * **Annotations that touch a region.** A link, comment or form field widget that
    overlaps a region, even partly, is deleted along with its appearance and its
    field's value. Annotations elsewhere on the page stay, and the page's
    `/Redact` annotations always go.
  * **Hidden layers.** Everything in a layer that is off by default is removed
    from a page with a region, inside the region or not, so that turning the
    layer on cannot bring the words back. Pass `strip_hidden_layers: false` to
    `PdfElixide.Editor.apply_redactions/2` to treat those layers like the rest of
    the page. Hidden text outside the regions then stays in the file, where
    anyone who turns the layer on can read it.

The same words can also appear outside the page: in the bookmarks, the document
information or an attachment. Redaction does not look there; see
[Sanitizing](#sanitizing) for the last two.

### Keeping annotation appearances

To keep what an annotation or a field shows outside a region, or to redact what
one shows inside it, flatten first. `PdfElixide.Editor.flatten_annotations/1` and
`PdfElixide.Form.flatten/1` can share the editor with the redaction, and a
flattened appearance inside a region is removed:

```elixir
alias PdfElixide.Form

"path/to/form.pdf"
|> Editor.open!()
|> Form.flatten!()
|> Editor.mark_redactions!(0)
|> Editor.save!("redacted.pdf")
|> Editor.close()

#=> :ok
```

Flattening in one editor, writing, and redacting the result in another does not
work the same way: the appearances are then form XObjects of the page, and a
region over one is refused.

### Where the block lands

An unfinished drawing path can extend the overlay beyond the region, even
across the whole page. An annotation's quadrilateral can appear as two triangles.
Text removal is unaffected. Render the output to check the result.

An erased region on the same page is drawn above the redaction overlay.

## What is refused, and why

A redaction that cannot be carried out in full returns
`{:error, %PdfElixide.Error{reason: :unsupported}}`, from
`PdfElixide.Editor.apply_redactions/1` or from the write that would have carried
it out. Nothing is written.

### Content that cannot be removed

  * **An image, a drawing or a shading** that a region touches: a photograph of a
    signature, a scan, a chart, and also a rule, a table border or a colored
    background behind the words.
  * **A form XObject** a region touches, which is how some producers draw headers,
    stamps and repeated blocks.
  * **Text whose position cannot be measured**: a font the page's resources do not
    define, and composite fonts other than horizontal Identity-H. This refuses
    the page wherever the region is.
  * **Content that cannot be read** without guessing.
  * **A form field or redaction mark whose type is stored as a separate object**,
    on a page to redact. Few producers write this. Unlike the others it is found
    before anything is redacted.

The error names what the region covers. Make the region smaller if it reached
that content by accident. If the content itself is confidential, redact the
document in the tool that produced it. A scanned page is the usual case: the
words are in the image, so its text layer cannot be redacted either.

**The refusal stays with the editor.** Every full write fails until the page is
unmarked with `PdfElixide.Editor.unmark_redactions/2`, which leaves that page
unredacted, and a region from `PdfElixide.Editor.add_redaction/3` cannot be
lifted at all. When `PdfElixide.Editor.apply_redactions/2` was given options of
its own, every marked page has to be unmarked, not only the one that failed.

**A refused call can already have redacted earlier pages**, and unmarking does
not bring their content back. That holds for a save, an extraction, a merge or a
conversion with pending redactions too. Nothing is written, but do not go on
with the editor: close it and reopen the source.

### A second pass

Redactions are carried out once per editor, by
`PdfElixide.Editor.apply_redactions/1` or by the first full write, extraction or
split that includes a page waiting for one. Calling
`PdfElixide.Editor.apply_redactions/1` or queuing a region afterwards returns
`{:error, %PdfElixide.Error{reason: :unsupported}}` and changes nothing. Queue
every region before applying, or write the document and redact the result in a
new editor.

### Refused by `sanitize/1,2`

`PdfElixide.Editor.sanitize/1` returns
`{:error, %PdfElixide.Error{reason: :unsupported}}` without changes if an
enabled option cannot reach the content it should remove.

  * `:scrub_metadata` refuses indirect `/Info` values. Rewrite the metadata first
    or pass `scrub_metadata: false`.
  * `:remove_javascript` refuses actions in inline form fields or their descendants.
  * `:remove_embedded_files` refuses attachment annotations with an indirect type.

Disable the affected option to sanitize the rest. The content covered by that
option will remain.

### Refused on the write afterwards

**An incremental save**, after any redaction or a sanitization. An update is
appended to a verbatim copy of the original file, so what was removed would stay
readable. Write a full rewrite.

**A signed document**, unless
`PdfElixide.Editor.allow_invalidating_signatures/1` has been called: keeping its
signatures means keeping its original bytes. See
[Signed documents](editing.md#signed-documents).

**A write with `garbage_collect: false`**, after a redaction, with one pending,
or after a sanitization. Scripts, metadata, form values and annotations are only
dropped from the file when the write collects what nothing references.

**Any full rewrite once every page has been deleted**, if a form field was filled
in and a redaction was marked or applied on the same editor. The value could stay
readable in the file.

## Sanitizing

`PdfElixide.Editor.sanitize/1` is the document-level half: it clears `/Info` and
XMP metadata, removes the scripts and automatic actions of the document, its
pages, form fields and links, and removes attachments, including the annotations
that carry one. It returns a `PdfElixide.SanitizeReport`. Page content and other
annotations are left as they are. Like
`PdfElixide.Editor.apply_redactions/1` it is immediate and cannot be undone.

It is a separate call, and a document that must give up both needs both:

```elixir
alias PdfElixide.Geometry.Rect

editor = Editor.open!("path/to/report.pdf")
region = %Rect{x: 72.0, y: 700.0, width: 228.0, height: 20.0}

editor
|> Editor.add_redaction!(0, region)
|> Editor.apply_redactions!()

Editor.sanitize!(editor)
Editor.save!(editor, "clean.pdf")
Editor.close(editor)
```

`:remove_embedded_files` also discards any file queued with
`PdfElixide.Editor.embed_file/4` that has not been written yet. The other order
works: attaching *after* a sanitize writes the new file and none of what was
removed. See [Attachments](editing.md#attachments).

The write that follows leaves the document information empty, except that a
document which had no modification date is given one: the time of the write.

## Verifying

`PdfElixide.Document.text/1` on the reopened output is the check to reach for
first, as in the example at the top: it reads the text whatever compression the
file uses. Treat a report whose `:glyphs_removed` is zero as a redaction that did
not happen. The converse does not hold: a count above zero says text was removed
from *some* page, which on an editor that has deleted pages need not be a page
the output carries.

**A byte scan is only a second check.** Most PDFs store content compressed, and
`compress: false` does not decompress a page the redaction did not rewrite, so
`:nomatch` cannot tell a redaction that worked from a page that had none. Given
an open `editor` after a successful redaction:

```elixir
bytes = Editor.to_binary!(editor, compress: false)
:binary.match(bytes, "Secret")
#=> :nomatch
```

Neither check settles a document you did not produce, whose words can also be
part of an image outside your regions. Render the written result and look at it;
see the [Rendering](rendering.md) guide.
