defmodule PdfElixide.Document.Annotation do
  @moduledoc """
  A single annotation on a PDF page — a link, sticky note, highlight, form
  widget, stamp, and so on — with its zero-based `:page` index.

  Obtain annotations with `PdfElixide.Document.annotations/1` (whole document) or
  `PdfElixide.Document.annotations/2` (a single page).

  `:subtype` is the parsed annotation kind as an atom (`:link`, `:text`,
  `:highlight`, `:widget`, `:three_d`, `:unknown`, …); `:raw_subtype` preserves
  the original `/Subtype` name, which is useful when `:subtype` is `:unknown`.
  `:rect` is the annotation's bounding box as a `PdfElixide.Geometry.Rect`.

  Several fields are populated only for particular subtypes:

    * `:destination` / `:action` — `:link` annotations (where the link points).
    * `:quad_points` — text-markup annotations (`:highlight`, `:underline`,
      `:squiggly`, `:strike_out`); each quad is a list of eight numbers.
    * `:field_type`, `:field_name`, `:field_value`, `:default_value`,
      `:field_flags`, `:options`, `:appearance_state` — `:widget` (form field)
      annotations. For richer form-field access see `PdfElixide.Form`.
      `:field_name` is partial or `nil` for a separate widget; use a form
      field's `:widgets` for positions under its full name.

  `:color` and `:interior_color` are decoded from the raw `/C` and `/IC`
  component arrays into a `PdfElixide.Color` struct (see `t:color/0`).

  Float fields follow the "Unbounded values" rule in
  `PdfElixide.Geometry.Rect`.
  """
  alias PdfElixide.Color
  alias PdfElixide.Document.Annotation
  alias PdfElixide.Document.Annotation.Flags
  alias PdfElixide.Geometry.Rect

  @typedoc """
  Where a link annotation points.

    * `{:named, name}` — a named destination (unresolved name string).
    * `{:explicit, page, fit_type, params}` — the target page, a fit type
      (`"XYZ"`, `"Fit"`, `"FitH"`, …), and its numeric parameters in order. A
      `nil` parameter leaves that part of the view unchanged. `page` is a
      zero-based index when the destination names its page by number, but the
      page object's number when it names the page by reference, as a link
      within the same document usually does.
  """
  @type destination ::
          {:named, String.t()}
          | {:explicit, page :: non_neg_integer(), fit_type :: String.t(),
             params :: [float() | nil]}

  @typedoc """
  A link annotation's action.

    * `{:uri, url}` — open a web URL.
    * `{:goto, destination}` — jump to a destination in this document.
    * `{:goto_remote, file, destination | nil}` — jump into another file.
    * `{:launch, file | nil}` — open a file or start an application.
    * `{:named, name}` — a viewer command such as `"NextPage"`.
    * `{:javascript, script}` — run a script.
    * `{:submit_form, url | nil}` — send the form's data to a URL.
    * `{:other, action_type}` — any other action, carrying its `/S` name.

  Every value is what the document says. Treat a file name, URL or script from
  an untrusted document as untrusted input.
  """
  @type action ::
          {:uri, String.t()}
          | {:goto, destination()}
          | {:goto_remote, file :: String.t(), destination() | nil}
          | {:launch, file :: String.t() | nil}
          | {:named, String.t()}
          | {:javascript, script :: String.t()}
          | {:submit_form, url :: String.t() | nil}
          | {:other, action_type :: String.t()}

  @typedoc """
  A widget form field's type.

    * `:text`, `:button`, `:signature`, `:unknown` — bare kinds. `:button` is a
      push button specifically.
    * `{:checkbox, checked?}` — a checkbox and whether it is checked.
    * `{:radio, selected | nil}` — a radio button and its selected value, read
      from the widget's appearance state.
    * `{:choice, options, selected | nil}` — a dropdown/list and its choices.

  Which of the three button kinds a `/Btn` widget is comes from its `/Ff` bits,
  the same reading `PdfElixide.Form.Field.Button`'s `:kind` reports, so a field
  reached through either surface is classified the same way. `:field_flags`
  carries the undecoded entry; `PdfElixide.Form` decodes it.
  """
  @type field_type ::
          :text
          | :button
          | :signature
          | :unknown
          | {:checkbox, boolean()}
          | {:radio, String.t() | nil}
          | {:choice, [String.t()], String.t() | nil}

  @typedoc """
  An annotation color, decoded from the raw `/C` (or `/IC`) component array by
  its length:

    * `%PdfElixide.Color.Gray{}` — one component (DeviceGray).
    * `%PdfElixide.Color.RGB{}` — three components (DeviceRGB).
    * `%PdfElixide.Color.CMYK{}` — four components (DeviceCMYK).
    * `%PdfElixide.Color.Unknown{}` — any other length, kept in full.

  Component values follow "Component range" in `PdfElixide.Color`.

  The colorspace is inferred from the component count, because the array itself
  carries none. That inference can be wrong — a one-component `/C` in a
  Separation space reads as `%PdfElixide.Color.Gray{}` even though the value is
  a tint, not an intensity.

  A `nil` field means either that the entry is absent or that it is an empty
  array; those two cases are not distinguished.
  """
  @type color :: Color.t()

  @enforce_keys [
    :page,
    :subtype,
    :raw_subtype,
    :contents,
    :rect,
    :author,
    :subject,
    :creation_date,
    :modification_date,
    :destination,
    :action,
    :quad_points,
    :color,
    :interior_color,
    :opacity,
    :flags,
    :border,
    :field_type,
    :field_name,
    :field_value,
    :default_value,
    :field_flags,
    :options,
    :appearance_state
  ]

  defstruct @enforce_keys

  @type t :: %__MODULE__{
          page: non_neg_integer(),
          subtype: atom(),
          raw_subtype: String.t() | nil,
          contents: String.t() | nil,
          rect: Rect.t() | nil,
          author: String.t() | nil,
          subject: String.t() | nil,
          creation_date: String.t() | nil,
          modification_date: String.t() | nil,
          destination: destination() | nil,
          action: action() | nil,
          quad_points: [[float()]] | nil,
          color: color() | nil,
          interior_color: color() | nil,
          opacity: float() | nil,
          flags: Flags.t(),
          border: [float()] | nil,
          field_type: field_type() | nil,
          field_name: String.t() | nil,
          field_value: String.t() | nil,
          default_value: String.t() | nil,
          field_flags: non_neg_integer() | nil,
          options: [String.t()] | nil,
          appearance_state: String.t() | nil
        }

  @doc false
  @spec from_nif(map()) :: t()
  def from_nif(%{
        page: page,
        subtype: subtype,
        raw_subtype: raw_subtype,
        contents: contents,
        rect: rect,
        author: author,
        subject: subject,
        creation_date: creation_date,
        modification_date: modification_date,
        destination: destination,
        action: action,
        quad_points: quad_points,
        color: color,
        interior_color: interior_color,
        opacity: opacity,
        flags: flags,
        border: border,
        field_type: field_type,
        field_name: field_name,
        field_value: field_value,
        default_value: default_value,
        field_flags: field_flags,
        options: options,
        appearance_state: appearance_state
      }) do
    %__MODULE__{
      page: page,
      subtype: subtype,
      raw_subtype: raw_subtype,
      contents: contents,
      rect: rect,
      author: author,
      subject: subject,
      creation_date: creation_date,
      modification_date: modification_date,
      destination: destination,
      action: action,
      quad_points: quad_points,
      color: color,
      interior_color: interior_color,
      opacity: opacity,
      flags: flags,
      border: border,
      field_type: field_type,
      field_name: field_name,
      field_value: field_value,
      default_value: default_value,
      field_flags: field_flags,
      options: options,
      appearance_state: appearance_state
    }
  end

  defimpl Inspect do
    import Inspect.Algebra

    def inspect(%Annotation{page: page, subtype: subtype}, _opts) do
      concat([
        "#PdfElixide.Document.Annotation<p",
        to_string(page),
        " ",
        inspect(subtype),
        ">"
      ])
    end
  end
end
