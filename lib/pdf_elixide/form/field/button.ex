defmodule PdfElixide.Form.Field.Button do
  @moduledoc """
  A button field (`/FT /Btn`) — push buttons, check boxes and radio groups.

  `:kind` says which of the three it is, read from the `/Ff` bits `:flags`
  decodes.

  `:value` is `true`/`false` for the conventional `/Yes`, `/On` and `/No`,
  `/Off` states, a custom on-state name (e.g. `/Export1`) as its bare string, or
  `nil` when the field carries no `/V`. See `t:PdfElixide.Form.Field.value/0` for
  what a malformed one can put here. A `:push` button holds no value at all.

  `:on_states` lists each non-`Off` appearance state declared by the field's
  widgets, once and in widget order. `[]` means no state was found.
  `PdfElixide.Form.Field.Widget` reports each box's states separately.

  `PdfElixide.Form.put_value/3` can write only `/Yes` and `/Off`, so writing a
  button's value back is not always faithful. See
  [Check boxes and radio groups](guides/forms.md#check-boxes-and-radio-groups)
  before round-tripping one. See `PdfElixide.Form.Field` for how fields are
  named and what every struct carries.
  """
  alias PdfElixide.Form.Field
  alias PdfElixide.Geometry.Rect

  @enforce_keys [
    :name,
    :kind,
    :value,
    :default_value,
    :flags,
    :tooltip,
    :rect,
    :on_states,
    :widgets
  ]

  defstruct @enforce_keys

  @typedoc """
  Which kind of button the field is.

    * `:check_box` — a single box, toggled on and off. The default: this is what
      a button declaring neither of the two bits below is.
    * `:radio` — a group of buttons of which at most one is selected.
    * `:push` — a button that holds no value and acts only through its actions.
  """
  @type kind :: :check_box | :radio | :push

  @type t :: %__MODULE__{
          name: String.t(),
          kind: kind(),
          value: Field.value(),
          default_value: Field.value(),
          flags: PdfElixide.Form.Field.Button.Flags.t(),
          tooltip: String.t() | nil,
          rect: Rect.t() | nil,
          on_states: [String.t()],
          widgets: [Field.Widget.t()]
        }
end
