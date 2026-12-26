# Forms

`PdfElixide.Form.fields/1` reads a PDF's AcroForm fields, from a read-only
`PdfElixide.Document` or from a mutable `PdfElixide.Editor` alike. Writing needs
an editor, since a document cannot be changed.

An **encrypted** document needs its password either way: `fields/1` reads one
through a document opened with `PdfElixide.Document.open/2`'s `:password`, and
fills through an editor opened with `PdfElixide.Editor.open/2`'s. The
[Encryption](encryption.md) guide has the workflow.

```elixir
alias PdfElixide.Document
alias PdfElixide.Editor
alias PdfElixide.Form

doc = Document.open!("path/to/form.pdf")

Form.fields!(doc)
#=> [%PdfElixide.Form.Field.Text{name: "full_name", kind: :single_line, value: "John Doe", …},
#    %PdfElixide.Form.Field.Button{name: "subscribe", kind: :check_box, value: true, …},
#    %PdfElixide.Form.Field.Choice{name: "country", kind: :list_box, value: nil, …}]
```

The read-only examples below reuse this `doc` unless they open their own; close
it after the last one.

## Fields and their values

A field comes back as one struct per field type, so the type is what you match
on: `PdfElixide.Form.Field.Text` (`/Tx`), `.Button` (`/Btn` — push buttons,
check boxes and radio groups), `.Choice` (`/Ch`), and `.Unknown` for a field
with no recognized type, which includes the grouping parents a nested form
reports. `PdfElixide.Form.Field` is the umbrella defining the union. Which
widget a button or choice field is, the struct's `:kind` says — see below.

All field structs share the following fields. `:name` is the fully qualified
name, dotted for a field nested under a parent — `"person.first"`, not `"first"`
— and is what every other function here addresses it by. `:value` is a plain
term: a string, `true`/`false`, a list of strings, or `nil` for a field carrying
no value. `:default_value` is the reset value the field itself declares, in the
same shapes — not always what a viewer's reset would restore, for the reason
[What a nested field inherits](#what-a-nested-field-inherits) gives. `:tooltip`
is the text a viewer shows on hover, and `:rect` the box the field occupies on
the page. `:flags` is described under
[Field kinds and flags](#field-kinds-and-flags) below, along with the `:kind`
the first three also carry; the rest of the metadata is under
[What else a field reports](#what-else-a-field-reports).

`t:PdfElixide.Form.Field.value/0` is both what a field reports and what
`PdfElixide.Form.put_value/3` accepts. Anything else raises `ArgumentError`, so
a value read from one form can be written to another. Button fields are the
exception described below.

For one field there is no need to walk the list. `PdfElixide.Form.field/2`
returns the struct and `PdfElixide.Form.value/2` just its value, from either
source:

```elixir
Form.value!(doc, "full_name")
#=> "John Doe"

Form.field(doc, "country")
#=> {:ok, %PdfElixide.Form.Field.Choice{name: "country", kind: :list_box, value: nil, …}}
```

**`{:ok, nil}` and `:not_found` are different answers.** A field that exists but
carries no value is `{:ok, nil}`; a name the form does not carry is
`{:error, %PdfElixide.Error{reason: :not_found}}`, from `field/2` and `value/2`
as much as from `put_value/3`. The bang variants raise it instead.

### Field hierarchy errors

Functions that read fields reject a cycle with
`{:error, %PdfElixide.Error{reason: :invalid_pdf}}`; the depth and size caps
return `{:error, %PdfElixide.Error{reason: :unsupported}}`. An unreadable field
object is different: ordinary form reads step over it and return the fields they
could reach, so a successful list can still be partial. Signature reads are
stricter; see
[Damaged documents are refused, not stepped over](signatures.md#damaged-documents-are-refused-not-stepped-over).

`PdfElixide.Form.flatten/2` validates the hierarchy when marking a page and
returns the errors above. `PdfElixide.Form.flatten/1` skips hierarchy
validation.

## Field kinds and flags

A field's `/FT` says only that it is a button, a choice field or a text field.
Which *widget* it is — a check box or a radio group, a combo box or a list box —
is decided by bits in its `/Ff` entry, and those bits are what `:kind` reports:

| Struct | `:kind` | Default |
|---|---|---|
| `PdfElixide.Form.Field.Button` | `:check_box`, `:radio`, `:push` | `:check_box` |
| `PdfElixide.Form.Field.Choice` | `:combo_box`, `:list_box` | `:list_box` |
| `PdfElixide.Form.Field.Text` | `:single_line`, `:multiline` | `:single_line` |

```elixir
case Form.field!(doc, "subscribe") do
  %Form.Field.Button{kind: :check_box, value: checked?} -> checked?
  %Form.Field.Button{kind: :radio, value: selected} -> selected
  %Form.Field.Button{kind: :push} -> nil
end
```

A field declaring no `/Ff` is not unknown. Every bit is clear, producing the
defaults above. Many real forms declare no `/Ff` at all.

A field inherits `/Ff` from its ancestors. A radio-group parent can therefore
supply the flags for kids that carry none, and each kid still reports `:radio`.
[What a nested field inherits](#what-a-nested-field-inherits) below has the
rule and the other inherited keys.

`:flags` carries the whole entry decoded, one boolean per bit the specification
names for that type, plus `:raw` for anything it does not:

```elixir
Form.field!(doc, "notes").flags
#=> %PdfElixide.Form.Field.Text.Flags{multiline: true, password: false,
#     read_only: false, required: false, comb: false, …, raw: 4096}
```

Each type has its own flags struct — `PdfElixide.Form.Field.Text.Flags`,
`.Button.Flags`, `.Choice.Flags` — because the same bit means different things
on different types. `PdfElixide.Form.Field.Unknown` carries
`PdfElixide.Form.Field.Flags`, which holds the three bits every field has:
`:read_only`, `:required` and `:no_export`.

`PdfElixide.Document.Annotation` classifies a widget annotation through its
`:field_type`, and for the three **button** kinds the two surfaces agree — the
reading comes from the same `/Ff` bits. They do not agree beyond that:
`:field_type` collapses combo box and list box into one `{:choice, …}` and draws
no multiline distinction on a text field.

## What else a field reports

Beyond its name, value and flags, a field carries the metadata a form filler
needs to render or validate it. Which keys a struct has depends on its type:

| Key | Text | Button | Choice | Unknown |
|---|:-:|:-:|:-:|:-:|
| `:tooltip`, `:rect`, `:default_value`, `:widgets` | ✓ | ✓ | ✓ | ✓ |
| `:max_length` | ✓ | | | |
| `:alignment` | ✓ | | ✓ | |
| `:options` | | | ✓ | |
| `:on_states` | | ✓ | | |
| `:raw_type` | | | | ✓ |

`:max_length` is the `/MaxLen` cap on how many characters may be entered; `0` is
a declared zero, not an absence. `:alignment` is `:left`, `:center` or `:right`,
and is `nil` both for a field declaring no justification and for one declaring a
value the PDF specification does not define.

`:rect` is the field's box. For a field drawn in several places — a radio group,
or any field appearing on more than one page — it is the first widget's, and a
field with no widget reports `nil`.
Use `:widgets` for each widget's page and box; see
[Where a field is on the page](#where-a-field-is-on-the-page).

`:tooltip` reports `nil` both for absent text and text that could not be
decoded.

`:on_states` lists each non-`Off` appearance state declared by a button's
widgets, in widget order. `[]` means no states were found, including for a field
with no widget. [Check boxes and radio groups](#check-boxes-and-radio-groups)
below shows how to use it.

### Where a field is on the page

`:widgets` contains one `PdfElixide.Form.Field.Widget` per box, in PDF order,
including boxes on different pages. A field with no widgets reports `[]`.

```elixir
for field <- Form.fields!(doc), widget <- field.widgets do
  {field.name, widget.page, widget.rect, widget.on_states}
end
```

`:page` is zero-based. `:rect` uses the same coordinates as the field's own
box, or is `nil` when absent; see [Page geometry](page-geometry.md).

For buttons, `:on_states` lists the widget's non-`Off` appearance states,
letting you distinguish boxes such as `["Yes"]` and `["No"]`. Other field
types report `[]`.

`:page` is `nil` when the widget's page is unknown:

  * No page lists the widget among its annotations, even if the widget names
    a page itself.
  * The widget is written *inline* rather than as an indirect reference, in
    the field or on the page. Its `:rect` is still reported.
  * Its page cannot be read, for example before authentication on some
    encrypted documents.

A widget listed by more than one page reports the first.

On an editor, `:page` reflects the current page order after moves and
deletions. A widget whose page was deleted reports `nil`.

### What a nested field inherits

A nested field inherits its type, `:flags`, `:options`, `:alignment` and
`:max_length` when it has no value of its own for those attributes. Each local
value replaces the inherited one. For example, a field with a maximum length
of 3 keeps that limit under a parent whose limit is 12.

The PDF specification does not require `:options` to be inherited, and readers
differ. This library reports a parent's `/Opt` for a nested field that declares
none, while a strict reader may report no options. Only a field's own `/Opt` is
portable across viewers.

`:value`, `:default_value`, `:on_states` and `:widgets` are not inherited this
way. The first two come from the field's own dictionary; the other two come
from its widgets. A viewer may still inherit a parent's default when resetting
the form.
Read a named parent directly to reach its value; a grouping level with neither
a name nor a type is not reported and its value cannot be reached.

A field stored inline in `/Fields` or `/Kids` reports only its own attributes.
Referenced children still follow the usual inheritance rules.
`PdfElixide.Form.put_value/3` returns
`{:error, %PdfElixide.Error{reason: :unsupported}}` for an inline field.

### A choice field's options

`:options` is what a combo box or list box permits, in the order the PDF lists
them:

```elixir
field = Form.field!(doc, "country")
field.options
#=> ["FR", {"DE", "Germany"}, "IT"]
```

An entry is a plain string when the PDF spells the option as one value, and
`{export, display}` when it spells it as a pair. This API reads and writes the
export value; the display value is what a viewer shows. `{"DE", "Germany"}` is
therefore one option, not two.

```elixir
# Every value this field will accept, whichever way each option is spelled.
Enum.map(field.options, fn
  {export, _display} -> export
  export -> export
end)
```

`nil` means the field declares no options at all; `[]` means it declares an
empty list. An entry the PDF spells as neither a string, a name nor a pair is
skipped, and the options around it are still reported.

Options follow the inheritance rules above.

`PdfElixide.Document.Annotation` also reports a widget's options, but as export
values only — `["FR", "DE", "IT"]` for the field above. A field's `:options` is
the one that keeps the display text.

## Check boxes and radio groups

`:kind` tells the two apart, per [Field kinds and flags](#field-kinds-and-flags)
above. What follows applies to both, and to producing a value rather than
reading one — writing one back with `PdfElixide.Form.put_value/3`, or exporting
one with `PdfElixide.Form.export/3`.

**`true` checks a box, whatever its on-state is called.** `put_value/3` writes the
one on-state the field's widgets declare, or `/Yes` when they declare none, and
`false` or `nil` writes `/Off`.

**A string selects a state by name**, which is how a radio group is set. It has to
be one of the field's `:on_states`, or an export value from its options:

```elixir
Form.field!(editor, "plan").on_states
#=> ["Basic", "Premium"]

Form.put_value!(editor, "plan", "Premium")
```

A value that selects nothing is refused with
`{:error, %PdfElixide.Error{reason: :unsupported}}` and changes nothing: a name
the field does not have, `true` on a field with several on-states, or a list. A
field with an empty `:on_states` declares nothing to check against, so any name is
accepted.

**Reading loses the difference between `/Yes` and `/On`.** Both read as `true`,
and any other name reads as a string. Writing `true` back is still right, because
it picks the state the box declares. An export is the exception: `export/3` writes
`Yes` for either, so data exported from one copy of a form may not match an `/On`
box in another. Check `:on_states` before exchanging such data.

## Filling a form

Open the file as an editor, write values, then save. Form-writing calls
return the same mutable handle: earlier bindings see later edits too. Reopen
the source when you need an independent editor. Filling and saving compose as
a pipeline:

```elixir
editor = Editor.open!("path/to/form.pdf")

try do
  editor
  |> Form.put_value!("full_name", "Jane Doe")
  |> Form.put_value!("subscribe", true)
  |> Editor.save!("path/to/filled.pdf")

  :ok
after
  Editor.close(editor)
end

#=> :ok
```

The values are the plain terms `PdfElixide.Form.fields/1` returns — no wrapper
or tag. Fields are addressed by name, and only existing fields can be written.
An unknown name is an error; this API cannot add fields. To make a new form,
see [Form fields](building-documents.md#form-fields). The
[Concurrency](concurrency.md) guide covers sharing editors across processes.

### Handling returned errors

Non-bang form-writing functions return `{:ok, editor}` or
`{:error, %PdfElixide.Error{}}`. Use `with/1` to stop at the first error:

```elixir
with {:ok, editor} <- Editor.open("path/to/form.pdf") do
  try do
    with {:ok, editor} <- Form.put_values(editor, %{"full_name" => "Jane Doe"}),
         {:ok, _editor} <- Editor.save(editor, "path/to/filled.pdf") do
      :ok
    end
  after
    Editor.close(editor)
  end
end

#=> :ok
```

### Text a field cannot hold

Text starting with `"þÿ"`, `"ÿþ"` or `"ï»¿"` would be read back as different
characters, since a reader takes those for a byte-order mark. Writing it raises
`ArgumentError`. The same rule applies to the names, values, options, captions
and tooltips of fields made with `PdfElixide.Builder`.

## Several fields at once

`PdfElixide.Form.put_values/2` takes a map with string keys, or a list of
`{name, value}` pairs, and **validates all of them before it writes any**:
unknown names, duplicates, names that are not strings and values outside
`t:PdfElixide.Form.Field.value/0` are all caught up front.

The examples from here through [Saving](#saving) reuse the `editor` opened
below; close it after the incremental-save example.

```elixir
editor = Editor.open!("path/to/form.pdf")

{:ok, editor} = Form.put_values(editor, %{"full_name" => "Jane Doe", "subscribe" => true})

# A list when the order matters — a map is applied in `Enum` order, which is unspecified.
{:ok, editor} = Form.put_values(editor, [{"full_name", "Jane Doe"}, {"country", ["FR"]}])
```

An unexpected runtime failure during application may leave earlier writes
applied. The batch holds the editor exclusively; see
[Concurrency](concurrency.md) for visibility to other processes.

`PdfElixide.Form.update_value/3` transforms a field in place, handing `fun` the
current value and writing back whatever it returns:

```elixir
{:ok, editor} = Form.update_value(editor, "full_name", &String.upcase/1)

# A field carrying no value hands `fun` a nil.
{:ok, editor} =
  Form.update_value(editor, "country", fn
    nil -> ["FR"]
    other -> other
  end)
```

This is not an atomic read-modify-write; see the [Concurrency](concurrency.md)
guide.

## Saving

Nothing is written until `PdfElixide.Editor.save/3` writes a file or
`PdfElixide.Editor.to_binary/2` hands back the bytes, and neither consumes the
editor: keep editing and write again. `PdfElixide.Editor.close/1` **discards
unsaved edits**, so write before you close.

```elixir
{:ok, editor} = Editor.save(editor, "path/to/filled.pdf")
{:ok, bytes} = Editor.to_binary(editor)
```

Both accept `t:PdfElixide.Editor.save_opts/0`, including `:encryption` (see
[Encryption](encryption.md)) and `:incremental`. An incremental save appends
field values and document information while retaining the original AcroForm
structure:

```elixir
{:ok, editor} = Editor.save(editor, "path/to/filled.pdf", incremental: true)
:ok = Editor.close(editor)
```

Other pending changes, including flatten marks, require a full rewrite. See
[Saving edits](editing.md#saving-edits) for all incremental-save restrictions.

### How a saved value is displayed

Saving redraws a field you set, so viewers show the new value. A value the
field's font cannot show is saved without a drawing: a viewer that draws fields
itself shows it, and others leave the box blank.
[The warnings](#check-the-warnings) name the character.

## Exporting field data

`PdfElixide.Form.export/3` hands the form's values back on their own, as FDF or
XFDF bytes, so filled data can go somewhere the PDF around it is not needed — a
batch process, a web form, another document.

```elixir
editor = Editor.open!("path/to/form.pdf")

try do
  editor
  |> Form.put_value!("full_name", "Jane Doe")
  |> Form.put_value!("subscribe", true)

  File.write!("path/to/data.xfdf", Form.export!(editor, :xfdf))
after
  Editor.close(editor)
end
```

It reads from either source, like `PdfElixide.Form.fields/1`. From an editor it
includes values written but **not yet saved**, so filling and exporting need no
write in between; from a document it reports what the file holds.

```elixir
export_doc = Document.open!("path/to/form.pdf")

try do
  Form.export!(export_doc, :fdf)
after
  Document.close(export_doc)
end
```

What comes out is exactly what `PdfElixide.Form.fields/1` reports for the same
source, under the same fully qualified names — `person.first`, not `first`. That
is also the limit: an `/On` check box is exported as `Yes`, per
[Check boxes and radio groups](#check-boxes-and-radio-groups) above.

### Which format

`:fdf` is the binary Forms Data Format of ISO 32000-1 §12.7.7. `:xfdf` is its
XML counterpart. Both name every field and carry its value; they differ in what
they can carry faithfully.

Both carry any text. FDF is what older form tools read; XFDF is the easier one to
parse or build outside a PDF tool.

**XFDF replaces characters that XML forbids.** `NUL`, the rest of
`0x01`–`0x1F` apart from tab, newline and carriage return, and
`U+FFFE`/`U+FFFF` come out as `U+FFFD`, in names as well as values. FDF writes
them as they are. A `:file_spec` carrying one raises in both formats, since you
supplied it and can fix it.

One XFDF shape to know before parsing it back: a field whose value is the empty
string emits no `<value>` element, which is what a field with no value emits
too. FDF keeps the distinction. A multi-select field emits one `<value>` element
for each selected value.

### Naming the source file

`:file_spec` writes the name of the PDF the data came from into the output, so a
reader opening the exported file can pair the two:

```elixir
Form.export!(doc, :fdf, file_spec: "form.pdf")
#=> "%FDF-1.2\n…/F (form.pdf)…"

Form.export!(doc, :xfdf, file_spec: "form.pdf")
#=> ~s(…<f href="form.pdf"/>…)
```

It is a label carried in the exported bytes, not a path this library reads or
writes, and nothing fills it in from the handle.

### What is left out, and what is not

Signature fields are omitted, in both formats and from both sources, exactly as
`PdfElixide.Form.fields/1` omits them.

A field flagged **NoExport** is *not* omitted. The PDF specification defines
that flag for submit-form actions, and this API exports every field it reports.
`:no_export` on the field's flags struct is what identifies them:

```elixir
Form.fields!(doc) |> Enum.reject(& &1.flags.no_export)

:ok = Document.close(doc)
```

### There is no import

Nothing here reads FDF or XFDF back. `PdfElixide.Form.put_values/2` is how data
comes into a form.

## Flattening

Flattening draws a field's appearance into the page content and takes the
interactive field away, so the written PDF shows the filled values but can no
longer be edited. `PdfElixide.Form.flatten/1` covers the whole document,
`PdfElixide.Form.flatten/2` one page. The flattening examples reuse the
`editor` opened here; close it after reading the warnings.

```elixir
editor = Editor.open!("path/to/form.pdf")

editor
|> Form.put_value!("full_name", "Jane Roe")
|> Form.flatten!()
|> Editor.to_binary!()
```

`PdfElixide.Editor.flatten_annotations/1` is the same idea for annotations —
notes, highlights, stamps — and is a separate mark from the form one.

**Nothing happens until the next full write.** Both calls only *mark* what to
flatten; the drawing happens inside `PdfElixide.Editor.save/3` or
`PdfElixide.Editor.to_binary/2`. Until then `PdfElixide.Form.fields/1` still
reports every field, because the editor is unchanged — what changes is the file
you write. `PdfElixide.Editor.modified?/1` does go true at mark time.

**An incremental save is refused once a page is marked**, so filling and
flattening in one session means writing a full rewrite; see
[Saving edits](editing.md#saving-edits).

**A mark cannot be removed, and it applies to every later write.** There is no
unflatten; reopen the source if you need an unflattened document. Writing twice
gives you two flattened files.

**A signed document is not flattened by default**, because that invalidates its
signatures: the write is refused. See
[Signed documents](editing.md#signed-documents).

**What is drawn is the field's appearance.** A field you set, or one that has no
appearance, is drawn from its value with the field's own font size and color, and
a password field is drawn as asterisks. Any other appearance is copied as it is,
even if it shows an older value than the field holds. Hidden fields are skipped.

**Characters outside Windows-1252 cannot be drawn**, unless the appearance
already shows them. Cyrillic, Greek and Chinese text are examples.

**A redaction on the same page wins.** Flattened text inside a redacted region
is removed with the rest, on the same editor; see
[Keeping annotation appearances](redaction.md#keeping-annotation-appearances).

### What each one leaves behind

`PdfElixide.Form.flatten/1` removes the document's AcroForm outright.
`PdfElixide.Form.flatten/2` keeps it, rebuilt to hold only the fields that still
have a widget on a page you left alone. A field whose widgets do not say which
page they are on is kept by a partial flatten regardless of the selected page.
**`PdfElixide.Form.flatten/1` takes any signature field with the AcroForm**, so
a signed document comes back unsigned — the signature dictionary is still in the
file, but nothing points at it. `flatten/2` keeps a signature field whose
widgets are not on a page you flattened. Any non-incremental write invalidates a
signature whether or not it also removes the field.

Both remove form-field widgets from a page's annotations while leaving notes,
links, and highlights unchanged. In hand-built PDFs, however, an annotation
written *inline* in `/Annots` rather than as an indirect reference is silently
dropped regardless of type.

`PdfElixide.Editor.flatten_annotations/1` is the other way round: it removes the
annotations it can draw, and leaves form widgets and annotations without an
appearance in place. Both can be used on the same page.

### Check the warnings

`PdfElixide.Editor.flatten_warnings/1` reports what a write could not draw. Read
the list after the write you care about: each full write starts it over, apart
from the entries starting with `field 'NAME'`, which follow the values and marks
the editor holds now.

```elixir
{:ok, bytes} = editor |> Form.flatten!() |> Editor.to_binary()

for warning <- Editor.flatten_warnings!(editor) do
  Logger.warning("flatten: #{warning}")
end

:ok = Editor.close(editor)
```

**An empty list does not guarantee faithful output.** Inline annotations and
widgets whose appearance streams cannot be loaded can be lost without a warning.

Reported cases include:

  * **A value holds a character the field's font cannot show.** The field keeps
    its previous appearance, or is drawn with substitute characters when it has
    none. The warning names the character or the field. Leave the field
    unflattened, or draw the text yourself.
  * **A value could not be drawn into its appearance.** One of the field's
    widgets does not carry the field's name. Save the document, open the result
    and flatten that instead.
  * **A field shares its name with another widget.** Its value may be drawn on
    that widget too. Saving first avoids this as well.
  * **A field with no appearance stream that could not be given one.** The
    warning names the field, which is removed without being drawn.
  * **A calculated field was not recomputed.** This library runs no scripts, so a
    total still shows the value it had. Set it yourself.
  * **An XFA form left as it was** after a per-page flatten, whose XFA data may
    still reference widgets that are now gone.

## Signature fields

A signature field (`/FT /Sig`) is not a fillable field, and this API does not
have one: `PdfElixide.Form.fields/1` omits it, and `PdfElixide.Form.field/2`,
`PdfElixide.Form.value/2` and `PdfElixide.Form.put_value/3` all answer
`{:error, %PdfElixide.Error{reason: :not_found}}` for its name, the same result
as an unknown field name. `PdfElixide.Form.put_values/2` reports it the same
way, and writes none of the batch.

A signature's `/V` is a signature dictionary rather than a form value. This API
never writes over it; doing so — with `nil` included — would replace that
dictionary and silently remove the signature.

Flattening is the exception: `PdfElixide.Form.flatten/1` removes the whole
AcroForm and a signature field goes with it, as [Flattening](#flattening) above
describes.

This holds for a field whose `/FT` is declared on an ancestor rather than on the
field itself, which the PDF specification permits.

Reading the signatures themselves is a separate capability, and
`PdfElixide.Signature` is where it lives. The [Signatures](signatures.md)
guide covers listing, byte verification, certificates, timestamps, and damaged
documents that signature reads reject but field reads tolerate.
