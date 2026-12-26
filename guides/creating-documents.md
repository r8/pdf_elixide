# Creating documents

`PdfElixide.Editor.from_markdown/2`, `PdfElixide.Editor.from_html/2` and
`PdfElixide.Editor.from_plain_text/2` lay text out in a new PDF, and
`PdfElixide.Editor.from_images/2` places images on new pages.
Each returns an editor. You can edit it further, write it to a file, or return
it as a binary:

```elixir
alias PdfElixide.Editor

"# Report\n\nAll **good**."
|> Editor.from_markdown!(title: "Report")
|> Editor.save!("report.pdf")
|> Editor.close()
```

The examples below use this `Editor` alias and open their own editors.

The text functions are simple typesetters, not the reverse of the document
conversion functions. Lines are wrapped at the right margin and pages are added
as needed. Editors created this way have no source file and cannot be saved
incrementally. For fonts you supply, columns, headers and precise control of the
layout, describe the document with `PdfElixide.Builder` instead; see
[Building documents](building-documents.md).

## Markdown

Markdown creation recognizes `#` to `######` headings, paragraphs, `-` and `*`
bullets, numbered items, `>` quotes, fenced code blocks, pipe tables,
`[text](url)` links, and `**bold**`, `*italic*` and `` `code` `` spans. Block
constructs must start at the beginning of an unindented line, so a nested bullet
keeps its literal `-`. An image is replaced by its alternative text. Other
syntax, such as `~~strikethrough~~`, `---` rules, underlined headings and
backslash escapes, appears as written.

A line break inside a paragraph is kept. Table cells are not wrapped, so a long
cell runs off the page.

## HTML

HTML creation reads headings, `<p>`, `<br>`, `<b>`, `<strong>`, `<i>`, `<em>`,
`<code>`, `<pre>`, `<blockquote>`, and bulleted and numbered lists, whatever
their attributes. Entities are decoded, and the contents of `title`, `style` and
`script` are left out. Styles are not applied, and other tags are removed but
their text remains: the cells of a `<table>` run together.

Source line breaks and indentation inside a paragraph are preserved. The text is
laid out as Markdown, so text that looks like Markdown is formatted: a paragraph
starting with `- ` becomes a bullet, and the asterisks in `2 * 3 * 4` disappear.

Use `<pre>x</pre>` rather than `<pre><code>x</code></pre>`: a `code` tag inside
`pre` is printed as backticks.

## Characters and fonts

The text functions embed a font when the input needs characters beyond
Windows-1252. It covers Latin, Greek, Cyrillic, Hebrew, Arabic and common
symbols, but not Chinese, Japanese, Korean, Indic or Thai text and many emoji.
Missing characters may print as an empty box and disappear from extracted
text even though creation succeeds.

Hebrew and Arabic are drawn left to right without Arabic letter joining.
Italic becomes upright when the embedded font is used.

Plain text uses Helvetica where Windows-1252 is enough, and interprets no
markup.

## Images

`from_images/2` takes a list of JPEG and PNG binaries and puts each on its own
page, in list order:

```elixir
["page1.jpg", "page2.png"]
|> Enum.map(&File.read!/1)
|> Editor.from_images!(page_size: :a4)
|> Editor.save!("scans.pdf")
|> Editor.close()
```

Every page has the size given by `:page_size`. Each image is scaled, up or
down and keeping its proportions, until it fills the area inside the four
margins in one direction, and is centered in that area. With the defaults, a
landscape photo therefore lies across the middle of a Letter page with an
inch of white on either side and more above and below.

Pages are not sized to their images. To make a page that matches a single
image, give a page size in points computed from its pixel size and the
resolution you want it to have, with every margin set to zero. At 300 dots
per inch, a 2480 × 3508 pixel scan is 595.2 × 841.92 points:

```elixir
scan = File.read!("scan.png")

editor =
  Editor.from_images!([scan],
    page_size: {2480 * 72 / 300, 3508 * 72 / 300},
    margin_top: 0,
    margin_bottom: 0,
    margin_left: 0,
    margin_right: 0
  )

Editor.save!(editor, "scan.pdf")
Editor.close(editor)
```

Because one page size applies to the whole list, images of different shapes
in one call cannot each fill their page. To size each page to its image, use
`PdfElixide.Builder.page/2` and `PdfElixide.Builder.image_in_rect/4`; see
[Building documents](building-documents.md).

A JPEG is embedded without re-encoding, so it keeps its quality and size. A
PNG is decoded and its pixels stored losslessly, so an 8-bit PNG keeps every
pixel exactly. Transparency is kept, 16-bit channels are reduced to 8 bits,
and color profiles and gamma are ignored. GIF, WebP, TIFF, HEIC and other
formats are refused, and so are damaged and very large images;
`PdfElixide.Editor.from_images/2` lists the errors and size limits.

An EXIF orientation tag is not applied: each image is placed the way its
pixels are stored. Phones and cameras often store a photo sideways and record
its rotation in that tag, so such a photo comes out sideways, upside down or
mirrored, and is laid out by its stored shape. Rotate the pixels first with a
tool that applies the tag, such as `magick photo.jpg -auto-orient upright.jpg`.

CMYK JPEGs are embedded without color correction, so most of them, including
those from Photoshop and ImageMagick, come out with inverted colors. Convert
them to RGB first.

## Page layout

The three text functions accept page size, margins, font size and line spacing.
See `t:PdfElixide.Editor.create_opts/0` for defaults and validation.
`from_images/2` accepts page size and all four margins; see
`t:PdfElixide.Editor.image_create_opts/0`.

A custom page must leave enough vertical room for at least two lines and some
width between the side margins. Invalid layouts raise `ArgumentError` before the
document is created.
