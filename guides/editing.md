# Editing

`PdfElixide.Editor` changes page structure, rotates and crops pages, covers
regions and adds attachments. Changes stay in memory until you write the
document. The [Forms](forms.md) guide covers filling fields and flattening
annotations; the [Encryption](encryption.md) guide covers password-protected
output; [Merging and splitting](merging-and-splitting.md) covers combining
documents and writing parts of one to new files.

For example, `PdfElixide.Editor.set_rotation/3` turns the first page:

```elixir
alias PdfElixide.Editor

"path/to/report.pdf"
|> Editor.open!()
|> Editor.set_rotation!(0, 90)
|> Editor.save!("rotated.pdf")
|> Editor.close()
```

## Saving edits

Use `PdfElixide.Editor.save/3` with its default `incremental: false`, or
`PdfElixide.Editor.to_binary/2`, to write page edits and attachments. Writing
leaves the editor open for further changes; `PdfElixide.Editor.close/1` discards
any unsaved edits.

### Signed documents

**Saving a signed document defaults to an incremental update** to preserve
the signed bytes. The update ignores `:compress` and `:garbage_collect`.

```elixir
"path/to/signed.pdf"
|> Editor.open!()
|> PdfElixide.Form.put_value!("comments", "Received")
|> Editor.save!("commented.pdf")
|> Editor.close()
```

Edits an update cannot carry, listed under
[Incremental saves](#incremental-saves), make the save return
`{:error, %PdfElixide.Error{reason: :unsupported}}`, as does `:encryption`.
Merging into a signed document and converting one to PDF/A are refused when you
call them, and so is setting a field that a certification or a signed field's
lock protects.

**A few signed documents store their signature field, or the list of fields it
locks, in a way a default save cannot keep or check.** Saving one, or setting any
of its fields, is refused. Pass
`incremental: true` to save its document information with the signature intact.

To go ahead and lose the signatures, call
`PdfElixide.Editor.allow_invalidating_signatures/1`. It lasts for the life of
the editor, and the saves after it are full rewrites again:

```elixir
"path/to/signed.pdf"
|> Editor.open!()
|> Editor.allow_invalidating_signatures!()
|> Editor.set_rotation!(0, 90)
|> Editor.save!("rotated.pdf")
|> Editor.close()
```

The signature fields stay in the output, and
`PdfElixide.Signature.verify/2` no longer accepts them. Writing part of a
document to a new file, as `PdfElixide.Editor.extract_pages/2` does, needs no
such call.

A save that keeps the signatures is an incremental one, so
`PdfElixide.Editor.modified?/1` stays `true` after it.

### Incremental saves

Pass `incremental: true` to `PdfElixide.Editor.save/3` or
`PdfElixide.Editor.to_binary/2` to append field values and document information
to a copy of the original file. See [Saving a form](forms.md#saving).
The following changes require a full rewrite:

  * page deletions and moves
  * page rotations
  * page media and crop boxes
  * erased regions
  * redaction marks, regions and applied redactions
  * annotation and form flatten marks
  * attachments

If the editor holds any of those, the save returns
`{:error, %PdfElixide.Error{reason: :unsupported}}` naming them, and writes
nothing.

To withdraw pending changes, use `PdfElixide.Editor.clear_erase_regions/2` for a
page's erased regions, `PdfElixide.Editor.unmark_redactions/2` for its redaction
mark, or move pages back into their original order. The other changes listed
above cannot be withdrawn; reopen the source or write a full rewrite.

Setting a rotation or box counts as a change even if its value stays the same,
so restoring the original value does not help. A flatten mark counts even on an
empty form.

A full rewrite does not lift the refusal for any change listed above, because an
incremental update is always appended to the original file.

**An editor that has merged another document, been converted to PDF/A or been
sanitized cannot save incrementally** at all; see
[Merging documents](merging-and-splitting.md#merging-documents), the
[PDF/A conversion](pdf-a-conversion.md) guide and
[Sanitizing](redaction.md#sanitizing).

`:encryption` and `:linearize` raise `ArgumentError` with `incremental: true`. A
source that is already encrypted keeps its encryption; see
[Incremental saves](encryption.md#incremental-saves) in the Encryption guide.

## Page structure

`PdfElixide.Editor.delete_page/2` and `PdfElixide.Editor.move_page/3` change
which pages the document has and in what order. Indices are zero-based and count
the pages as currently edited, so `PdfElixide.Editor.page_count/1` is what they
are bounded by, and it moves as soon as a page is deleted rather than waiting
for a save:

```elixir
alias PdfElixide.Editor

"path/to/report.pdf"
|> Editor.open!()
|> Editor.move_page!(0, 2)
|> Editor.delete_page!(0)
|> Editor.save!("reordered.pdf")
|> Editor.close()

#=> :ok
```

`PdfElixide.Editor.keep_pages/2` does several of those at once: it keeps the
listed pages in the order given and drops the rest. Pending edits such as a
rotation stay with their pages. To write some pages to a new document instead of
changing this one, see
[Splitting a document](merging-and-splitting.md#splitting-a-document).

There are two further limitations:

**Deleting a page is not redaction.** It removes the page from the document's
page tree, so nothing displays it, but the page's objects and content stream can
stay in the written file, whatever `:garbage_collect` is. Anyone reading the
bytes can recover them. The same is true of a page
`PdfElixide.Editor.keep_pages/2` drops. Do not use either, or extraction, to
remove confidential content; see
[Extraction is not redaction](merging-and-splitting.md#extraction-is-not-redaction).

**Bookmarks and links are not remapped.** Nothing updates the outline, link
annotations, named destinations, page labels, the structure tree or a form
field's widget references, so entries pointing at a page that was deleted or
moved are left pointing where they were.

## Page rotation

`PdfElixide.Editor.set_rotation/3` turns a page to an absolute angle,
`PdfElixide.Editor.rotate_page_by/3` adds a relative rotation, and
`PdfElixide.Editor.rotate_all_by/2` does that to every page.
`PdfElixide.Editor.rotation/2` reads the angle back, pending changes included:

```elixir
"path/to/scan.pdf"
|> Editor.open!()
|> Editor.rotate_all_by!(90)
|> Editor.set_rotation!(0, 0)
|> Editor.save!("upright.pdf")
|> Editor.close()

#=> :ok
```

**Angles are quadrants.** `PdfElixide.Editor.set_rotation/3` takes `0`, `90`,
`180` or `270`, and the two relative calls take any multiple of `90` — negative
to turn counterclockwise, past `360` to wrap. Anything else raises
`FunctionClauseError` rather than being rounded to the nearest quadrant. An
invalid stored `/Rotate` reads as `0` before the delta is added, so turning a
`45` page by `90` lands on `90`, not `135`.

A rotation belongs to the page rather than to the position, so it follows the
page through `PdfElixide.Editor.move_page/3` and survives the deletion of
another page.

Rotation only turns the page as a viewer displays it. Nothing re-lays out the
content, and the page's `/MediaBox` is not swapped, so a `90`-rotated portrait
page still reports portrait dimensions. See [Saving edits](#saving-edits) for
the incremental-save refusal.

## Page boxes

A page has two boxes that matter to a viewer: the `/MediaBox` is the sheet the
page is imposed on, and the optional `/CropBox` is the part of that sheet a
viewer displays and prints. `PdfElixide.Editor.media_box/2` and
`PdfElixide.Editor.crop_box/2` read them, pending changes included;
`PdfElixide.Editor.set_media_box/3` and `PdfElixide.Editor.set_crop_box/3` set
one page's, and `PdfElixide.Editor.crop_margins/2` sets every page's crop box by
insetting its media box:

```elixir
"path/to/scan.pdf"
|> Editor.open!()
|> Editor.crop_margins!(left: 36, right: 36, top: 24, bottom: 24)
|> Editor.save!("trimmed.pdf")
|> Editor.close()

#=> :ok
```

Every box is a `PdfElixide.Geometry.Rect` in the page's raw, unrotated user
space, so a box read from `PdfElixide.Document.Page.media_box/1`, or a `bbox`
from an extractor that reports in that space, can be handed straight back. For
rotated extractor boxes, see [Rotated pages and extracted
geometry](page-geometry.md#rotated-pages-and-extracted-geometry); only boxes
reported in the displayed frame should pass through
`PdfElixide.Geometry.Rect.to_user_space/3`. A reversed rectangle is normalized
before it is written, and the getters report the box as it will land in the
file.

**Cropping hides content; it does not remove it.** Whatever lies outside the
crop box is still in the written file, and anything that reads the content
stream still finds it. Text extraction is not such a reader — see [What the crop
box hides from
extraction](page-geometry.md#what-the-crop-box-hides-from-extraction) — so
cropping is a way to hide text from extraction but not a way to delete it; use
[Redaction](redaction.md) for that. A viewer clips the crop box to the media
box, so a crop box larger than the media box shows the whole page, and nothing
here checks one against the other.

**Setting the media box leaves an existing crop box alone.** A page whose crop
box was declared by the document keeps it after
`PdfElixide.Editor.set_media_box/3`, wherever the new media box lands; call
`PdfElixide.Editor.set_crop_box/3` as well when both should change. Once a page
has a crop box it cannot be removed — set it equal to the media box to show the
whole page. The page's content is neither moved nor scaled by either setter.

`PdfElixide.Editor.crop_margins/2` measures from each page's media box as
`PdfElixide.Editor.media_box/2` reports it, so a media box set earlier in the
same session counts, and it replaces any crop box a page already has. It reads
every page before changing any: if the margins would leave a page with no area
it returns `{:error, %PdfElixide.Error{reason: :other}}` naming the page, with
nothing changed. A page with no usable `/MediaBox` is measured as US Letter;
give it one with `PdfElixide.Editor.set_media_box/3` first if it is another
size.

A box belongs to the page rather than to the position, so it follows the page
through `PdfElixide.Editor.move_page/3` and survives the deletion of another
page. Where a box is inherited from the page tree, see [Which ancestor an
inherited box comes
from](page-geometry.md#which-ancestor-an-inherited-box-comes-from). See [Saving
edits](#saving-edits) for the incremental-save refusal.

## Erasing regions

`PdfElixide.Editor.erase_region/3` paints a white rectangle over part of a page
as the file is written, and `PdfElixide.Editor.erase_regions/3` does that for
several rectangles in one call. A `PdfElixide.Geometry.Rect` from an extractor
reporting raw page space can be handed straight back; for a span, pass its
`:page_bbox`, since its `:bbox` measures a rotated run along its writing axis
and does not cover it:

```elixir
alias PdfElixide.Document

doc = Document.open!("path/to/report.pdf")
[span | _] = Document.spans!(doc, 0)
Document.close(doc)

"path/to/report.pdf"
|> Editor.open!()
|> Editor.erase_region!(0, span.page_bbox)
|> Editor.save!("covered.pdf")
|> Editor.close()

#=> :ok
```

**Erasing is not redaction.** Covered text and images remain in the written
file; `PdfElixide.Document.text/1` still returns the covered words. Do not use
it to remove confidential content; the [Redaction](redaction.md) guide covers the
calls that do. Both can be used on one page, where the whiteout is drawn above a
redaction's block.

The rectangle covers page content only. Annotations — form widgets, stamps,
links — remain above it, even when flattened on the same editor. Given an
annotation rectangle `rect`, flatten, write, reopen what was written, and erase
there to hide it:

```elixir
flattened =
  "path/to/form.pdf"
  |> Editor.open!()
  |> Editor.flatten_annotations!()

bytes = Editor.to_binary!(flattened)
Editor.close(flattened)

bytes
|> Editor.from_binary!()
|> Editor.erase_region!(0, rect)
|> Editor.save!("covered.pdf")
|> Editor.close()

#=> :ok
```

A page with no content stream is left as it is.

Rectangles are in the page's raw, unrotated user space. On a rotated page not
every extractor reports in that frame; see
[Rotated pages and extracted geometry](page-geometry.md#rotated-pages-and-extracted-geometry).

The whiteout inherits the graphics state left by the page content. An active
transformation can move it, a clipping path can hide part or all of it, and an
unfinished path can cause extra content to be covered. These cases still report
success. A redaction block does not behave this way; see
[Where the block lands](redaction.md#where-the-block-lands).
`PdfElixide.Document.rects/2` shows placement, not visibility, and may omit a
fill combined with an unfinished path; `PdfElixide.Document.paths/2` reports the
combined shapes. For a document you did not produce, render the written result
to verify coverage.

A region belongs to the page rather than to the position, so it follows the page
through `PdfElixide.Editor.move_page/3` and survives the deletion of another
page.

`PdfElixide.Editor.clear_erase_regions/2` discards the regions pending on a
page. It does not reset `PdfElixide.Editor.modified?/1`, but it does lift the
incremental-save refusal for that page. See [Saving edits](#saving-edits).

## Attachments

`PdfElixide.Editor.embed_file/4` attaches a file to the document — a spreadsheet
behind a report, the source data behind a chart — and
`PdfElixide.Editor.embedded_files/1` lists what the document will carry, pending
attachments included:

```elixir
csv = File.read!("figures.csv")

"path/to/report.pdf"
|> Editor.open!()
|> Editor.embed_file!("figures.csv", csv, description: "Chart data")
|> Editor.save!("report-with-data.pdf")
|> Editor.close()

#=> :ok
```

The document's existing attachments are kept. **Attaching a file under a name
already in use replaces the earlier one**, so check
`PdfElixide.Editor.embedded_files/1` first if that matters. Some files store an
attachment under a different spelling than the name they show, mostly names with
accented letters. Such an attachment cannot be replaced, nor can one that was
attached with a `:relationship`; attaching under its name returns
`{:error, %PdfElixide.Error{reason: :unsupported}}`, so use another name. The
same error for a new name means the document stores its attachment list in a way
that adding to it would drop the files already there. To replace everything the
document carries, call `PdfElixide.Editor.sanitize/1` before attaching; it
also strips metadata and JavaScript unless told not to, see
[Sanitizing](redaction.md#sanitizing).

See [Saving edits](#saving-edits) for the incremental-save refusal.

No media type is written for an attachment. `PdfElixide.Document.EmbeddedFile`
reads one when another producer declared it, but this editor cannot set one.

## Document information

`PdfElixide.Editor.set_title/2`, `PdfElixide.Editor.set_author/2`,
`PdfElixide.Editor.set_subject/2`, `PdfElixide.Editor.set_keywords/2`,
`PdfElixide.Editor.set_creator/2`, `PdfElixide.Editor.set_producer/2`,
`PdfElixide.Editor.set_creation_date/2` and
`PdfElixide.Editor.set_modification_date/2` change the `/Info` dictionary, and
`PdfElixide.Editor.metadata/1` reads it with pending changes applied:

```elixir
"path/to/report.pdf"
|> Editor.open!()
|> Editor.set_title!("Quarterly report")
|> Editor.set_author!("Ada Lovelace")
|> Editor.set_modification_date!(DateTime.utc_now())
|> Editor.save!("titled.pdf")
|> Editor.close()

#=> :ok
```

Passing `nil` removes an entry, and a whitespace-only value is written but
reads back as `nil`. Each text setter takes one string; keywords are stored as
a single comma-separated string, which is how `PdfElixide.Document.Metadata`
reads them back.

### What a write carries

Every write, full rewrite or incremental, carries the source's title, author,
subject, keywords, creator, producer and creation date whether or not you set
any of them, re-encoded as described below. `/Trapped` and any non-standard
`/Info` key, which have no setter, are carried as they are.

**Changing any of them stamps the modification date.** The write sets `/ModDate`
to the current time unless you gave a different one with
`PdfElixide.Editor.set_modification_date/2`. Giving the date the document
already has counts as giving none, and the current time is written. Passing `nil`
removes the entry from a document that has one, and writes the current time into
a document that does not. A write with no document information set keeps the
source's `/ModDate`. The producer is never stamped: it stays whatever the source named.

`PdfElixide.Editor.sanitize/1` clears all of it, `/Trapped` included, with its
default `scrub_metadata: true`, and `PdfElixide.Editor.metadata/1` answers `nil`
for every field afterwards. A document that had no `/ModDate` still gets one
from the write; see
[Sanitizing](redaction.md#sanitizing).

### Text encoding

ASCII is written as it stands. Anything else is written in an encoding every PDF
reader decodes, UTF-16 included where the text needs it.

### Dates

`PdfElixide.Editor.set_creation_date/2` and
`PdfElixide.Editor.set_modification_date/2` take a `DateTime` or a PDF date
string.

A `DateTime` is written as `D:YYYYMMDDHHMMSS` followed by `Z` for UTC or by the
offset as `+HH'mm'` / `-HH'mm'`. Fractional seconds are dropped. Values with
sub-minute offsets are written in UTC, preserving the instant.
`DateTime` values must use `Calendar.ISO`, and the written year must be in
`0..9999`; otherwise `ArgumentError` is raised. Use `DateTime.convert/2` to
convert other calendars.

A string must be a well-formed PDF date in full; a value read from
`PdfElixide.Editor.metadata/1` qualifies. A malformed string, or one with
anything after the date, raises `ArgumentError`.

### XMP and document identifiers

Setting document information also updates the matching entries of the document's
XMP packet, so a viewer that prefers XMP shows the same values. A document
without a packet is not given one.

**In a document opened from an encrypted file, the packet is left as it was**,
even when it is written without encryption, so it keeps the old values. To
drop them, call `PdfElixide.Editor.sanitize/2` first, which removes the packet,
then set the values you want.

The trailer's `/ID` is always written: its first half identifies the document
and its second half the version of it that was saved.
