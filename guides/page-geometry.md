# Page geometry

Every box this library reports or accepts is a `PdfElixide.Geometry.Rect` in
PDF points. This guide covers which page box those coordinates are measured
on, what the crop box hides from text extraction, and which frame each
extractor reports in on a rotated page.

## Page boxes and the coordinate origin

Raw PDF user space has a bottom-left origin, y increasing upward, and units
measured in points. Extracted boxes may instead use the displayed frame on a
rotated page; see
[Rotated pages and extracted geometry](#rotated-pages-and-extracted-geometry).

The sheet those coordinates fall on is the page's `/MediaBox`, read with
`PdfElixide.Document.Page.media_box/1` as a `PdfElixide.Geometry.Rect`. Its
origin is usually `{0.0, 0.0}`, but nothing requires that, and **content
coordinates are not rebased on it**: a glyph at the very left edge of a page
whose box starts at `{10.0, 20.0}` reports an `x` near `10.0`. Subtract the
origin yourself when you want offsets from the page corner:

```elixir
alias PdfElixide.Document
alias PdfElixide.Document.Page

doc = Document.open!("path/to/file.pdf")
page = Document.page!(doc, 0)
[word | _] = Page.words!(page)
box = Page.media_box!(page)
{word.bbox.x - box.x, word.bbox.y - box.y}

Document.close(doc)
```

`PdfElixide.Document.Page.width/1` and `PdfElixide.Document.Page.height/1` are
that rect's `:width` and `:height`. All three are normalized to non-negative
dimensions, none is turned to match a rotated page (see below), and a page with
no usable `/MediaBox` anywhere above it is read as US Letter, with a warning in
`PdfElixide.Document.structured_warnings/1`. `PdfElixide.Document.Page.crop_box/1` reads
the `/CropBox` — the part of that sheet a viewer shows — on the same terms,
answering `nil` when there is none and reporting it as declared, which may be
larger than the sheet. `PdfElixide.Document.Page.visible_box/1` is the two
intersected, and always answers a box. There is no reader for `/BleedBox`,
`/TrimBox` or `/ArtBox`.

### What the crop box hides from extraction

Text extraction reads a page as a viewer shows it, so text lying **entirely**
outside the crop box — a print master's slug line, a proof's marginal numbering
— is not returned. `PdfElixide.Document.text/2`, `PdfElixide.Document.spans/2`,
`PdfElixide.Document.chars/2`, `PdfElixide.Document.words/2`, `PdfElixide.Document.text_lines/2`,
`PdfElixide.Document.structured/2`, `PdfElixide.Document.search/2`,
`PdfElixide.Document.to_markdown/2`, `PdfElixide.Document.to_html/2` and
`PdfElixide.Document.to_plain_text/2` all omit it, at every arity. A run that
straddles the crop edge is returned whole rather than cut.

The frame all of this is measured against is the crop box reduced to the media
box, which `PdfElixide.Document.Page.visible_box/1` returns; a page with no
usable crop box is read to its whole media box.

To reach cropped-away text, widen the crop box to the media box with
`PdfElixide.Editor.set_crop_box/3` and extract from the saved result.

### Clipping paths

Extraction omits text with less than about 10% of its box visible inside a
clipping path. `PdfElixide.Document.chars/2` checks each character and keeps
whitespace even when hidden. The other extractors check whole runs, so a
partly visible word can appear in full.

Extraction uses the bounding box for any path other than a union of up to
64 upright rectangles. Overlapping rectangles under the even-odd rule also
use the bounding box. Text outside a triangle or inside a hole can therefore
appear in the output.

### Which ancestor an inherited box comes from

`/MediaBox`, `/CropBox` and `/Rotate` are inheritable: a page declaring none of
them takes them from an ancestor `/Pages` node. Where **two** nested ancestors
declare the same entry, the **nearest** one wins, per ISO 32000-1 §7.7.3.4.
`PdfElixide.Editor` resolves them the same way, so
`PdfElixide.Editor.media_box/2`, `PdfElixide.Editor.crop_box/2` and
`PdfElixide.Editor.rotation/2` agree with the page readers on such a document.

## Rotated pages and extracted geometry

`PdfElixide.Document.Page.rotation/1` reports the display rotation. Extracted
boxes can be in raw user space or in the displayed frame.

  * `PdfElixide.Document.spans/1`, `PdfElixide.Document.structured/1`,
    `PdfElixide.Document.paths/1`, `PdfElixide.Document.rects/1`,
    `PdfElixide.Document.lines/1` and `PdfElixide.Document.images/1` stay in
    raw user space.
  * `PdfElixide.Document.words/1`, `PdfElixide.Document.text_lines/1`,
    `PdfElixide.Document.tables/1`, `PdfElixide.Document.search/2` and
    `PdfElixide.Document.running_regions/2` may return displayed boxes.
  * `PdfElixide.Document.chars/1` may return displayed boxes at 180 degrees.
    At 90 or 270 degrees its boxes stay raw.

If most text needs the page rotation to read upright, the extractors that
support the displayed frame map every box at 180 degrees and only sideways
runs at 90 or 270 degrees. Otherwise the boxes stay raw. Page boxes always
keep their raw dimensions.

`PdfElixide.Document.spans/1` and `PdfElixide.Document.words/1` can therefore
report different boxes for the same line. Compare boxes from one extractor, or
convert them first.

For the physical extent of a span, use its `:page_bbox`. It shares the frame
of that span's `:bbox`. See the "`:bbox` and `:page_bbox`" section of
`PdfElixide.Document.Span`.

### Telling which frame a box is in

A `PdfElixide.Document.Word` or `PdfElixide.Document.Span` says so itself: its
`:page_rotation` is `0` when the box is raw, and the page's rotation when the box
was mapped. A `PdfElixide.Document.TextLine` carries its `:words` and a
`PdfElixide.Document.SearchMatch` its `:spans`, so both can be read the same way.
Do not decide from `PdfElixide.Document.Page.rotation/1` or a run's `:rotation`:
neither says whether the box was mapped.

### Bringing boxes into one frame

Convert extracted boxes to raw space before using them for redaction, erasing,
crop boxes or a render's `:region`. Pass the run's `:page_rotation` and the
raw `PdfElixide.Document.Page.media_box/1` to
`PdfElixide.Geometry.Rect.to_user_space/3`. A rotation of `0` leaves the box
as is. Convert a search match span by span because it can include runs in
both frames.

`PdfElixide.Document.text/2` filters its `:region` in the same frame as
`words/1` and `text_lines/1`. If the text boxes were mapped into the displayed
frame, convert a raw filter box with `PdfElixide.Geometry.Rect.to_display_frame/3`.

Given a document and an editor open on the same file:

```elixir
alias PdfElixide.Document
alias PdfElixide.Editor
alias PdfElixide.Geometry.Rect

box = doc |> Document.page!(0) |> Document.Page.media_box!()

[match | _] = Document.search!(doc, "Confidential", 0)

for span <- match.spans do
  rect = Rect.to_user_space(span.page_bbox, span.page_rotation, box)
  Editor.add_redaction!(editor, 0, rect)
end
```
