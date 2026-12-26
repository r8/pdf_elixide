defmodule PdfElixide.FormTest do
  @moduledoc false

  use ExUnit.Case, async: true

  import PdfElixide.Untyped

  alias PdfElixide.Document
  alias PdfElixide.Editor
  alias PdfElixide.Error
  alias PdfElixide.Form
  alias PdfElixide.Form.Field
  alias PdfElixide.Geometry.Rect
  alias PdfElixide.RawPdf
  alias PdfElixide.Signature

  @fixtures Path.join([__DIR__, "..", "fixtures"])
  @form_pdf Path.join(@fixtures, "form.pdf")
  @hierarchical_pdf Path.join(@fixtures, "form_hierarchical.pdf")
  @signature_pdf Path.join(@fixtures, "form_signature.pdf")
  @signature_edge_pdf Path.join(@fixtures, "form_signature_edge.pdf")
  @cyclic_pdf Path.join(@fixtures, "form_cyclic.pdf")
  @flags_pdf Path.join(@fixtures, "form_flags.pdf")
  @metadata_pdf Path.join(@fixtures, "form_metadata.pdf")
  @on_states_pdf Path.join(@fixtures, "form_on_states.pdf")
  @widgets_pdf Path.join(@fixtures, "form_widgets.pdf")
  @no_form_pdf Path.join(@fixtures, "sample.pdf")
  @flatten_pdf Path.join(@fixtures, "flatten.pdf")
  @stale_pdf Path.join(@fixtures, "form_stale_appearance.pdf")

  # The three `form.pdf` fields, in file order — one per struct the fixture can
  # express, which is every struct but `Unknown`.
  @form_pdf_kinds [Field.Text, Field.Button, Field.Choice]

  defp kinds(fields), do: Enum.map(fields, & &1.__struct__)

  defp on_states(source) do
    for %Field.Button{name: name, on_states: names} <- Form.fields!(source),
        into: %{},
        do: {name, names}
  end

  defp exported_names(fdf) do
    Regex.scan(~r/\/T \(([^)]*)\)/, fdf) |> Enum.map(fn [_, name] -> name end)
  end

  describe "fields/1" do
    test "returns {:ok, []} for a document with no AcroForm" do
      doc = Document.open!(@no_form_pdf)
      assert {:ok, []} = Form.fields(doc)
    end

    test "returns {:ok, fields} with one per-kind struct per AcroForm field" do
      doc = Document.open!(@form_pdf)
      assert {:ok, fields} = Form.fields(doc)
      assert kinds(fields) == @form_pdf_kinds
    end

    test "decodes a text field's name and string value" do
      doc = Document.open!(@form_pdf)
      {:ok, fields} = Form.fields(doc)
      field = Enum.find(fields, &(&1.name == "full_name"))
      assert %Field.Text{value: "John Doe"} = field
    end

    test "decodes a checkbox button's /Yes value as true" do
      doc = Document.open!(@form_pdf)
      {:ok, fields} = Form.fields(doc)
      field = Enum.find(fields, &(&1.name == "subscribe"))
      assert %Field.Button{value: true} = field
    end

    test "represents a field with no /V entry as value: nil" do
      doc = Document.open!(@form_pdf)
      {:ok, fields} = Form.fields(doc)
      field = Enum.find(fields, &(&1.name == "country"))
      assert %Field.Choice{value: nil} = field
    end

    test "works on a document loaded from binary" do
      pdf_bytes = File.read!(@form_pdf)
      doc = Document.from_binary!(pdf_bytes)
      assert {:ok, [_ | _]} = Form.fields(doc)
    end
  end

  describe "fields!/1" do
    test "returns [] for a document with no AcroForm" do
      doc = Document.open!(@no_form_pdf)
      assert Form.fields!(doc) == []
    end

    test "returns the list of fields directly for the form fixture" do
      doc = Document.open!(@form_pdf)
      fields = Form.fields!(doc)
      assert kinds(fields) == @form_pdf_kinds
      assert Enum.map(fields, & &1.name) == ["full_name", "subscribe", "country"]
    end
  end

  describe "fields/1 with %Editor{}" do
    test "returns {:ok, []} for an editor with no AcroForm" do
      editor = Editor.open!(@no_form_pdf)
      assert {:ok, []} = Form.fields(editor)
    end

    test "returns the same per-kind structs a document does" do
      editor = Editor.open!(@form_pdf)
      assert {:ok, fields} = Form.fields(editor)
      assert kinds(fields) == @form_pdf_kinds
    end

    test "decodes a text field's name and string value" do
      editor = Editor.open!(@form_pdf)
      {:ok, fields} = Form.fields(editor)
      field = Enum.find(fields, &(&1.name == "full_name"))
      assert %Field.Text{value: "John Doe"} = field
    end

    test "works on an editor loaded from binary" do
      editor = Editor.from_binary!(File.read!(@form_pdf))
      assert {:ok, [_ | _]} = Form.fields(editor)
    end
  end

  describe "fields!/1 with %Editor{}" do
    test "returns [] for an editor with no AcroForm" do
      editor = Editor.open!(@no_form_pdf)
      assert Form.fields!(editor) == []
    end

    test "returns the list of fields directly for the form fixture" do
      editor = Editor.open!(@form_pdf)
      assert kinds(Form.fields!(editor)) == @form_pdf_kinds
    end
  end

  describe "field/2" do
    test "returns the named field from a %Document{}" do
      doc = Document.open!(@form_pdf)

      assert {:ok, %Field.Text{name: "full_name", value: "John Doe"}} =
               Form.field(doc, "full_name")
    end

    test "returns the named field from an %Editor{}" do
      editor = Editor.open!(@form_pdf)
      assert {:ok, %Field.Button{name: "subscribe"}} = Form.field(editor, "subscribe")
    end

    test "sees a value set on the editor" do
      editor = Editor.open!(@form_pdf)
      Form.put_value!(editor, "full_name", "Jane Doe")
      assert {:ok, %Field.Text{value: "Jane Doe"}} = Form.field(editor, "full_name")
    end

    test "reports an unknown field name as :not_found" do
      doc = Document.open!(@form_pdf)
      assert {:error, %Error{reason: :not_found}} = Form.field(doc, "no_such_field")
    end

    test "reports :not_found for a document with no AcroForm" do
      doc = Document.open!(@no_form_pdf)
      assert {:error, %Error{reason: :not_found}} = Form.field(doc, "full_name")
    end

    test "raises FunctionClauseError for a name that is not a binary" do
      doc = Document.open!(@form_pdf)
      assert_raise FunctionClauseError, fn -> Form.field(doc, untyped(:full_name)) end
    end
  end

  describe "field!/2" do
    test "returns the field directly" do
      doc = Document.open!(@form_pdf)
      assert %Field.Choice{name: "country"} = Form.field!(doc, "country")
    end

    test "raises for an unknown field name" do
      doc = Document.open!(@form_pdf)
      assert_raise Error, fn -> Form.field!(doc, "no_such_field") end
    end
  end

  describe "value/2" do
    test "returns the value of the named field as a plain term" do
      doc = Document.open!(@form_pdf)
      assert {:ok, "John Doe"} = Form.value(doc, "full_name")
      assert {:ok, true} = Form.value(doc, "subscribe")
    end

    test "answers {:ok, nil} for a field with no /V entry" do
      doc = Document.open!(@form_pdf)

      # Asserted beside the :not_found case below: a field that exists but
      # carries no value must stay distinguishable from a name that is not in
      # the form.
      assert {:ok, nil} = Form.value(doc, "country")
      assert {:error, %Error{reason: :not_found}} = Form.value(doc, "no_such_field")
    end

    test "reads from an %Editor{} too" do
      editor = Editor.open!(@form_pdf)
      assert {:ok, "John Doe"} = Form.value(editor, "full_name")
    end
  end

  describe "value!/2" do
    test "returns the value directly" do
      doc = Document.open!(@form_pdf)
      assert Form.value!(doc, "full_name") == "John Doe"
      assert Form.value!(doc, "country") == nil
    end

    test "raises for an unknown field name" do
      doc = Document.open!(@form_pdf)
      assert_raise Error, fn -> Form.value!(doc, "no_such_field") end
    end
  end

  describe "export/3" do
    test "writes an FDF carrying every field fields/1 reports" do
      doc = Document.open!(@form_pdf)
      assert {:ok, fdf} = Form.export(doc, :fdf)

      assert fdf =~ "%FDF-1.2"
      assert fdf =~ "%%EOF"
      assert fdf =~ "/T (full_name) /V (John Doe)"
      assert fdf =~ "/T (subscribe) /V /Yes"
    end

    test "omits /V for a field carrying no value" do
      doc = Document.open!(@form_pdf)
      fdf = Form.export!(doc, :fdf)

      assert fdf =~ "/T (country)"
      refute fdf =~ "/T (country) /V"
    end

    test "writes an XFDF carrying the same fields" do
      doc = Document.open!(@form_pdf)
      xfdf = Form.export!(doc, :xfdf)

      assert xfdf =~ ~s(<?xml version="1.0" encoding="UTF-8"?>)
      assert xfdf =~ ~s(<xfdf xmlns="http://ns.adobe.com/xfdf/")
      assert xfdf =~ ~s(<field name="full_name">)
      assert xfdf =~ "<value>John Doe</value>"
      assert xfdf =~ ~s(<field name="subscribe">)
      assert xfdf =~ "<value>Yes</value>"
    end

    test "names a nested field by its fully qualified name" do
      doc = Document.open!(@hierarchical_pdf)
      fdf = Form.export!(doc, :fdf)

      assert fdf =~ "/T (person.first) /V (Jane)"
      assert fdf =~ "/T (person.last) /V (Doe)"
      refute fdf =~ "/T (first)"
    end

    test "omits a signature field, in both formats" do
      doc = Document.open!(@signature_pdf)

      assert fdf = Form.export!(doc, :fdf)
      assert fdf =~ "signer_name"
      refute fdf =~ "signature"

      assert xfdf = Form.export!(doc, :xfdf)
      assert xfdf =~ "signer_name"
      refute xfdf =~ "signature"
    end

    test "omits a signature field typed on an ancestor" do
      doc = Document.open!(@signature_edge_pdf)

      # A list comparison exposes the fixture's duplicate `shadowed` name.
      assert exported_names(Form.export!(doc, :fdf)) == ["inherited.typed", "shadowed", "plain"]
    end

    test "exports exactly the names fields/1 reports, from either source" do
      for fixture <- [@form_pdf, @signature_pdf, @signature_edge_pdf, @hierarchical_pdf],
          source <- [Document.open!(fixture), Editor.open!(fixture)] do
        names = Form.fields!(source) |> Enum.map(& &1.name)

        assert exported_names(Form.export!(source, :fdf)) == names, fixture
      end
    end

    test "exports an empty field list for a document with no AcroForm" do
      doc = Document.open!(@no_form_pdf)

      assert {:ok, fdf} = Form.export(doc, :fdf)
      assert fdf =~ "/Fields [\n]"
      refute fdf =~ "/T ("
    end

    test "refuses a cyclic field tree" do
      doc = Document.open!(@cyclic_pdf)

      for format <- [:fdf, :xfdf] do
        assert {:error, %Error{reason: :invalid_pdf}} = Form.export(doc, format)
      end
    end

    test "writes no file spec by default and one when asked" do
      doc = Document.open!(@form_pdf)

      refute Form.export!(doc, :fdf) =~ "/F ("
      assert Form.export!(doc, :fdf, file_spec: "form.pdf") =~ "/F (form.pdf)"

      refute Form.export!(doc, :xfdf) =~ "<f href="
      assert Form.export!(doc, :xfdf, file_spec: "form.pdf") =~ ~s(<f href="form.pdf"/>)
    end

    test "raises for an unrecognized format" do
      doc = Document.open!(@form_pdf)

      assert_raise ArgumentError, ~r/:pdf/, fn -> Form.export(doc, :pdf) end
    end

    test "raises for a :file_spec that is not a UTF-8 string" do
      doc = Document.open!(@form_pdf)

      for spec <- [123, <<0xFF>>] do
        assert_raise ArgumentError, ~r/:file_spec/, fn ->
          Form.export(doc, :fdf, file_spec: spec)
        end
      end
    end

    test "raises for a :file_spec holding a character XML forbids" do
      doc = Document.open!(@form_pdf)

      # These inputs are valid UTF-8 but invalid XML characters.
      for spec <- [<<0>>, "a\vb", "a\fb", <<0xEF, 0xBF, 0xBF>>] do
        assert_raise ArgumentError, ~r/:file_spec/, fn ->
          Form.export(doc, :xfdf, file_spec: spec)
        end
      end

      assert Form.export!(doc, :xfdf, file_spec: "a\tb\nc") =~ "<f href="
    end

    test "reports a closed document" do
      doc = Document.open!(@form_pdf)
      :ok = Document.close(doc)

      assert {:error, %Error{reason: :closed}} = Form.export(doc, :fdf)
    end
  end

  describe "export/3 with %Editor{}" do
    test "an unmodified editor exports byte-identical data to a document" do
      # `form_flags.pdf` supplies the `/V` name round-trip case.
      for fixture <- [@form_pdf, @flags_pdf, @hierarchical_pdf, @signature_edge_pdf],
          format <- [:fdf, :xfdf] do
        doc = Document.open!(fixture)
        editor = Editor.open!(fixture)

        assert Form.export!(editor, format) == Form.export!(doc, format)
      end
    end

    test "reflects a put_value/3 that has not been saved" do
      editor = Editor.open!(@form_pdf)
      Form.put_value!(editor, "full_name", "Jane Roe")

      fdf = Form.export!(editor, :fdf)

      assert fdf =~ "/T (full_name) /V (Jane Roe)"
      refute fdf =~ "John Doe"
      assert Form.value!(editor, "full_name") == "Jane Roe"
    end

    test "a cleared value drops /V rather than writing null" do
      editor = Editor.open!(@form_pdf)
      Form.put_value!(editor, "full_name", nil)

      fdf = Form.export!(editor, :fdf)

      assert fdf =~ "/T (full_name)"
      refute fdf =~ "John Doe"
      refute fdf =~ "/V null"
    end

    test "a boolean write becomes a name and a list becomes an array" do
      editor = Editor.open!(@form_pdf)
      Form.put_value!(editor, "subscribe", false)
      Form.put_value!(editor, "country", ["FR", "IT"])

      fdf = Form.export!(editor, :fdf)

      assert fdf =~ "/T (subscribe) /V /Off"
      assert fdf =~ "/T (country) /V [ (FR) (IT) ]"
    end

    test "omits a signature field" do
      editor = Editor.open!(@signature_pdf)
      fdf = Form.export!(editor, :fdf)

      assert fdf =~ "signer_name"
      refute fdf =~ "signature"
    end

    test "takes the same options" do
      editor = Editor.open!(@form_pdf)

      assert Form.export!(editor, :xfdf, file_spec: "form.pdf") =~ ~s(<f href="form.pdf"/>)

      assert_raise ArgumentError, ~r/:no_such_option/, fn ->
        Form.export(editor, :fdf, no_such_option: true)
      end
    end

    test "reports a closed editor" do
      editor = Editor.open!(@form_pdf)
      :ok = Editor.close(editor)

      assert {:error, %Error{reason: :closed}} = Form.export(editor, :fdf)
    end
  end

  describe "export!/3" do
    test "returns the bytes directly from either source" do
      assert Form.export!(Document.open!(@form_pdf), :fdf) =~ "%FDF-1.2"
      assert Form.export!(Editor.open!(@form_pdf), :xfdf) =~ "<xfdf"
    end

    test "raises on a closed handle" do
      doc = Document.open!(@form_pdf)
      :ok = Document.close(doc)

      assert_raise Error, fn -> Form.export!(doc, :fdf) end
    end
  end

  describe "hierarchical field names" do
    test "a document and an editor report the same names" do
      doc = Document.open!(@hierarchical_pdf)
      editor = Editor.open!(@hierarchical_pdf)

      names = fn source -> source |> Form.fields!() |> Enum.map(& &1.name) |> Enum.sort() end

      assert names.(doc) == names.(editor)
    end

    test "a nested field is named by its full dotted path, not its /T alone" do
      doc = Document.open!(@hierarchical_pdf)
      names = doc |> Form.fields!() |> Enum.map(& &1.name)

      assert "person.first" in names
      refute "first" in names
      assert "email" in names
    end

    test "a parent carrying a name but no type is an Unknown with a nil raw_type" do
      doc = Document.open!(@hierarchical_pdf)
      editor = Editor.open!(@hierarchical_pdf)

      # The document extractor spells "no /FT" as `Unknown("")` where the editor
      # spells it `None`; both must normalize to nil so the two sources agree.
      assert {:ok, %Field.Unknown{raw_type: nil, value: nil}} = Form.field(doc, "person")
      assert {:ok, %Field.Unknown{raw_type: nil, value: nil}} = Form.field(editor, "person")
    end

    test "a value read from a document addresses the same field on an editor" do
      doc = Document.open!(@hierarchical_pdf)
      editor = Editor.open!(@hierarchical_pdf)

      assert {:ok, "Jane"} = Form.value(doc, "person.first")
      assert {:ok, ^editor} = Form.put_value(editor, "person.first", "Zoe")
      assert {:ok, "Zoe"} = Form.value(editor, "person.first")
    end
  end

  describe "a button's on-state names" do
    test "a check box reports the one state its widget declares" do
      doc = Document.open!(@on_states_pdf)
      states = on_states(doc)

      # `on` and `yes` read as the same `true`; only this tells them apart.
      assert states["on"] == ["On"]
      assert states["yes"] == ["Yes"]
      assert states["custom"] == ["Export1"]
    end

    test "a radio group reports one name per widget kid, in /Kids order" do
      doc = Document.open!(@on_states_pdf)

      assert %Field.Button{kind: :radio, value: "B", on_states: ["B", "A"]} =
               Form.field!(doc, "group")
    end

    test "a push button's single appearance names no state" do
      doc = Document.open!(@on_states_pdf)

      assert %Field.Button{kind: :push, on_states: []} = Form.field!(doc, "push")
    end

    test "a field with no widget, or an unreadable /AP, reports none" do
      doc = Document.open!(@on_states_pdf)
      states = on_states(doc)

      assert states["bare"] == []
      assert states["broken"] == []
    end

    test "an unreadable /AP does not fail the signature listing" do
      doc = Document.open!(@on_states_pdf)

      assert Signature.list!(doc) == []
    end

    test "a document and an editor report the same names" do
      doc = Document.open!(@on_states_pdf)
      editor = Editor.open!(@on_states_pdf)

      assert Form.fields!(doc) == Form.fields!(editor)
    end

    test "a named kid whose /T is indirect owns its own states" do
      doc = Document.open!(@on_states_pdf)
      states = on_states(doc)

      assert states["indirect.leaf"] == ["C"]
      assert states["indirect"] == []
    end

    test "a kid shared by two parents reports its states under each name" do
      doc = Document.open!(@on_states_pdf)
      states = on_states(doc)

      assert states["left.x"] == ["S"]
      assert states["right.x"] == nil
      assert states["left"] == []
      assert states["right"] == []
    end

    test "an inline field reports the states its own dictionary declares" do
      doc = Document.open!(@on_states_pdf)
      states = on_states(doc)

      assert states["inline"] == ["Yes"]
      assert states["inline_group"] == ["L", "R"]
      # Both names must use the same decoding as the extracted field rows.
      assert states["naïve"] == ["Yes"]

      assert [["Raw"]] =
               for(
                 {name, names} <- states,
                 String.starts_with?(name, "na"),
                 name != "naïve",
                 do: names
               )
    end

    test "an anonymous field node passes its widgets' states up to the reported field" do
      doc = Document.open!(@on_states_pdf)

      assert %Field.Button{on_states: ["Deep"]} = Form.field!(doc, "nested")
    end

    test "a widget kid carrying its own /FT is the field the name means" do
      doc = Document.open!(@on_states_pdf)

      rows = Enum.filter(Form.fields!(doc), &(&1.name == "copied"))

      assert Enum.map(rows, & &1.on_states) == [["B1"], ["B2"], []]
      assert Form.field!(doc, "copied") == hd(rows)
    end

    test "a write reaching a group through its first widget shows on the group" do
      editor = Editor.open!(@on_states_pdf)
      on_exit(fn -> Editor.close(editor) end)
      Form.put_value!(editor, "copied", "B1")
      values = &for field <- Form.fields!(&1), field.name == "copied", do: field.value

      assert values.(editor) == ["B1", false, "B1"]

      assert editor |> Editor.to_binary!() |> Document.from_binary!() |> values.() ==
               ["B1", false, "B1"]
    end

    test "inline duplicates each report their own states" do
      doc = Document.open!(@on_states_pdf)
      rows = Enum.filter(Form.fields!(doc), &(&1.name == "dup"))

      assert Enum.map(rows, & &1.on_states) == [["First"], ["Second"]]
    end

    test "a widget typed with an empty /FT name still belongs to its group" do
      doc = Document.open!(@on_states_pdf)

      assert %Field.Button{on_states: ["Yes"]} = Form.field!(doc, "empty_typed")
    end

    test "an /AS without an /AP names nothing" do
      doc = Document.open!(@flags_pdf)

      # `radio` declares `/AS /Choice1` and no appearance dictionary: the
      # current state is not a declared one.
      assert %Field.Button{value: "Choice1", on_states: []} = Form.field!(doc, "radio")
    end
  end

  describe "a field's widgets" do
    defp placements(source, name) do
      for %Field.Widget{page: page, on_states: states} <- Form.field!(source, name).widgets,
          do: {page, states}
    end

    test "a document and an editor report every field identically" do
      doc = Document.open!(@widgets_pdf)
      editor = Editor.open!(@widgets_pdf)

      assert Form.fields!(doc) == Form.fields!(editor)
    end

    test "a field merged with its widget reports that one widget" do
      doc = Document.open!(@widgets_pdf)

      assert %Field.Text{rect: rect, widgets: [widget]} = Form.field!(doc, "second")
      assert %Rect{x: 72.0, y: 600.0, width: 200.0, height: 20.0} = rect
      assert widget == %Field.Widget{page: 1, rect: rect, on_states: []}
    end

    test "widgets kept as separate kids are reported in order, each on its own page" do
      doc = Document.open!(@widgets_pdf)

      assert %Field.Button{on_states: ["Yes", "No"], widgets: [yes, no]} =
               field = Form.field!(doc, "pair")

      assert field.rect == yes.rect

      assert %Field.Widget{page: 0, on_states: ["Yes"]} = yes
      assert %Rect{x: 72.0, y: 650.0, width: 12.0, height: 12.0} = yes.rect

      assert %Field.Widget{page: 2, on_states: ["No"]} = no
      assert %Rect{x: 100.0, y: 500.0, width: 12.0, height: 12.0} = no.rect
    end

    test "a widget listed by two pages is on the first" do
      doc = Document.open!(@widgets_pdf)

      # The fixture lists `merged` in the `/Annots` of pages 0 and 2.
      assert placements(doc, "merged") == [{0, []}]
    end

    test "a widget no page lists has no page, whatever its /P says" do
      doc = Document.open!(@widgets_pdf)

      # `orphan` carries `/P` naming page 1 and sits in no `/Annots`.
      assert %Field.Text{rect: rect, widgets: [widget]} = Form.field!(doc, "orphan")
      assert widget == %Field.Widget{page: nil, rect: rect, on_states: []}
      refute is_nil(rect)
    end

    test "a widget written inline has its box and no page" do
      doc = Document.open!(@widgets_pdf)

      # The same dictionary is written inline in page 0's `/Annots` too, which
      # nothing can match to the field.
      assert %Field.Text{widgets: [%Field.Widget{page: nil, rect: rect, on_states: []}]} =
               Form.field!(doc, "inline")

      assert %Rect{x: 300.0, y: 700.0, width: 100.0, height: 20.0} = rect
    end

    test "only a button's widget reports appearance states" do
      doc = Document.open!(@widgets_pdf)

      # `stated` is a text field whose `/AP` `/N` is a dictionary of states.
      assert %Field.Text{widgets: [%Field.Widget{page: 1, on_states: []}]} =
               Form.field!(doc, "stated")
    end

    test "a field drawn nowhere has no widgets" do
      doc = Document.open!(@widgets_pdf)

      assert %Field.Text{rect: nil, widgets: []} = Form.field!(doc, "bare")
    end

    test "a field with no widget annotation still reports none" do
      doc = Document.open!(@form_pdf)

      assert Enum.all?(Form.fields!(doc), &(&1.widgets == []))
    end

    test "an editor reports where a moved page is now" do
      editor = Editor.open!(@widgets_pdf)

      Editor.move_page!(editor, 0, 2)

      assert placements(editor, "pair") == [{2, ["Yes"]}, {1, ["No"]}]
      assert placements(editor, "second") == [{0, []}]
    end

    test "an editor reports no page for a widget whose page was deleted" do
      editor = Editor.open!(@widgets_pdf)

      Editor.delete_page!(editor, 0)

      assert placements(editor, "pair") == [{nil, ["Yes"]}, {1, ["No"]}]
      assert placements(editor, "second") == [{0, []}]
      assert placements(editor, "merged") == [{nil, []}]
    end

    test "an editor still reports each widget's page after a merge" do
      editor = Editor.open!(@widgets_pdf)

      Editor.move_page!(editor, 0, 2)
      Editor.merge!(editor, Path.join(@fixtures, "fonts.pdf"))

      assert placements(editor, "pair") == [{2, ["Yes"]}, {1, ["No"]}]
    end
  end

  describe "field kinds and flags" do
    test "a document and an editor report every field identically" do
      doc = Document.open!(@flags_pdf)
      editor = Editor.open!(@flags_pdf)

      # Both paths must use the same resolved, inherited `/Ff` bits.
      assert Form.fields!(doc) == Form.fields!(editor)
    end

    test "a button's kind comes from its /Ff bits" do
      doc = Document.open!(@flags_pdf)

      assert %Field.Button{kind: :push} = Form.field!(doc, "push")
      assert %Field.Button{kind: :radio} = Form.field!(doc, "radio")
      assert %Field.Button{kind: :check_box} = Form.field!(doc, "check")
    end

    test "a choice field's kind comes from its /Ff bits" do
      doc = Document.open!(@flags_pdf)

      assert %Field.Choice{kind: :combo_box} = Form.field!(doc, "combo")
      assert %Field.Choice{kind: :list_box} = Form.field!(doc, "list")
    end

    test "a text field's kind comes from its /Ff bits" do
      doc = Document.open!(@flags_pdf)

      assert %Field.Text{kind: :multiline} = Form.field!(doc, "notes")
      assert %Field.Text{kind: :single_line} = Form.field!(doc, "secret")
    end

    test "a field declaring no /Ff gets the specification's defaults, not an unknown" do
      doc = Document.open!(@flags_pdf)

      assert %Field.Button{kind: :check_box, flags: %Field.Button.Flags{raw: 0}} =
               Form.field!(doc, "check")

      assert %Field.Choice{kind: :list_box, flags: %Field.Choice.Flags{raw: 0}} =
               Form.field!(doc, "list")
    end

    test "decodes the bits the kind does not report" do
      doc = Document.open!(@flags_pdf)

      assert %Field.Text{flags: %Field.Text.Flags{password: true, multiline: false}} =
               Form.field!(doc, "secret")

      assert %Field.Text{flags: %Field.Text.Flags{read_only: true, raw: 1}} =
               Form.field!(doc, "locked")
    end

    test "an unknown field carries only the flags every field has" do
      doc = Document.open!(@hierarchical_pdf)

      assert %Field.Unknown{
               flags: %Field.Flags{read_only: false, required: false, no_export: false, raw: 0}
             } = Form.field!(doc, "person")
    end

    test "a kid with no /Ff of its own inherits its parent's" do
      doc = Document.open!(@flags_pdf)
      editor = Editor.open!(@flags_pdf)

      # `group.a` declares no /Ff; its parent's makes it a radio.
      for source <- [doc, editor] do
        assert %Field.Button{kind: :radio, flags: %Field.Button.Flags{raw: 32_768}} =
                 Form.field!(source, "group.a")
      end
    end

    test "an own /Ff replaces an inherited one rather than merging with it" do
      doc = Document.open!(@flags_pdf)

      assert %Field.Button{kind: :push, flags: %Field.Button.Flags{radio: false, raw: 65_536}} =
               Form.field!(doc, "group.b")
    end
  end

  describe "field metadata" do
    test "a document and an editor report every field identically" do
      doc = Document.open!(@metadata_pdf)
      editor = Editor.open!(@metadata_pdf)

      # Both sources must use the same resolved field metadata.
      assert Form.fields!(doc) == Form.fields!(editor)
    end

    test "each struct carries exactly the keys its module declares" do
      doc = Document.open!(@metadata_pdf)

      for field <- Form.fields!(doc) do
        assert Map.keys(field) == field.__struct__ |> struct() |> Map.keys(),
               "#{inspect(field.__struct__)} disagrees with its NIF struct"
      end
    end

    test "reads a tooltip in either text-string encoding" do
      doc = Document.open!(@metadata_pdf)

      assert %Field.Text{tooltip: "Full name"} = Form.field!(doc, "full_name")
      assert %Field.Text{tooltip: "Café notes"} = Form.field!(doc, "comment")
      assert %Field.Text{tooltip: nil} = Form.field!(doc, "amount")
    end

    test "reports the field's box as a normalized rect" do
      doc = Document.open!(@metadata_pdf)

      # `/Rect [100 700 260 720]` is a 160 x 20 box, not 260 x 720.
      assert %Field.Text{rect: %Rect{x: 100.0, y: 700.0, width: 160.0, height: 20.0}} =
               Form.field!(doc, "full_name")

      # `amount` declares the same box corners-reversed.
      assert Form.field!(doc, "amount").rect == Form.field!(doc, "full_name").rect
    end

    test "a field whose widget carries the box reports that box" do
      doc = Document.open!(@metadata_pdf)

      assert %Field.Text{rect: %Rect{} = rect, widgets: [%{rect: rect}]} =
               Form.field!(doc, "split")
    end

    test "reads the default value through the same model as the value" do
      doc = Document.open!(@metadata_pdf)

      assert %Field.Text{value: "John Doe", default_value: "Jane Roe"} =
               Form.field!(doc, "full_name")

      # `/DV /Off` maps to `false` exactly as `/V /Yes` maps to `true`.
      assert %Field.Button{value: true, default_value: false} = Form.field!(doc, "subscribe")
      assert %Field.Choice{default_value: "DE"} = Form.field!(doc, "country")
      assert %Field.Text{default_value: nil} = Form.field!(doc, "comment")
    end

    test "reads a text field's maximum length, zero included" do
      doc = Document.open!(@metadata_pdf)

      assert %Field.Text{max_length: 40} = Form.field!(doc, "full_name")
      # A declared zero, not an absence.
      assert %Field.Text{max_length: 0} = Form.field!(doc, "amount")
      assert %Field.Text{max_length: nil} = Form.field!(doc, "comment")
    end

    test "reads /Q as an alignment and drops a value the specification does not define" do
      doc = Document.open!(@metadata_pdf)

      assert %Field.Text{alignment: :left} = Form.field!(doc, "full_name")
      assert %Field.Text{alignment: :center} = Form.field!(doc, "comment")
      assert %Field.Text{alignment: :right} = Form.field!(doc, "amount")
      assert %Field.Choice{alignment: nil} = Form.field!(doc, "messy")
      assert %Field.Choice{alignment: nil} = Form.field!(doc, "country")
    end

    test "a kid with no /MaxLen or /Q of its own inherits its parent's" do
      doc = Document.open!(@metadata_pdf)
      editor = Editor.open!(@metadata_pdf)

      # `limits.a` declares neither; both come from its parent.
      for source <- [doc, editor] do
        assert %Field.Text{max_length: 12, alignment: :center} =
                 Form.field!(source, "limits.a")
      end
    end

    test "an own /MaxLen and /Q replace inherited ones" do
      doc = Document.open!(@metadata_pdf)

      assert %Field.Text{max_length: 3, alignment: :right} = Form.field!(doc, "limits.b")
    end

    test "a field typed only on its parent reports its type's struct and metadata" do
      doc = Document.open!(@metadata_pdf)
      editor = Editor.open!(@metadata_pdf)

      # `typed.text` declares no /FT; its parent types it.
      for source <- [doc, editor] do
        assert %Field.Text{kind: :single_line, max_length: 9, alignment: :right} =
                 Form.field!(source, "typed.text")
      end
    end

    test "a button typed only on its parent still reports boolean values" do
      doc = Document.open!(@metadata_pdf)
      editor = Editor.open!(@metadata_pdf)

      # `toggle.on` declares no /FT; its parent types it /Btn.
      for source <- [doc, editor] do
        assert %Field.Button{kind: :check_box, value: true, default_value: false} =
                 Form.field!(source, "toggle.on")
      end
    end

    test "a declaration outside the range its type allows reports as an absence" do
      doc = Document.open!(@metadata_pdf)
      editor = Editor.open!(@metadata_pdf)

      # /MaxLen -1 and /Ff -1, not a cap of 4294967295 and every flag bit set.
      for source <- [doc, editor] do
        assert %Field.Text{
                 max_length: nil,
                 flags: %Field.Text.Flags{read_only: false, required: false, raw: 0}
               } = Form.field!(source, "broken")
      end
    end

    test "an unknown field carries the keys every field has" do
      doc = Document.open!(@metadata_pdf)

      assert %Field.Unknown{
               raw_type: "Barcode",
               tooltip: "Scan me",
               default_value: "x",
               rect: %Rect{x: 400.0, y: 700.0, width: 60.0, height: 30.0}
             } = Form.field!(doc, "legacy")
    end

    test "a write leaves the metadata alone" do
      editor = Editor.open!(@metadata_pdf)
      before = Form.field!(editor, "full_name")

      {:ok, editor} = Form.put_value(editor, "full_name", "Jane Roe")

      # Setting a value rebuilds the field's wrapper; everything but the value
      # is still read off the source document.
      assert %Field.Text{value: "Jane Roe"} = after_write = Form.field!(editor, "full_name")
      assert Map.delete(after_write, :value) == Map.delete(before, :value)
    end
  end

  describe "choice options" do
    test "reads both /Opt entry spellings" do
      doc = Document.open!(@metadata_pdf)

      assert %Field.Choice{options: ["FR", {"DE", "Germany"}, "IT"]} =
               Form.field!(doc, "country")
    end

    test "reports no options for a choice field declaring none" do
      doc = Document.open!(@form_pdf)

      assert %Field.Choice{options: nil} = Form.field!(doc, "country")
    end

    test "skips a malformed entry rather than the whole array" do
      doc = Document.open!(@metadata_pdf)

      # An integer, a three-element array and an empty one are each dropped.
      assert %Field.Choice{options: ["One", {"x", "y"}]} = Form.field!(doc, "messy")
    end

    test "a kid with no /Opt of its own inherits its parent's" do
      doc = Document.open!(@metadata_pdf)
      editor = Editor.open!(@metadata_pdf)

      # `langs.a` declares no /Opt; the list is its parent's.
      for source <- [doc, editor] do
        assert %Field.Choice{options: ["en", {"fr", "French"}]} =
                 Form.field!(source, "langs.a")
      end
    end

    test "an own /Opt replaces an inherited one rather than merging with it" do
      doc = Document.open!(@metadata_pdf)

      assert %Field.Choice{options: ["de"]} = Form.field!(doc, "langs.b")
    end

    test "two fields naming one /Opt array report equal lists" do
      doc = Document.open!(@metadata_pdf)

      assert Form.field!(doc, "langs").options == Form.field!(doc, "langs_copy").options
    end

    test "reads the options a choice field carries beside its flags" do
      doc = Document.open!(@flags_pdf)

      # `form_flags.pdf` carries `/Opt` on both its choice fields, so the two
      # fixtures are not redundant about this.
      assert %Field.Choice{kind: :combo_box, options: ["One", "Two"]} =
               Form.field!(doc, "combo")

      assert %Field.Choice{kind: :list_box, options: ["One", "Two"]} = Form.field!(doc, "list")
    end
  end

  describe "put_value/3" do
    test "returns the editor it was given" do
      editor = Editor.open!(@form_pdf)

      # The same handle, not a copy.
      assert {:ok, ^editor} = Form.put_value(editor, "full_name", "Jane Doe")
    end

    test "reports an unknown field name as :not_found" do
      editor = Editor.open!(@form_pdf)

      # The signature-field guard runs before the write but must preserve the
      # ordinary missing-field result.
      assert {:error, %Error{reason: :not_found}} =
               Form.put_value(editor, "no_such_field", "x")
    end

    test "reports a closed editor" do
      editor = Editor.open!(@form_pdf)
      :ok = Editor.close(editor)

      assert {:error, %Error{reason: :closed}} =
               Form.put_value(editor, "full_name", "Jane Doe")
    end

    test "text update is visible in subsequent Form.fields/1 read" do
      editor = Editor.open!(@form_pdf)
      Form.put_value!(editor, "full_name", "Jane Doe")
      {:ok, fields} = Form.fields(editor)
      field = Enum.find(fields, &(&1.name == "full_name"))
      assert %Field.Text{value: "Jane Doe"} = field
    end

    test "boolean update is visible in subsequent Form.fields/1 read" do
      editor = Editor.open!(@form_pdf)
      Form.put_value!(editor, "subscribe", false)
      {:ok, fields} = Form.fields(editor)
      field = Enum.find(fields, &(&1.name == "subscribe"))
      assert %Field.Button{value: false} = field

      Form.put_value!(editor, "subscribe", true)
      assert {:ok, true} = Form.value(editor, "subscribe")
    end

    test "a list write reads back as a list, and survives a save and reopen" do
      editor = Editor.open!(@form_pdf)
      assert {:ok, ^editor} = Form.put_value(editor, "country", ["Canada", "Mexico"])
      assert {:ok, %Field.Choice{value: ["Canada", "Mexico"]}} = Form.field(editor, "country")

      reopened = Document.from_binary!(Editor.to_binary!(editor))
      assert {:ok, %Field.Choice{value: ["Canada", "Mexico"]}} = Form.field(reopened, "country")
    end

    test "round-trips a previously-read value unchanged" do
      editor = Editor.open!(@form_pdf)
      {:ok, fields_before} = Form.fields(editor)

      # Every kind the fixture carries, not just the text one: a plain value
      # read off a field is exactly what `put_value/3` accepts.
      for %{name: name, value: value} <- fields_before do
        assert {:ok, ^editor} = Form.put_value(editor, name, value)
        assert {:ok, ^value} = Form.value(editor, name)
      end
    end

    test "raises ArgumentError for a value it cannot decode" do
      editor = Editor.open!(@form_pdf)

      for bad <- [42, :yes, ["a", 5], {:name, 5}, {:name, "Export1"}, {:nope, "x"}] do
        assert_raise ArgumentError, ~r/invalid value for field "full_name"/, fn ->
          Form.put_value(editor, "full_name", bad)
        end
      end
    end

    test "raises ArgumentError for tagged-tuple values" do
      editor = Editor.open!(@form_pdf)

      for value <- [{:text, "x"}, {:boolean, true}, {:array, ["a"]}] do
        assert_raise ArgumentError, ~r/invalid value for field "full_name"/, fn ->
          Form.put_value(editor, "full_name", value)
        end
      end
    end

    test "raises ArgumentError for text that would read back as a byte-order mark" do
      editor = Editor.open!(@form_pdf)

      for bad <- ["þÿabc", ["Canada", "ï»¿x"]] do
        assert_raise ArgumentError, ~r/^invalid value for field "full_name", /, fn ->
          Form.put_value(editor, "full_name", bad)
        end
      end

      assert_raise ArgumentError, ~r/text starting with/, fn ->
        Form.update_value(editor, "full_name", fn _ -> "ÿþx" end)
      end
    end

    test "text outside plain ASCII reads back as written" do
      for text <- ["Jane\tDoe", "£", "Â£", "a\u00A0b", "s\u00ADh", "x\u0001y", "Марія"] do
        editor = Editor.open!(@form_pdf)
        bytes = editor |> Form.put_value!("full_name", text) |> Editor.to_binary!()

        assert bytes |> Document.from_binary!() |> Form.value!("full_name") == text
      end
    end
  end

  describe "put_value!/3" do
    test "returns the editor it was given, so it composes in a pipeline" do
      editor = Editor.open!(@form_pdf)

      assert ^editor =
               editor
               |> Form.put_value!("full_name", "Test")
               |> Form.put_value!("subscribe", true)

      assert {:ok, "Test"} = Form.value(editor, "full_name")
      assert {:ok, true} = Form.value(editor, "subscribe")
    end

    test "raises for an unknown field name" do
      editor = Editor.open!(@form_pdf)
      assert_raise Error, fn -> Form.put_value!(editor, "no_such_field", "x") end
    end

    test "raises ArgumentError for a value it cannot decode" do
      editor = Editor.open!(@form_pdf)
      assert_raise ArgumentError, fn -> Form.put_value!(editor, "full_name", {:text, "x"}) end
      assert_raise ArgumentError, fn -> Form.put_value!(editor, "full_name", 42) end
    end
  end

  describe "fields sharing a name" do
    setup do
      editor = Editor.open!(@flatten_pdf)
      on_exit(fn -> Editor.close(editor) end)
      Editor.merge!(editor, @flatten_pdf)

      %{editor: editor}
    end

    test "each reports its own widget", %{editor: editor} do
      pages = fn source ->
        for field <- Form.fields!(source),
            field.name == "full_name",
            do: Enum.map(field.widgets, & &1.page)
      end

      assert pages.(editor) == [[0], [2]]
      assert editor |> Editor.to_binary!() |> Document.from_binary!() |> pages.() == [[0], [2]]
    end

    test "a write shows on the first alone, as it is saved", %{editor: editor} do
      Form.put_value!(editor, "full_name", "New")
      values = &for field <- Form.fields!(&1), field.name == "full_name", do: field.value

      assert values.(editor) == ["New", "John Doe"]

      assert editor |> Editor.to_binary!() |> Document.from_binary!() |> values.() ==
               ["New", "John Doe"]

      assert Form.export!(editor, :xfdf) =~ "John Doe"
    end
  end

  describe "a text field sharing a signature field's name" do
    setup do
      field = fn attrs ->
        RawPdf.page("", "/AcroForm << /Fields [5 0 R] >>", "/Annots [5 0 R]", [
          "<< /Type /Annot /Subtype /Widget /T (same) /Rect [20 20 40 40] #{attrs} >>"
        ])
      end

      editor = Editor.from_binary!(field.("/FT /Sig"))
      on_exit(fn -> Editor.close(editor) end)
      Editor.merge_binary!(editor, field.("/FT /Tx /V (second)"))

      %{editor: editor}
    end

    test "is listed and exported from either source", %{editor: editor} do
      doc = editor |> Editor.to_binary!() |> Document.from_binary!()

      for source <- [editor, doc] do
        assert [%Field.Text{name: "same", value: "second"}] = Form.fields!(source)
        assert Form.export!(source, :xfdf) =~ "second"
      end
    end

    test "still leaves the signature field alone on a write", %{editor: editor} do
      assert {:error, %Error{reason: :not_found}} = Form.put_value(editor, "same", "new")
    end
  end

  describe "a write to a field stored inline" do
    test "is refused, since a save would lose it" do
      editor = Editor.open!(@on_states_pdf)
      on_exit(fn -> Editor.close(editor) end)

      for name <- ["inline", "dup"] do
        assert {:error, %Error{reason: :unsupported}} = Form.put_value(editor, name, true)
      end

      assert {:error, %Error{reason: :unsupported}} =
               Form.put_values(editor, [{"yes", false}, {"inline", true}])

      assert Form.value!(editor, "yes") == true
      refute Editor.modified?(editor)
    end
  end

  describe "put_values/2 over a button" do
    # The checks before a batch read the original document, which still has both
    # buttons.
    test "applies nothing when a redaction has removed the chosen button" do
      button = fn name, y ->
        "<< /Type /Annot /Subtype /Widget /Parent 6 0 R /P 3 0 R " <>
          "/Rect [100 #{y} 120 #{y + 20}] /AP << /N << /Off 9 0 R /#{name} 9 0 R >> >> >>"
      end

      source =
        RawPdf.page("", "/AcroForm << /Fields [5 0 R 6 0 R] >>", "/Annots [7 0 R 8 0 R]", [
          "<< /FT /Tx /T (a) /V (before) >>",
          "<< /FT /Btn /Ff 32768 /T (b) /Kids [7 0 R 8 0 R] >>",
          button.("A", 100),
          button.("B", 300),
          RawPdf.stream("", "/Type /XObject /Subtype /Form /BBox [0 0 20 20]")
        ])

      editor = Editor.from_binary!(source)
      on_exit(fn -> Editor.close(editor) end)
      Editor.add_redaction!(editor, 0, %Rect{x: 90.0, y: 90.0, width: 50.0, height: 50.0})
      Editor.apply_redactions!(editor)

      assert {:error, %Error{}} = Form.put_values(editor, [{"a", "after"}, {"b", "A"}])
      assert Form.value!(editor, "a") == "before"
      assert Form.value!(Document.from_binary!(Editor.to_binary!(editor)), "a") == "before"

      Form.put_values!(editor, [{"a", "after"}, {"b", "B"}])
      written = Document.from_binary!(Editor.to_binary!(editor))
      assert {Form.value!(written, "a"), Form.value!(written, "b")} == {"after", "B"}
    end

    # A write takes one state per widget, the first; a down appearance counts.
    for {name, appearance, refused} <- [
          {"several normal states", "/N << /Off 7 0 R /A 7 0 R /B 7 0 R >>", "B"},
          {"a down appearance alone", "/D << /Off 7 0 R /A 7 0 R >>", "B"}
        ] do
      test "applies nothing when it is refused, with #{name}" do
        pdf =
          RawPdf.page("", "/AcroForm << /Fields [5 0 R 6 0 R] >>", "/Annots [6 0 R]", [
            "<< /T (text) /FT /Tx /V (before) >>",
            "<< /T (box) /FT /Btn /Subtype /Widget /Rect [0 0 30 30] " <>
              "/AP << #{unquote(appearance)} >> >>",
            RawPdf.stream("", "/Type /XObject /Subtype /Form /BBox [0 0 30 30]")
          ])

        editor = Editor.from_binary!(pdf)
        on_exit(fn -> Editor.close(editor) end)

        assert {:error, %Error{reason: :unsupported}} =
                 Form.put_values(editor, [{"text", "after"}, {"box", unquote(refused)}])

        assert Form.value!(editor, "text") == "before"
        refute Editor.modified?(editor)

        assert {:ok, _} = Form.put_values(editor, [{"text", "after"}, {"box", "A"}])
      end
    end
  end

  describe "put_value/3 over a radio group" do
    test "names what the group can take when it refuses a value" do
      button = fn state, x ->
        "<< /Type /Annot /Subtype /Widget /Parent 5 0 R /P 3 0 R " <>
          "/Rect [#{x} 10 #{x + 20} 30] /AP << /N << /Off 8 0 R /#{state} 8 0 R >> >> >>"
      end

      pdf =
        RawPdf.page("", "/AcroForm << /Fields [5 0 R] >>", "/Annots [6 0 R 7 0 R]", [
          "<< /T (group) /FT /Btn /Ff 32768 /Kids [6 0 R 7 0 R] >>",
          button.("A", 10),
          button.("B", 50),
          RawPdf.stream("", "/Type /XObject /Subtype /Form /BBox [0 0 20 20]")
        ])

      editor = Editor.from_binary!(pdf)
      on_exit(fn -> Editor.close(editor) end)

      for {value, reason} <- [
            {true, "several on states (A, B)"},
            {"C", ~s(no on state "C"; it has A, B)},
            {["A"], "takes one value, not a list"}
          ] do
        assert {:error, %Error{reason: :unsupported, message: message}} =
                 Form.put_value(editor, "group", value)

        assert message =~ reason
      end

      refute Editor.modified?(editor)
      assert {:ok, _} = Form.put_value(editor, "group", "B")
    end
  end

  describe "put_values/2" do
    test "refuses every field when a signature's locks cannot be checked" do
      editor = Editor.from_binary!(field_locked_pdf("8 0 R"))
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :unsupported}} = Form.put_value(editor, "second", "x")

      assert {:error, %Error{reason: :unsupported}} =
               Form.put_values(editor, [{"first", "x"}, {"second", "x"}])

      refute Editor.modified?(editor)

      Editor.allow_invalidating_signatures!(editor)
      assert {:ok, _} = Form.put_value(editor, "second", "x")
    end

    test "applies nothing when a signature locks one of the fields" do
      editor = Editor.from_binary!(field_locked_pdf())
      on_exit(fn -> Editor.close(editor) end)
      values = [{"first", "changed"}, {"second", "rejected"}]

      assert {:error, %Error{reason: :unsupported, message: message}} =
               Form.put_values(editor, values)

      assert message =~ "second"
      assert Form.value!(editor, "first") == "a"
      refute Editor.modified?(editor)

      Editor.allow_invalidating_signatures!(editor)
      assert {:ok, _} = Form.put_values(editor, values)
      assert Form.value!(editor, "second") == "rejected"
    end

    test "refuses text a PDF reader would decode as other characters, writing nothing" do
      editor = Editor.open!(@form_pdf)
      before = Form.fields!(editor)

      assert_raise ArgumentError, ~r/^invalid value for field "country", .*"þÿx"/, fn ->
        Form.put_values(editor, [{"full_name", "Jane"}, {"country", ["Canada", "þÿx"]}])
      end

      assert Form.fields!(editor) == before
    end

    test "writes every field of a map and returns the editor" do
      editor = Editor.open!(@form_pdf)

      assert {:ok, ^editor} =
               Form.put_values(editor, %{"full_name" => "Jane Doe", "subscribe" => false})

      assert {:ok, "Jane Doe"} = Form.value(editor, "full_name")
      assert {:ok, false} = Form.value(editor, "subscribe")
    end

    test "writes every field of a list, in the list's order" do
      editor = Editor.open!(@form_pdf)

      # The same name twice would be an ArgumentError, so ordering is shown with
      # two fields whose final values differ from the fixture's.
      assert {:ok, ^editor} =
               Form.put_values(editor, [{"full_name", "First"}, {"country", ["Canada"]}])

      assert {:ok, "First"} = Form.value(editor, "full_name")
      assert {:ok, ["Canada"]} = Form.value(editor, "country")
    end

    test "an empty map or list writes nothing at all" do
      for empty <- [%{}, []] do
        editor = Editor.open!(@form_pdf)

        assert {:ok, ^editor} = Form.put_values(editor, empty)
        refute Editor.modified?(editor)
      end
    end

    test "an empty write against a closed editor reports :closed" do
      editor = Editor.open!(@form_pdf)
      :ok = Editor.close(editor)

      assert {:error, %Error{reason: :closed}} = Form.put_values(editor, [])
    end

    test "reports an unknown name as :not_found and writes nothing" do
      editor = Editor.open!(@form_pdf)

      assert {:error, %Error{reason: :not_found, message: message}} =
               Form.put_values(editor, [{"full_name", "Jane Doe"}, {"no_such_field", "x"}])

      assert message == "Form field not found: no_such_field"

      # The pre-validation contract: the *first* pair was valid and would have
      # been written had the check run per-field instead of up front.
      assert {:ok, "John Doe"} = Form.value(editor, "full_name")
      refute Editor.modified?(editor)
    end

    test "an unknown name in last position still writes nothing" do
      editor = Editor.open!(@form_pdf)

      assert {:error, %Error{reason: :not_found}} =
               Form.put_values(editor, [
                 {"full_name", "Jane Doe"},
                 {"subscribe", true},
                 {"country", ["Canada"]},
                 {"no_such_field", "x"}
               ])

      assert {:ok, "John Doe"} = Form.value(editor, "full_name")
      refute Editor.modified?(editor)
    end

    test "reports a signature field as :not_found and writes nothing" do
      editor = Editor.open!(@signature_pdf)

      assert {:error, %Error{reason: :not_found}} =
               Form.put_values(editor, [{"signer_name", "Bob"}, {"signature", nil}])

      refute Editor.modified?(editor)
    end

    test "reports a closed editor" do
      editor = Editor.open!(@form_pdf)
      :ok = Editor.close(editor)

      assert {:error, %Error{reason: :closed}} =
               Form.put_values(editor, %{"full_name" => "Jane Doe"})
    end

    test "raises ArgumentError for a duplicated name, and writes nothing" do
      editor = Editor.open!(@form_pdf)

      assert_raise ArgumentError,
                   ~r/invalid values, field "full_name" is given more than once/,
                   fn ->
                     Form.put_values(editor, [{"full_name", "First"}, {"full_name", "Second"}])
                   end

      refute Editor.modified?(editor)
    end

    test "raises ArgumentError for a name that is not a string" do
      editor = Editor.open!(@form_pdf)

      assert_raise ArgumentError, ~r/invalid name, expected a string/, fn ->
        Form.put_values(editor, [{:full_name, "Jane Doe"}])
      end

      refute Editor.modified?(editor)
    end

    test "raises ArgumentError for anything that is not a {name, value} pair" do
      editor = Editor.open!(@form_pdf)

      assert_raise ArgumentError, ~r/expected a \{name, value\} pair/, fn ->
        Form.put_values(editor, ["full_name"])
      end
    end

    test "raises FunctionClauseError for anything but a map or a list" do
      editor = Editor.open!(@form_pdf)
      pairs = [{"full_name", "Jane Doe"}]

      for values <- [42, MapSet.new(pairs), Stream.map(pairs, & &1), 1..2] do
        assert_raise FunctionClauseError, fn -> Form.put_values(editor, untyped(values)) end
        assert_raise FunctionClauseError, fn -> Form.put_values!(editor, untyped(values)) end
      end

      refute Editor.modified?(editor)
    end

    test "raises ArgumentError for each invalid value shape, and writes nothing" do
      editor = Editor.open!(@form_pdf)

      # The same shapes `put_value/3` rejects.
      for bad <- [42, :yes, ["a", 5], {:text, "x"}, {:name, "Export1"}, %{}] do
        assert_raise ArgumentError, ~r/invalid value for field "full_name"/, fn ->
          Form.put_values(editor, [{"full_name", bad}])
        end
      end

      refute Editor.modified?(editor)
    end

    test "accepts every shape t:Field.value/0 admits" do
      editor = Editor.open!(@form_pdf)

      assert {:ok, ^editor} =
               Form.put_values(editor, [
                 {"full_name", "Jane Doe"},
                 {"subscribe", true},
                 {"country", ["Canada", "Mexico"]}
               ])

      assert {:ok, ^editor} = Form.put_values(editor, %{"full_name" => nil})
      assert {:ok, nil} = Form.value(editor, "full_name")
    end
  end

  describe "put_values!/2" do
    test "returns the editor, so it composes in a pipeline" do
      editor = Editor.open!(@form_pdf)

      assert ^editor = Form.put_values!(editor, %{"full_name" => "Jane Doe"})
      assert {:ok, "Jane Doe"} = Form.value(editor, "full_name")
    end

    test "raises the %Error{} for an unknown name" do
      editor = Editor.open!(@form_pdf)
      assert_raise Error, fn -> Form.put_values!(editor, %{"no_such_field" => "x"}) end
    end

    test "raises the %Error{} for a closed editor" do
      editor = Editor.open!(@form_pdf)
      :ok = Editor.close(editor)

      assert_raise Error, "Editor is closed", fn ->
        Form.put_values!(editor, %{"full_name" => "x"})
      end
    end

    test "raises ArgumentError for the caller bugs, exactly as put_values/2 does" do
      editor = Editor.open!(@form_pdf)

      assert_raise ArgumentError, fn ->
        Form.put_values!(editor, [{"full_name", "a"}, {"full_name", "b"}])
      end

      assert_raise ArgumentError, fn -> Form.put_values!(editor, [{:full_name, "a"}]) end
      assert_raise ArgumentError, fn -> Form.put_values!(editor, %{"full_name" => 42}) end
    end
  end

  describe "update_value/3" do
    test "reads the current value, writes the transformed one, returns the editor" do
      editor = Editor.open!(@form_pdf)

      assert {:ok, ^editor} = Form.update_value(editor, "full_name", &String.upcase/1)
      assert {:ok, "JOHN DOE"} = Form.value(editor, "full_name")
    end

    test "hands the fun a nil for a field carrying no value" do
      editor = Editor.open!(@form_pdf)

      assert {:ok, ^editor} =
               Form.update_value(editor, "country", fn
                 nil -> ["Canada"]
                 other -> other
               end)

      assert {:ok, ["Canada"]} = Form.value(editor, "country")
    end

    test "reports an unknown name as :not_found without calling the fun" do
      editor = Editor.open!(@form_pdf)
      test_pid = self()

      assert {:error, %Error{reason: :not_found}} =
               Form.update_value(editor, "no_such_field", fn value ->
                 send(test_pid, :fun_was_called)
                 value
               end)

      refute_received :fun_was_called
    end

    test "raises ArgumentError when the fun returns a shape that cannot be written" do
      editor = Editor.open!(@form_pdf)

      assert_raise ArgumentError, ~r/invalid value for field "full_name", expected .*: 42$/, fn ->
        Form.update_value(editor, "full_name", fn _ -> 42 end)
      end
    end

    test "raises FunctionClauseError for a non-function or a wrong arity" do
      editor = Editor.open!(@form_pdf)

      assert_raise FunctionClauseError, fn ->
        Form.update_value(editor, "full_name", untyped("nope"))
      end

      assert_raise FunctionClauseError, fn ->
        Form.update_value(editor, "full_name", untyped(fn a, b -> {a, b} end))
      end
    end
  end

  describe "update_value!/3" do
    test "returns the editor, so it composes in a pipeline" do
      editor = Editor.open!(@form_pdf)

      assert ^editor = Form.update_value!(editor, "full_name", &String.upcase/1)
      assert {:ok, "JOHN DOE"} = Form.value(editor, "full_name")
    end

    test "raises for an unknown field name" do
      editor = Editor.open!(@form_pdf)

      assert_raise Error, fn ->
        Form.update_value!(editor, "no_such_field", &Function.identity/1)
      end
    end
  end

  describe "a name that is not UTF-8" do
    test "raises ArgumentError from every function that takes a name" do
      doc = Document.open!(@form_pdf)
      editor = Editor.open!(@form_pdf)
      name = <<255>>

      calls = [
        fn -> Form.field(doc, name) end,
        fn -> Form.value(doc, name) end,
        fn -> Form.field(editor, name) end,
        fn -> Form.value(editor, name) end,
        fn -> Form.put_value(editor, name, "x") end,
        fn -> Form.put_values(editor, [{name, "x"}]) end,
        fn -> Form.put_values(editor, %{name => "x"}) end,
        fn -> Form.update_value(editor, name, fn _ -> flunk("fun called") end) end
      ]

      for call <- calls do
        assert_raise ArgumentError, ~r/invalid name, expected a UTF-8 string: <<255>>/, call
      end

      refute Editor.modified?(editor)
    end
  end

  describe "signature fields" do
    test "are not reported by fields/1, from either source" do
      doc = Document.open!(@signature_pdf)
      editor = Editor.open!(@signature_pdf)

      # The fixture carries a `/Sig` field and a `/Tx` one; only the second is a
      # fillable form field, so only the second is reported.
      assert {:ok, [%Field.Text{name: "signer_name"}]} = Form.fields(doc)
      assert {:ok, [%Field.Text{name: "signer_name"}]} = Form.fields(editor)
    end

    test "answer :not_found from every function that takes a name" do
      editor = Editor.open!(@signature_pdf)

      # A direct write must reject a signature name even though reads omit it.
      assert {:error, %Error{reason: :not_found}} = Form.field(editor, "signature")
      assert {:error, %Error{reason: :not_found}} = Form.value(editor, "signature")

      # Not only the `nil` the field would report: setting a value replaces `/V`
      # outright, so a string destroys the signature dictionary just as
      # thoroughly as a null does.
      for value <- [nil, "x", true, ["a"]] do
        assert {:error, %Error{reason: :not_found}} =
                 Form.put_value(editor, "signature", value)
      end

      refute Editor.modified?(editor)
    end

    test "put_value!/3 raises the same error" do
      editor = Editor.open!(@signature_pdf)
      assert_raise Error, fn -> Form.put_value!(editor, "signature", nil) end
    end

    test "an ordinary field on the same document is still writable" do
      editor = Editor.open!(@signature_pdf)
      assert {:ok, ^editor} = Form.put_value(editor, "signer_name", "Bob")

      # The fixture's `/V` is an indirect reference, so an unguarded write would
      # replace it with `null` and the default garbage collection would drop the
      # signature dictionary entirely. Its `/Contents` still being here is what
      # says the guard held across a save.
      bytes = Editor.to_binary!(editor, compress: false)
      assert bytes =~ "DEADBEEF"

      assert {:ok, %Field.Text{value: "Bob"}} =
               Form.field(Document.from_binary!(bytes), "signer_name")
    end
  end

  describe "a signature typed on an ancestor" do
    # `inherited.leaf` is typed /Sig only on an ancestor. Reported as an
    # ordinary fillable field, a write to it would destroy the signature.

    test "is not reported by fields/1, from either source" do
      doc = Document.open!(@signature_edge_pdf)
      editor = Editor.open!(@signature_edge_pdf)

      # What survives: `inherited.typed`, which overrides the inherited `/Sig`
      # with its own `/Tx`; `shadowed`, whose *first* field is the text one; and
      # the `plain` control. Both sources must answer identically.
      names = fn source -> Enum.map(Form.fields!(source), & &1.name) end

      assert names.(doc) == ["inherited.typed", "shadowed", "plain"]
      assert names.(editor) == names.(doc)
    end

    test "answers :not_found from every function that takes a name" do
      editor = Editor.open!(@signature_edge_pdf)

      assert {:error, %Error{reason: :not_found}} = Form.field(editor, "inherited.leaf")
      assert {:error, %Error{reason: :not_found}} = Form.value(editor, "inherited.leaf")

      for value <- [nil, "x", true, ["a"]] do
        assert {:error, %Error{reason: :not_found}} =
                 Form.put_value(editor, "inherited.leaf", value)
      end

      refute Editor.modified?(editor)
    end

    test "keeps its signature dictionary across a save of the same document" do
      editor = Editor.open!(@signature_edge_pdf)

      assert {:error, %Error{reason: :not_found}} = Form.put_value(editor, "inherited.leaf", nil)
      assert {:ok, ^editor} = Form.put_value(editor, "plain", "written")

      # As above, the marker surviving shows the guard held across the save.
      bytes = Editor.to_binary!(editor, compress: false)
      assert bytes =~ "CAFEBABE"

      assert {:ok, %Field.Text{value: "written"}} =
               Form.field(Document.from_binary!(bytes), "plain")
    end

    test "does not make a kid carrying its own /FT unwritable" do
      editor = Editor.open!(@signature_edge_pdf)

      assert {:ok, ^editor} = Form.put_value(editor, "inherited.typed", "still a text field")
    end

    test "does not make a name whose first field is not one unwritable" do
      # `shadowed` is declared twice, `/Tx` first and `/Sig` second. The write
      # reaches the first, so refusing it would deny a caller the only field of
      # that name they can see.
      editor = Editor.open!(@signature_edge_pdf)

      assert {:ok, ^editor} = Form.put_value(editor, "shadowed", "written")

      bytes = Editor.to_binary!(editor, compress: false)

      assert {:ok, %Field.Text{value: "written"}} =
               Form.field(Document.from_binary!(bytes), "shadowed")
    end
  end

  describe "a cyclic field tree" do
    test "is refused rather than walked, from every function that reads one" do
      # `form_cyclic.pdf`'s only field is its own `/Kids` entry. Walking it
      # exhausts the native stack, so the refusal must come first.
      doc = Document.open!(@cyclic_pdf)
      editor = Editor.open!(@cyclic_pdf)

      assert {:error, %Error{reason: :invalid_pdf}} = Form.fields(doc)
      assert {:error, %Error{reason: :invalid_pdf}} = Form.fields(editor)
      assert {:error, %Error{reason: :invalid_pdf}} = Form.field(doc, "loop")
      assert {:error, %Error{reason: :invalid_pdf}} = Form.value(doc, "loop")
      assert {:error, %Error{reason: :invalid_pdf}} = Form.put_value(editor, "loop", "x")
    end

    test "does not stop the document being read otherwise" do
      doc = Document.open!(@cyclic_pdf)

      assert {:ok, 1} = Document.page_count(doc)
    end

    test "is refused when one page is marked for flattening, leaving the editor writable" do
      editor = Editor.open!(@cyclic_pdf)

      assert {:error, %Error{reason: :invalid_pdf}} = Form.flatten(editor, 0)
      refute Editor.modified?(editor)
      assert {:ok, _} = Editor.to_binary(editor)
    end

    test "can still be removed by flattening every page" do
      editor = Editor.open!(@cyclic_pdf)

      {:ok, flattened} = editor |> Form.flatten!() |> Editor.to_binary()

      assert {:ok, []} = flattened |> Document.from_binary!() |> Form.fields()
    end
  end

  describe "flatten/1" do
    test "returns the same editor and marks it modified" do
      editor = Editor.open!(@flatten_pdf)
      refute Editor.modified?(editor)

      assert {:ok, ^editor} = Form.flatten(editor)
      assert Editor.modified?(editor)
    end

    test "removes the AcroForm and the widgets from the written document" do
      editor = Editor.open!(@flatten_pdf)
      doc = Document.open!(@flatten_pdf)
      assert length(Document.annotations!(doc, 0)) == 4

      {:ok, flattened} = editor |> Form.flatten!() |> Editor.to_binary()
      {:ok, doc} = Document.from_binary(flattened)

      assert Form.fields!(doc) == []
      # Only the widgets go: the fixture's other annotation survives.
      assert doc |> Document.annotations!(0) |> Enum.map(& &1.subtype) == [:square]
    end

    # The widget assertion distinguishes page remapping from catalog-only removal.
    test "flattens the page that survives a deletion, not the one that was deleted" do
      editor = Editor.open!(@flatten_pdf)

      {:ok, flattened} =
        editor
        |> Editor.delete_page!(0)
        |> Form.flatten!()
        |> Editor.to_binary()

      {:ok, doc} = Document.from_binary(flattened)

      assert Form.fields!(doc) == []
      assert Document.annotations!(doc, 0) == []
    end

    test "is not an error for a document carrying no form" do
      editor = Editor.open!(@no_form_pdf)
      assert {:ok, ^editor} = Form.flatten(editor)
    end

    test "returns {:error, :closed} for a closed editor" do
      editor = Editor.open!(@flatten_pdf)
      :ok = Editor.close(editor)

      assert {:error, %Error{reason: :closed}} = Form.flatten(editor)
    end

    test "flatten!/1 raises for a closed editor" do
      editor = Editor.open!(@flatten_pdf)
      :ok = Editor.close(editor)

      assert_raise Error, fn -> Form.flatten!(editor) end
    end
  end

  describe "flatten/2" do
    test "keeps the fields whose widgets are on an unflattened page" do
      editor = Editor.open!(@flatten_pdf)

      {:ok, flattened} = editor |> Form.flatten!(0) |> Editor.to_binary()
      {:ok, doc} = Document.from_binary(flattened)

      assert Enum.map(Form.fields!(doc), & &1.name) == ["comments"]
    end

    test "returns {:error, :out_of_range} for a page past the end" do
      editor = Editor.open!(@flatten_pdf)

      assert {:error, %Error{reason: :out_of_range}} = Form.flatten(editor, 2)
    end

    test "raises for a negative page index" do
      editor = Editor.open!(@flatten_pdf)

      assert_raise FunctionClauseError, fn -> Form.flatten(editor, -1) end
    end
  end

  describe "flattening a value an earlier editor saved" do
    @unshown "holds characters outside Windows-1252, which flattening may not draw as written"

    defp saved(pairs) do
      editor = Editor.open!(@stale_pdf)
      bytes = editor |> Form.put_values!(pairs) |> Editor.to_binary!()
      :ok = Editor.close(editor)

      bytes
    end

    # Keep streams uncompressed for content assertions.
    defp flattened(editor, flatten \\ &Form.flatten!/1) do
      bytes = editor |> flatten.() |> Editor.to_binary!(compress: false)
      warnings = Editor.flatten_warnings!(editor)
      :ok = Editor.close(editor)

      {bytes, warnings}
    end

    defp draws?(bytes, text), do: bytes =~ "(#{text}) Tj"

    defp generated(bytes, text) do
      [object] = Regex.run(~r/BT\n(?:[^\n]*\n){3}\(#{Regex.escape(text)}\) Tj\nET/, bytes)

      object
    end

    defp generated_count(bytes), do: length(Regex.scan(~r/Td\n\([^)]*\) Tj\nET/, bytes))

    test "draws it as a flatten in the filling editor does" do
      pairs = [{"buyer", "Jane Doe"}, {"address", "123 Main St"}]

      {same, []} = @stale_pdf |> Editor.open!() |> Form.put_values!(pairs) |> flattened()
      {reopened, []} = pairs |> saved() |> Editor.from_binary!() |> flattened()

      # `buyer` sizes its text automatically, `address` names ten points.
      for bytes <- [same, reopened] do
        refute generated(bytes, "Jane Doe") =~ "/Helv 10 Tf"
        assert generated(bytes, "123 Main St") =~ "/Helv 10 Tf"
      end
    end

    test "draws nothing for a field that was never filled" do
      {bytes, warnings} =
        [{"buyer", "Jane Doe"}] |> saved() |> Editor.from_binary!() |> flattened()

      assert warnings == []
      assert generated_count(bytes) == 1
    end

    test "leaves an appearance that already shows text" do
      {bytes, warnings} = @stale_pdf |> Editor.open!() |> flattened()

      assert warnings == []
      assert generated_count(bytes) == 0
      assert bytes =~ "0.25 0.5 0.75 rg\nBT /Helv 10 Tf 2 5 Td (Kept) Tj"
      # `commented` shows its text through a string a comment follows.
      refute draws?(bytes, "Seen")
    end

    test "still draws a field that has no appearance" do
      {bytes, warnings} = [{"noap", "No AP"}] |> saved() |> Editor.from_binary!() |> flattened()

      assert warnings == []
      assert draws?(bytes, "No AP")
    end

    test "draws a combo box selection" do
      {bytes, warnings} = [{"state", "NC"}] |> saved() |> Editor.from_binary!() |> flattened()

      assert warnings == []
      assert draws?(bytes, "NC")
    end

    test "leaves a check box to its own appearance states" do
      {bytes, warnings} = [{"agree", true}] |> saved() |> Editor.from_binary!() |> flattened()

      assert warnings == []
      assert generated_count(bytes) == 0
    end

    @tag :tmp_dir
    test "draws a value an incremental save wrote", %{tmp_dir: tmp_dir} do
      path = Path.join(tmp_dir, "filled.pdf")
      File.cp!(@stale_pdf, path)

      editor = Editor.open!(path)
      editor |> Form.put_value!("address", "123 Main St") |> Editor.save!(path, incremental: true)
      :ok = Editor.close(editor)

      {bytes, warnings} = path |> Editor.open!() |> flattened()

      assert warnings == []
      assert draws?(bytes, "123 Main St")
    end

    test "redraws only the fields on the page being flattened" do
      pairs = [{"buyer", "José"}, {"later", "Later"}]

      {bytes, warnings} =
        pairs |> saved() |> Editor.from_binary!() |> flattened(&Form.flatten!(&1, 1))

      assert warnings == []
      assert draws?(bytes, "Later")

      {:ok, doc} = Document.from_binary(bytes)
      assert Form.value!(doc, "buyer") == "José"
    end

    test "draws accented text in the font's own encoding" do
      {bytes, warnings} =
        [{"buyer", "José"}, {"noap", "Zoë"}] |> saved() |> Editor.from_binary!() |> flattened()

      assert warnings == []

      {:ok, doc} = Document.from_binary(bytes)
      text = Document.text!(doc, 0)
      assert text =~ "José"
      assert text =~ "Zoë"
    end

    test "reports a stored value the field's font cannot show" do
      {_bytes, warnings} =
        [{"buyer", "Привет"}] |> saved() |> Editor.from_binary!() |> flattened()

      assert warnings == ["field 'buyer' #{@unshown}"]
    end

    test "masks a password field" do
      {bytes, warnings} =
        [{"secret", "hunter2"}] |> saved() |> Editor.from_binary!() |> flattened()

      assert warnings == []
      refute draws?(bytes, "hunter2")
      assert draws?(bytes, "*******")
    end

    test "draws every widget of a field" do
      {bytes, warnings} = [{"multi", "Twice"}] |> saved() |> Editor.from_binary!() |> flattened()

      assert warnings == []
      assert length(Regex.scan(~r/\(Twice\) Tj/, bytes)) == 2
    end

    # `wide` spells its name in UTF-16 and `indirect` holds it by reference.
    test "draws a field its widget does not name in plain bytes, in either editor" do
      pairs = [{"wide", "Wide"}, {"indirect", "Held"}]

      {same, []} = @stale_pdf |> Editor.open!() |> Form.put_values!(pairs) |> flattened()
      {reopened, []} = pairs |> saved() |> Editor.from_binary!() |> flattened()

      for bytes <- [same, reopened], {_name, text} <- pairs do
        assert draws?(bytes, text)
      end
    end

    test "keeps a hidden field's value off the page, and says nothing of it" do
      {bytes, warnings} =
        [{"hidden", "Unseen"}] |> saved() |> Editor.from_binary!() |> flattened()

      assert warnings == []
      refute draws?(bytes, "Unseen")
    end

    test "draws a value whose appearance holds only an empty text operand" do
      {bytes, warnings} =
        [{"emptied", "First"}] |> saved() |> Editor.from_binary!() |> flattened()

      assert warnings == []
      assert draws?(bytes, "First")
    end

    # The second `twin` and the second `claimed` show text of their own, and the
    # other `city` is blank.
    test "draws only the field that was filled when another widget shares its name" do
      for {name, other} <- [{"twin", "Other"}, {"claimed", "Stray"}, {"party.city", nil}] do
        {bytes, warnings} = [{name, "First"}] |> saved() |> Editor.from_binary!() |> flattened()

        assert warnings == []
        assert length(Regex.scan(~r/\(First\) Tj/, bytes)) == 1
        assert is_nil(other) or draws?(bytes, other)
      end
    end
  end

  describe "flatten warnings for a value set in the same editor" do
    test "name a field with a widget the value does not reach" do
      editor = Editor.open!(@stale_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Form.put_value!(editor, "multi", "Twice")
      assert Editor.flatten_warnings!(editor) == []

      Form.flatten!(editor)

      expected = [
        "field 'multi' holds a value that flattening could not draw into its appearance"
      ]

      assert Editor.flatten_warnings!(editor) == expected

      refute Editor.to_binary!(editor, compress: false) =~ "(Twice) Tj"
      Editor.to_binary!(editor)
      assert Editor.flatten_warnings!(editor) == expected

      Form.put_value!(editor, "multi", nil)
      assert Editor.flatten_warnings!(editor) == []
    end

    test "report text the font cannot show once the write tries it" do
      editor = Editor.open!(@stale_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor |> Form.put_value!("buyer", "Привет") |> Form.flatten!() |> Editor.to_binary!()
      assert [warning] = Editor.flatten_warnings!(editor)
      assert warning =~ "U+041F"

      editor |> Form.put_value!("buyer", "Jose") |> Editor.to_binary!()
      assert Editor.flatten_warnings!(editor) == []
    end

    test "name a field whose value may land on another field's widget" do
      editor = Editor.open!(@stale_pdf)
      on_exit(fn -> Editor.close(editor) end)

      bytes =
        editor
        |> Form.put_value!("party.city", "Raleigh")
        |> Form.flatten!()
        |> Editor.to_binary!(compress: false)

      assert Editor.flatten_warnings!(editor) == [
               "field 'party.city' shares its name with another widget, so flattening may " <>
                 "draw its value there as well"
             ]

      assert length(Regex.scan(~r/\(Raleigh\) Tj/, bytes)) == 2
    end

    test "name a field whose value lands on a widget outside the form" do
      editor = Editor.open!(@stale_pdf)
      on_exit(fn -> Editor.close(editor) end)

      bytes =
        editor
        |> Form.put_value!("claimed", "Replacement")
        |> Form.flatten!()
        |> Editor.to_binary!(compress: false)

      assert Editor.flatten_warnings!(editor) == [
               "field 'claimed' shares its name with another widget, so flattening may " <>
                 "draw its value there as well"
             ]

      assert length(Regex.scan(~r/\(Replacement\) Tj/, bytes)) == 2
    end

    test "say nothing for a page that has been deleted" do
      editor = Editor.open!(@stale_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor |> Form.put_value!("multi", "Twice") |> Form.flatten!()
      assert [_] = Editor.flatten_warnings!(editor)

      Editor.delete_page!(editor, 0)
      assert Editor.flatten_warnings!(editor) == []
    end

    test "say nothing for a page that is not flattened" do
      editor = Editor.open!(@stale_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor |> Form.put_value!("multi", "Twice") |> Form.flatten!(1)

      assert Editor.flatten_warnings!(editor) == []
    end
  end

  # Two text fields, and a signature whose FieldMDP transform locks `second`.
  defp field_locked_pdf(type \\ "/Sig") do
    objects = [
      "<< /Type /Catalog /Pages 2 0 R /AcroForm << /Fields [4 0 R 5 0 R 6 0 R] >> >>",
      "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
      "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] >>",
      "<< /FT /Tx /T (first) /V (a) >>",
      "<< /FT /Tx /T (second) /V (b) >>",
      "<< /FT #{type} /T (signature) /V 7 0 R >>",
      "<< /Type /Sig /Filter /Adobe.PPKLite /SubFilter /adbe.pkcs7.detached " <>
        "/ByteRange [0 10 20 10] /Contents <00> /Reference [<< /Type /SigRef " <>
        "/TransformMethod /FieldMDP /TransformParams << /Type /TransformParams " <>
        "/Action /Include /Fields [(second)] /V /1.2 >> >>] >>",
      "/Sig"
    ]

    RawPdf.build(objects)
  end
end
