defmodule PdfElixide.Form.Field.Widget do
  @moduledoc """
  One widget of a form field: a place on a page where the field is drawn.

  Field structs list these under `:widgets`, in PDF order.

    * `:page` — the zero-based index of the page the widget is on, or `nil`
      when unknown. On an editor, it reflects the current page order.
    * `:rect` — the widget's box, in the same coordinates as a field's own
      `:rect`, or `nil` when the widget declares none.
    * `:on_states` — this widget's non-`Off` button appearance states;
      `[]` for other field types.

  [Where a field is on the page](guides/forms.md#where-a-field-is-on-the-page)
  covers reading positions and the cases that report `nil`.
  """
  alias PdfElixide.Geometry.Rect

  @enforce_keys [:page, :rect, :on_states]

  defstruct @enforce_keys

  @type t :: %__MODULE__{
          page: non_neg_integer() | nil,
          rect: Rect.t() | nil,
          on_states: [String.t()]
        }
end
