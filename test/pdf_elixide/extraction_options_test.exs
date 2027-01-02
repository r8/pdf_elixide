defmodule PdfElixide.ExtractionOptionsTest do
  @moduledoc false
  use ExUnit.Case, async: true

  import PdfElixide.Handles
  import PdfElixide.TestHelpers
  import PdfElixide.Untyped

  alias PdfElixide.Document
  alias PdfElixide.Document.Page
  alias PdfElixide.Geometry.Rect

  @fixtures Path.join([__DIR__, "..", "fixtures"])
  @valid_pdf Path.join(@fixtures, "sample.pdf")
  @table_pdf Path.join(@fixtures, "table.pdf")
  @extraction_pdf Path.join(@fixtures, "extraction.pdf")
  @markdown_pdf Path.join(@fixtures, "markdown.pdf")
  @structured_pdf Path.join(@fixtures, "structured.pdf")
  @clipped_text_pdf Path.join(@fixtures, "clipped_text.pdf")
  @clip_limits_pdf Path.join(@fixtures, "clip_limits.pdf")

  # Page indices within @extraction_pdf.
  @columns 0
  @artifacts 1
  @markup 2
  @ruleless 3

  describe "text/3" do
    setup do: %{doc: open(@extraction_pdf), table_doc: open(@table_pdf)}

    test ":extract_tables false drops the inline table rendering", %{table_doc: doc} do
      refute Document.text!(doc, 0, extract_tables: false) == Document.text!(doc, 0)
    end

    test ":expand_ligatures splits U+FB01 into its component letters", %{doc: doc} do
      assert Document.text!(doc, @markup) =~ "coﬁn"
      refute Document.text!(doc, @markup) =~ "cofin"

      assert Document.text!(doc, @markup, expand_ligatures: true) =~ "cofin"
      refute Document.text!(doc, @markup, expand_ligatures: true) =~ "coﬁn"
    end

    test ":region keeps only the text overlapping it", %{doc: doc} do
      [first | _] = Document.text_lines!(doc, @ruleless)
      text = Document.text!(doc, @ruleless, region: first.bbox)

      assert text =~ "Region"
      refute text =~ "North"
    end

    test ":region filters whole spans, not individual glyphs", %{doc: doc} do
      # `text` filters spans; `chars` filters glyphs within the same half-span.
      [first | _] = Document.spans!(doc, @ruleless)
      %Rect{x: x, y: y, width: w, height: h} = first.bbox
      half = %Rect{x: x, y: y, width: w / 2, height: h}

      assert Document.text!(doc, @ruleless, region: half) == "Region"

      assert Enum.map_join(Document.chars!(doc, @ruleless, region: half), & &1.text) == "Reg"
    end

    test ":exclude_regions drops the text overlapping them", %{doc: doc} do
      [first | _] = Document.text_lines!(doc, @ruleless)
      text = Document.text!(doc, @ruleless, exclude_regions: [first.bbox])

      refute text =~ "Region"
      assert text =~ "North"
    end

    test ":exclude_inks drops a Separation-inked line", %{doc: doc} do
      assert Document.text!(doc, @markup) =~ "Spot inked line"
      refute Document.text!(doc, @markup, exclude_inks: ["SpotRed"]) =~ "Spot inked line"
    end

    test ":exclude_layers drops an optional-content layer", %{doc: doc} do
      assert Document.text!(doc, @markup) =~ "Layered watermark line"

      refute Document.text!(doc, @markup, exclude_layers: ["Watermark"]) =~
               "Layered watermark line"
    end

    test "an unmatched ink or layer name leaves the text alone", %{doc: doc} do
      assert Document.text!(doc, @markup, exclude_inks: ["NoSuchInk"]) ==
               Document.text!(doc, @markup)
    end

    test "the whole-document arity separates pages with a form feed", %{doc: doc} do
      assert Document.text!(doc, []) |> String.split("\f") |> length() == 5
    end

    test "options apply to every page of the whole-document arity", %{doc: doc} do
      assert Document.text!(doc, expand_ligatures: true) =~ "cofin"
      refute Document.text!(doc, expand_ligatures: true) =~ "coﬁn"
    end
  end

  describe "to_plain_text/3" do
    setup do
      %{doc: open(@extraction_pdf), table_doc: open(@table_pdf), form_doc: open(@markdown_pdf)}
    end

    test ":include_form_fields false drops the widget's value", %{form_doc: doc} do
      assert Document.to_plain_text!(doc, 0) =~ "John Doe"
      refute Document.to_plain_text!(doc, 0, include_form_fields: false) =~ "John Doe"
    end

    test ":extract_tables false drops the column-aligned rendering", %{table_doc: doc} do
      assert Document.to_plain_text!(doc, 0) =~ "Age       0.042"
      refute Document.to_plain_text!(doc, 0, extract_tables: false) =~ "Age       0.042"
    end

    test ":table_detection reaches the detector", %{table_doc: doc} do
      assert Document.to_plain_text!(doc, 0, table_detection: [min_table_cells: 999]) ==
               Document.to_plain_text!(doc, 0, extract_tables: false)
    end

    test "every :reading_order value is accepted", %{doc: doc} do
      # Acceptance rather than divergence: no fixture page here is laid out so
      # that the three strategies order it differently.
      for order <- [:structure_tree, :column_aware, :top_to_bottom] do
        assert Document.to_plain_text!(doc, @columns, reading_order: order) =~ "Alpha one"
      end
    end

    test "a paragraph reflows where text/3 keeps the line break", %{form_doc: doc} do
      assert Document.text!(doc, 0) =~ "Markdown Fixture\nBody paragraph text."
      assert Document.to_plain_text!(doc, 0) =~ "Markdown Fixture Body paragraph text."
    end

    test "the whole-document arity separates pages with its own break", %{doc: doc} do
      assert Document.to_plain_text!(doc, []) |> String.split("\n\n---\n\n") |> length() == 5
    end
  end

  describe "words/3" do
    setup do: %{doc: open(@extraction_pdf)}

    test ":include_artifacts false drops an /Artifact-tagged running header", %{doc: doc} do
      assert "Running" in texts(Document.words!(doc, @artifacts))
      refute "Running" in texts(Document.words!(doc, @artifacts, include_artifacts: false))
    end

    test ":region keeps only the words overlapping it", %{doc: doc} do
      [first | _] = Document.words!(doc, @ruleless)

      assert texts(Document.words!(doc, @ruleless, region: first.bbox)) == ["Region"]
    end

    test ":region_mode distinguishes partial from full containment", %{doc: doc} do
      [first | _] = Document.words!(doc, @ruleless)
      %Rect{} = bbox = first.bbox
      half = %{bbox | width: bbox.width / 2}

      assert length(Document.words!(doc, @ruleless, region: half)) == 1
      assert Document.words!(doc, @ruleless, region: half, region_mode: :fully_contained) == []

      assert Document.words!(doc, @ruleless, region: half, region_mode: {:min_overlap, 0.9}) ==
               []
    end

    test "a reversed-corner region normalizes instead of matching nothing", %{doc: doc} do
      [first | _] = Document.words!(doc, @ruleless)
      %Rect{} = bbox = first.bbox

      # Same area, corners the other way round. A reversed rect must normalize
      # rather than reach the filter with a negative width and match nothing.
      reversed = %Rect{
        x: bbox.x + bbox.width,
        y: bbox.y + bbox.height,
        width: -bbox.width,
        height: -bbox.height
      }

      assert texts(Document.words!(doc, @ruleless, region: reversed)) ==
               texts(Document.words!(doc, @ruleless, region: bbox))
    end

    test ":region composes with the other options rather than replacing them", %{doc: doc} do
      [first | _] = Document.words!(doc, @artifacts)
      assert first.text == "Running"

      # Upstream's own `extract_words_in_rect` would discard `:include_artifacts`;
      # applying the region ourselves keeps both live.
      assert Document.words!(doc, @artifacts,
               region: first.bbox,
               include_artifacts: false
             ) == []
    end
  end

  describe "text_lines/3" do
    setup do: %{doc: open(@extraction_pdf)}

    test ":include_artifacts false drops the running header line", %{doc: doc} do
      assert Enum.any?(Document.text_lines!(doc, @artifacts), &(&1.text =~ "Running"))

      refute Enum.any?(
               Document.text_lines!(doc, @artifacts, include_artifacts: false),
               &(&1.text =~ "Running")
             )
    end
  end

  describe "chars/3" do
    setup do: %{doc: open(@extraction_pdf)}

    test ":region keeps only the characters overlapping it", %{doc: doc} do
      [first | _] = Document.words!(doc, @ruleless)
      chars = Document.chars!(doc, @ruleless, region: first.bbox)

      assert Enum.map_join(chars, & &1.text) == "Region"
    end

    test ":exclude_inks drops a Separation-inked line's characters", %{doc: doc} do
      all = Enum.map_join(Document.chars!(doc, @markup), & &1.text)

      filtered =
        Enum.map_join(Document.chars!(doc, @markup, exclude_inks: ["SpotRed"]), & &1.text)

      assert all =~ "Spot"
      refute filtered =~ "Spot"
    end

    test ":exclude_layers drops an optional-content layer's characters", %{doc: doc} do
      filtered =
        Enum.map_join(Document.chars!(doc, @markup, exclude_layers: ["Watermark"]), & &1.text)

      refute filtered =~ "watermark"
    end
  end

  describe "spans/3" do
    setup do: %{doc: open(@extraction_pdf)}

    test ":span_merging merge_tm_tj_runs false returns the runs in stream order",
         %{doc: doc} do
      # The columns are too far apart for either setting to merge a row, so
      # the option only changes the order.
      assert texts(Document.spans!(doc, @columns)) == [
               "Alpha one",
               "Beta one",
               "Alpha two",
               "Beta two",
               "Alpha three",
               "Beta three",
               "Alpha four",
               "Beta four"
             ]

      assert texts(Document.spans!(doc, @columns, span_merging: [merge_tm_tj_runs: false])) == [
               "Alpha one",
               "Alpha two",
               "Alpha three",
               "Alpha four",
               "Beta one",
               "Beta two",
               "Beta three",
               "Beta four"
             ]
    end

    test ":span_merging accepts a preset with per-field overrides", %{doc: doc} do
      assert texts(
               Document.spans!(doc, @columns,
                 span_merging: [preset: :conservative, merge_tm_tj_runs: false]
               )
             ) == texts(Document.spans!(doc, @columns, span_merging: [merge_tm_tj_runs: false]))
    end

    test ":span_merging accepts a nested :adaptive config", %{doc: doc} do
      # The preset resolves in Rust, so the assertion is that the nested config
      # decodes and reaches it. On this fixture it lands on the same grouping
      # `merge_tm_tj_runs: false` produces, not on the default's.
      assert texts(
               Document.spans!(doc, @columns,
                 span_merging: [
                   preset: :adaptive,
                   adaptive: [min_samples: 2, median_multiplier: 2.0]
                 ]
               )
             ) ==
               texts(Document.spans!(doc, @columns, span_merging: [merge_tm_tj_runs: false]))
    end

    test ":reading_order is accepted for every strategy", %{doc: doc} do
      # The assertion is that each value decodes and returns the full span set,
      # not that the three differ: this fixture has no structure tree and its
      # two columns share every baseline, so none of them reorders it.
      for order <- [:top_to_bottom, :column_aware, :structure_tree] do
        assert length(Document.spans!(doc, @columns, reading_order: order)) == 8
      end
    end

    test ":reading_order rejects :structure", %{doc: doc} do
      assert_raise ArgumentError, ~r/:reading_order/, fn ->
        Document.spans(doc, @columns, reading_order: :structure)
      end
    end

    test ":exclude_layers drops a layer's spans", %{doc: doc} do
      refute Enum.any?(
               Document.spans!(doc, @markup, exclude_layers: ["Watermark"]),
               &(&1.text =~ "watermark")
             )
    end

    test ":region keeps only the spans overlapping it", %{doc: doc} do
      [first | _] = Document.spans!(doc, @ruleless)

      assert texts(Document.spans!(doc, @ruleless, region: first.bbox)) == [first.text]
    end
  end

  describe "tables/3" do
    setup do: %{doc: open(@extraction_pdf), table_doc: open(@table_pdf)}

    test ":min_table_cells rejects a grid that is too small", %{table_doc: doc} do
      assert length(Document.tables!(doc, 0)) == 1
      assert Document.tables!(doc, 0, min_table_cells: 999) == []
    end

    test ":preset is accepted", %{doc: doc, table_doc: table} do
      assert [_] = Document.tables!(table, 0, preset: :strict)
      assert [_] = Document.tables!(doc, @ruleless, preset: :strict)
      assert length(Document.tables!(doc, @ruleless)) == 1
    end

    test ":enabled false turns detection off", %{table_doc: doc} do
      assert Document.tables!(doc, 0, enabled: false) == []
    end

    test ":region keeps only the tables overlapping it", %{doc: doc} do
      [table] = Document.tables!(doc, @ruleless)
      far_away = %Rect{x: 0.0, y: 0.0, width: 10.0, height: 10.0}

      assert length(Document.tables!(doc, @ruleless, region: table.bbox)) == 1
      assert Document.tables!(doc, @ruleless, region: far_away) == []
    end

    test ":region keeps the caller's detection config", %{doc: doc} do
      [table] = Document.tables!(doc, @ruleless)

      # Upstream's own `extract_tables_in_rect` would substitute its :relaxed
      # preset here; ours passes the config through, so the cell floor still
      # rejects the table.
      assert Document.tables!(doc, @ruleless, region: table.bbox, min_table_cells: 999) == []
    end

    test ":region_mode decides how a region matches", %{doc: doc} do
      [table] = Document.tables!(doc, @ruleless)
      %Rect{x: x, y: y, width: w, height: h} = table.bbox
      inset = %Rect{x: x + w / 4, y: y + h / 4, width: w / 2, height: h / 2}

      # Each extraction mints a fresh handle, so compare without `:ref`.
      without_ref = fn tables -> Enum.map(tables, &Map.delete(&1, :ref)) end

      assert without_ref.(Document.tables!(doc, @ruleless, region: inset)) ==
               without_ref.(
                 Document.tables!(doc, @ruleless, region: inset, region_mode: :intersects)
               )

      assert length(Document.tables!(doc, @ruleless, region: inset)) == 1
      assert Document.tables!(doc, @ruleless, region: inset, region_mode: :fully_contained) == []

      assert length(
               Document.tables!(doc, @ruleless, region: table.bbox, region_mode: :fully_contained)
             ) ==
               1

      # The inset covers a quarter of the table's own area.
      assert length(
               Document.tables!(doc, @ruleless, region: inset, region_mode: {:min_overlap, 0.2})
             ) == 1

      assert Document.tables!(doc, @ruleless, region: inset, region_mode: {:min_overlap, 0.9}) ==
               []
    end
  end

  describe "structured/3" do
    # In @structured_pdf: page 2 holds one body span per side of the page
    # midpoint, too few for the gutter detector.
    @sparse 2

    setup do: %{doc: open(@structured_pdf)}

    test ":column_mode :auto leaves a sparse page as one region", %{doc: doc} do
      assert [%{kind: :body, column: nil, text: "Left alone Right alone", spans: [_, _]}] =
               Document.structured!(doc, @sparse).regions
    end

    test ":column_mode :two splits it at the page midpoint", %{doc: doc} do
      assert [%{column: 0, text: "Left alone"}, %{column: 1, text: "Right alone"}] =
               Document.structured!(doc, @sparse, column_mode: :two).regions
    end

    test ":column_mode :single matches :auto there", %{doc: doc} do
      assert Document.structured!(doc, @sparse, column_mode: :single) ==
               Document.structured!(doc, @sparse)
    end
  end

  describe "text hidden by a clipping path" do
    setup do
      {:ok, doc: Document.open!(@clipped_text_pdf)}
    end

    test "chars omit clipped glyphs with and without filters", %{doc: doc} do
      text = fn chars -> Enum.map_join(chars, & &1.text) end

      assert text.(Document.chars!(doc)) == "HeaderAlphaHeaderBravo"
      assert text.(Document.chars!(doc, 0)) == "HeaderAlpha"
      assert text.(Document.chars!(doc, 0, exclude_layers: ["none"])) == "HeaderAlpha"
      assert text.(Page.chars!(Document.page!(doc, 1))) == "HeaderBravo"
    end

    test "text, words, lines, spans and search omit clipped text", %{doc: doc} do
      for extract <- [&Document.words!/2, &Document.text_lines!/2, &Document.spans!/2] do
        assert Enum.map(extract.(doc, 0), & &1.text) == ["Header", "Alpha"]
      end

      refute Document.text!(doc) =~ "Ghost"
      assert Document.search!(doc, "Ghost") == []
    end

    test "running regions omit clipped headers", %{doc: doc} do
      assert %{0 => [%{text: "Header"}], 1 => [%{text: "Header"}]} =
               Document.running_regions!(doc)
    end

    # Only the S of "Sliver" clears the visibility threshold.
    test "triangles use their bounding box and chars check individual glyphs" do
      doc = Document.open!(@clip_limits_pdf)

      assert Enum.map_join(Document.chars!(doc, 0), & &1.text) == "GhostParS"
      assert Enum.map(Document.words!(doc, 0), & &1.text) == ["Ghost", "Partial"]
      assert Enum.map(Document.spans!(doc, 0), & &1.text) == ["Ghost", "Partial"]
      assert Document.text!(doc, 0) =~ "Ghost"
      assert Document.text!(doc, 0) =~ "Partial"
      refute Document.text!(doc, 0) =~ "S"
      assert Document.search!(doc, "Sliver") == []
    end

    test "even-odd holes and 66 rectangles use bounding boxes, and chars keep spaces" do
      doc = Document.open!(@clip_limits_pdf)

      assert Enum.map_join(Document.chars!(doc, 1), & &1.text) == "HoleBetween "
      assert Enum.map(Document.words!(doc, 1), & &1.text) == ["Hole", "Between"]
      assert Enum.map(Document.spans!(doc, 1), & &1.text) == ["Hole", "Between"]
      refute Document.text!(doc, 1) =~ "Side"
    end
  end

  describe "Page delegates" do
    setup do: %{doc: open(@extraction_pdf)}

    test "each extractor forwards its options", %{doc: doc} do
      artifacts = Document.page!(doc, @artifacts)
      markup = Document.page!(doc, @markup)
      ruleless = Document.page!(doc, @ruleless)

      assert Page.text!(markup, expand_ligatures: true) =~ "cofin"
      refute "Running" in texts(Page.words!(artifacts, include_artifacts: false))

      refute Enum.any?(
               Page.text_lines!(artifacts, include_artifacts: false),
               &(&1.text =~ "Running")
             )

      refute Enum.map_join(Page.chars!(markup, exclude_inks: ["SpotRed"]), & &1.text) =~ "Spot"
      assert length(Page.spans!(ruleless, span_merging: [merge_tm_tj_runs: false])) == 12
      assert Page.tables!(ruleless, min_table_cells: 999) == []
    end

    test "no options still matches the document-level default", %{doc: doc} do
      page = Document.page!(doc, @columns)

      assert Page.text!(page) == Document.text!(doc, @columns)
      assert Page.words!(page) == Document.words!(doc, @columns)
    end
  end

  describe ":min_overlap range" do
    setup do: %{doc: open(@extraction_pdf)}

    test "a ratio outside 0.0..1.0 is rejected on both sides", %{doc: doc} do
      [first | _] = Document.words!(doc, @ruleless)

      for ratio <- [-0.1, -1.0, 1.1, 2.0] do
        error =
          assert_raise ArgumentError, fn ->
            Document.words(doc, @ruleless,
              region: first.bbox,
              region_mode: {:min_overlap, ratio}
            )
          end

        message = Exception.message(error)

        assert message =~ ":region_mode"
        assert message =~ "from 0.0 to 1.0"
        # The ratio echoes back in the float form it was passed, not as an
        # integer-looking `-1`.
        assert message =~ inspect(ratio)
      end
    end

    test ":exclude_regions_mode is checked too", %{doc: doc} do
      [first | _] = Document.words!(doc, @ruleless)

      # This is the arm where an unchecked ratio does the most damage: a
      # negative one matches every object, so the exclusion would silently
      # empty the page instead of dropping one region.
      assert_raise ArgumentError, ~r/:exclude_regions_mode/, fn ->
        Document.text(doc, @ruleless,
          exclude_regions: [first.bbox],
          exclude_regions_mode: {:min_overlap, -1.0}
        )
      end
    end

    test "every extractor that takes a mode rejects it", %{doc: doc} do
      [first | _] = Document.words!(doc, @ruleless)
      opts = [region: first.bbox, region_mode: {:min_overlap, 2.0}]

      for call <- [
            fn -> Document.text(doc, @ruleless, opts) end,
            fn -> Document.chars(doc, @ruleless, opts) end,
            fn -> Document.words(doc, @ruleless, opts) end,
            fn -> Document.text_lines(doc, @ruleless, opts) end,
            fn -> Document.spans(doc, @ruleless, opts) end,
            fn -> Document.tables(doc, @ruleless, opts) end,
            # …and the whole-document arities, which validate before looping.
            fn -> Document.text(doc, opts) end,
            fn -> Document.chars(doc, opts) end,
            fn -> Document.words(doc, opts) end,
            fn -> Document.text_lines(doc, opts) end,
            fn -> Document.spans(doc, opts) end,
            fn -> Document.tables(doc, opts) end
          ] do
        assert_raise ArgumentError, ~r/:region_mode/, call
      end
    end

    test "a ratio that is not a number falls through to the NIF's decoder", %{doc: doc} do
      # The Elixir pre-check owns the *range* only; type checking stays in one
      # place. Either way the caller gets an `ArgumentError` naming the field.
      assert_raise ArgumentError, ~r/:region_mode/, fn ->
        Document.words(doc, @ruleless, region_mode: {:min_overlap, :half})
      end
    end

    test "the in-range boundaries are accepted", %{doc: doc} do
      [first | _] = Document.words!(doc, @ruleless)

      assert texts(
               Document.words!(doc, @ruleless,
                 region: first.bbox,
                 region_mode: {:min_overlap, 1.0}
               )
             ) == ["Region"]

      assert Document.words!(doc, @ruleless,
               region: first.bbox,
               region_mode: {:min_overlap, 0.0}
             ) != []
    end

    test "{:min_overlap, 0.0} matches objects that do not touch the region", %{doc: doc} do
      # A non-overlapping object scores 0.0, which satisfies a 0.0 threshold.
      far_away = %Rect{x: 0.0, y: 0.0, width: 1.0, height: 1.0}
      all = Document.words!(doc, @ruleless)

      assert Document.words!(doc, @ruleless, region: far_away) == []

      assert length(
               Document.words!(doc, @ruleless, region: far_away, region_mode: {:min_overlap, 0.0})
             ) ==
               length(all)
    end
  end

  describe "routing exclusivities" do
    setup do: %{doc: open(@extraction_pdf)}

    @rect %Rect{x: 0.0, y: 0.0, width: 10.0, height: 10.0}

    test "a text filter refuses every option it would drop", %{doc: doc} do
      for {key, value} <- [
            extract_tables: false,
            expand_ligatures: true,
            table_detection: [preset: :strict],
            exclude_regions: [@rect],
            exclude_regions_mode: :fully_contained
          ],
          filter <- [:exclude_layers, :exclude_inks] do
        opts = [{filter, ["Watermark"]}, {key, value}]

        error = assert_raise(ArgumentError, fn -> Document.text(doc, @markup, opts) end)
        assert Exception.message(error) =~ inspect(key)
        assert Exception.message(error) =~ inspect(filter)

        assert_raise ArgumentError, ~r/#{inspect(key)}/, fn -> Document.text(doc, opts) end

        assert_raise ArgumentError, ~r/#{inspect(key)}/, fn ->
          doc |> Document.page!(@markup) |> Page.text(opts)
        end
      end
    end

    test "a text filter still combines with its region and explicit defaults", %{doc: doc} do
      assert {:ok, _} =
               Document.text(doc, @markup,
                 exclude_inks: ["SpotRed"],
                 region: @rect,
                 region_mode: :fully_contained,
                 extract_tables: true,
                 expand_ligatures: false,
                 table_detection: nil,
                 exclude_regions: [],
                 exclude_regions_mode: :intersects
               )
    end

    test "an empty text filter is not a route", %{doc: doc} do
      assert Document.text!(doc, @markup, exclude_layers: [], extract_tables: false) ==
               Document.text!(doc, @markup, extract_tables: false)
    end

    test ":span_merging refuses every option it would drop", %{doc: doc} do
      for {key, value} <- [
            reading_order: :column_aware,
            exclude_layers: ["Watermark"],
            exclude_inks: ["SpotRed"]
          ] do
        opts = [{:span_merging, [merge_tm_tj_runs: false]}, {key, value}]

        error = assert_raise(ArgumentError, fn -> Document.spans(doc, @markup, opts) end)
        assert Exception.message(error) =~ inspect(key)
        assert Exception.message(error) =~ ":span_merging"

        assert_raise ArgumentError, ~r/#{inspect(key)}/, fn -> Document.spans(doc, opts) end

        assert_raise ArgumentError, ~r/#{inspect(key)}/, fn ->
          doc |> Document.page!(@markup) |> Page.spans(opts)
        end
      end
    end

    test ":span_merging still combines with its region and explicit defaults", %{doc: doc} do
      assert {:ok, _} =
               Document.spans(doc, @markup,
                 span_merging: [],
                 region: @rect,
                 reading_order: :top_to_bottom,
                 exclude_layers: [],
                 exclude_inks: []
               )
    end
  end

  describe "option errors" do
    setup do: %{doc: open(@valid_pdf)}

    test "a declared key with a wrong-typed value raises, naming the key", %{doc: doc} do
      assert_raise ArgumentError, ~r/:include_artifacts/, fn ->
        Document.words(doc, 0, include_artifacts: "yes")
      end
    end

    test "a region is checked as 32-bit floats", %{doc: doc} do
      big = %Rect{x: 10_000_000_000_000_000_000, y: 0, width: 1, height: 1}
      assert {:ok, []} = Document.chars(doc, 0, region: big)

      # Both corners fit; the distance between them does not.
      wide = %Rect{x: -3.0e38, y: 0.0, width: 6.0e38, height: 1.0}

      assert_raise ArgumentError,
                   ~r/^invalid :region, expected a width and height that fit/,
                   fn ->
                     Document.words(doc, 0, region: wide)
                   end

      assert_raise ArgumentError,
                   ~r/^invalid :exclude_regions, expected a width and height that fit/,
                   fn ->
                     Document.text(doc, 0, exclude_regions: [wide])
                   end
    end

    test "a bad value inside a nested option map names the outer field", %{doc: doc} do
      # Rustler reports the field it failed to decode, and for a nested map
      # that is the nesting key rather than the offending leaf.
      assert_raise ArgumentError, ~r/:detection/, fn ->
        Document.tables(doc, 0, preset: :nope)
      end
    end

    test "a wrong-typed nested option value raises, naming the outer key", %{doc: doc} do
      # Wrong shapes must reach the decoder so the error names the public option,
      # not a private builder.
      for {call, field} <- [
            {fn -> Document.text(doc, 0, table_detection: :bad) end, ":table_detection"},
            {fn -> Document.spans(doc, 0, span_merging: :bad) end, ":span_merging"},
            {fn -> Document.spans(doc, 0, span_merging: [adaptive: :bad]) end, ":span_merging"}
          ] do
        assert_raise ArgumentError, ~r/#{field}/, call
      end
    end

    test "an unknown key nested inside an option map raises too", %{doc: doc} do
      assert_raise ArgumentError, ~r/:no_such_option/, fn ->
        Document.spans(doc, 0, span_merging: [no_such_option: true])
      end

      assert_raise ArgumentError, ~r/:no_such_option/, fn ->
        Document.spans(doc, 0, span_merging: [adaptive: [no_such_option: true]])
      end

      assert_raise ArgumentError, ~r/:no_such_option/, fn ->
        Document.text(doc, 0, table_detection: [no_such_option: true])
      end
    end

    test "a key valid for a sibling extractor is still unknown here", %{doc: doc} do
      # `:region` is a `tables/3` key, but not a `:table_detection` one — the
      # two lists are checked separately.
      assert_raise ArgumentError, ~r/:region/, fn ->
        Document.text(doc, 0, table_detection: [region: nil])
      end

      assert Document.tables!(doc, 0, region: nil) == Document.tables!(doc, 0)
    end

    test "nil still means unset for every nested option", %{doc: doc} do
      assert Document.text!(doc, 0, table_detection: nil) == Document.text!(doc, 0)
      assert Document.spans!(doc, 0, span_merging: nil) == Document.spans!(doc, 0)

      assert Document.spans!(doc, 0, span_merging: [adaptive: nil]) ==
               Document.spans!(doc, 0, span_merging: [])
    end

    test "an unknown key raises rather than being ignored", %{doc: doc} do
      # A typo must not silently do nothing, and the message names both the
      # offending key and what was allowed instead.
      error =
        assert_raise ArgumentError, fn -> Document.words(doc, 0, no_such_option: true) end

      message = Exception.message(error)

      assert message =~ ":no_such_option"
      assert message =~ ":include_artifacts"
    end

    test "a near-miss typo of a real key raises", %{doc: doc} do
      assert_raise ArgumentError, ~r/:include_artifact/, fn ->
        Document.words(doc, 0, include_artifact: true)
      end
    end

    test "a non-list, non-integer second argument raises", %{doc: doc} do
      assert_raise FunctionClauseError, fn -> Document.words(doc, untyped(:nope)) end
    end

    test "a list that is not a keyword list raises", %{doc: doc} do
      assert_raise ArgumentError, ~r/keyword list/, fn -> Document.words(doc, 0, [:nope]) end
    end
  end
end
