defmodule PdfElixide.EditorTest do
  @moduledoc false

  use ExUnit.Case, async: true

  import PdfElixide.Handles
  import PdfElixide.Untyped

  alias PdfElixide.Document
  alias PdfElixide.Document.EmbeddedFile
  alias PdfElixide.Editor
  alias PdfElixide.Error
  alias PdfElixide.Form
  alias PdfElixide.Geometry.Rect
  alias PdfElixide.RawPdf

  @fixtures Path.join([__DIR__, "..", "fixtures"])
  @valid_pdf Path.join(@fixtures, "sample.pdf")
  @outline_pdf Path.join(@fixtures, "outline.pdf")
  @indirect_contents_pdf Path.join(@fixtures, "contents_indirect_array.pdf")
  @form_pdf Path.join(@fixtures, "form.pdf")
  @no_pages_pdf Path.join(@fixtures, "no_pages.pdf")
  @invalid_pdf Path.join(@fixtures, "invalid.bin")
  @flatten_pdf Path.join(@fixtures, "flatten.pdf")
  @annotations_pdf Path.join(@fixtures, "annotations.pdf")
  @rotation_pdf Path.join(@fixtures, "rotation.pdf")
  @broken_page_pdf Path.join(@fixtures, "broken_page.pdf")
  @attachments_pdf Path.join(@fixtures, "attachments.pdf")
  @attachments_cyclic_pdf Path.join(@fixtures, "attachments_cyclic.pdf")
  @metadata_pdf Path.join(@fixtures, "metadata.pdf")
  @redact_pdf Path.join(@fixtures, "redact.pdf")
  @redact_indirect_pdf Path.join(@fixtures, "redact_indirect_contents.pdf")
  @redact_unreadable_contents_pdf Path.join(@fixtures, "redact_unreadable_contents.pdf")
  @redact_unreadable_annotated_pdf Path.join(@fixtures, "redact_unreadable_annotated.pdf")
  @redact_unknown_font_pdf Path.join(@fixtures, "redact_unknown_font.pdf")
  @sanitize_pdf Path.join(@fixtures, "sanitize.pdf")
  @redact_partial_pdf Path.join(@fixtures, "redact_partial.pdf")
  @redact_actualtext_pdf Path.join(@fixtures, "redact_actualtext.pdf")
  @sanitize_indirect_info_pdf Path.join(@fixtures, "sanitize_indirect_info.pdf")
  @sanitize_objstm_pdf Path.join(@fixtures, "sanitize_objstm.pdf")
  @redact_qq_text_state_pdf Path.join(@fixtures, "redact_qq_text_state.pdf")
  @metadata_encodings_pdf Path.join(@fixtures, "metadata_encodings.pdf")
  @encrypted_pdf Path.join(@fixtures, "encrypted.pdf")
  # Its page count is unreadable until the password is applied.
  @encrypted_objstm_pdf Path.join(@fixtures, "encrypted_objstm.pdf")
  # Encrypted, but with its XMP left unencrypted — the one shape a rewrite
  # cannot carry. Its `dc:title` is "Test Title".
  @encrypted_cleartext_metadata_pdf Path.join(@fixtures, "encrypted_cleartext_metadata.pdf")
  # The same shape, with the flag written as a reference rather than inline.
  @encrypted_indirect_metadata_flag_pdf Path.join(
                                          @fixtures,
                                          "encrypted_indirect_metadata_flag.pdf"
                                        )
  # The same shape again, with the catalog entry written as `null`.
  @encrypted_null_metadata_pdf Path.join(@fixtures, "encrypted_null_metadata.pdf")
  # The one encrypted fixture carrying a form field and appearance streams.
  @encrypted_flatten_pdf Path.join(@fixtures, "encrypted_flatten.pdf")
  # AES-128 revision 4, and a user password with no UTF-8 spelling.
  @encrypted_latin1_pdf Path.join(@fixtures, "encrypted_latin1.pdf")
  # `fonts.pdf` under AES-128 with an empty user password, so it opens without one.
  @encrypted_owner_only_pdf Path.join(@fixtures, "encrypted_owner_only.pdf")
  @media_box_pdf Path.join(@fixtures, "media_box.pdf")
  # Two pages that declare their own resources and carry no annotations.
  @fonts_pdf Path.join(@fixtures, "fonts.pdf")
  @inherited_boxes_pdf Path.join(@fixtures, "inherited_boxes.pdf")
  # Its root `/Pages` declares no resources, unlike `sample.pdf`'s.
  @structured_pdf Path.join(@fixtures, "structured.pdf")
  # One of its two layers is hidden by default.
  @render_layers_pdf Path.join(@fixtures, "render_layers.pdf")
  @degenerate_box_pdf Path.join(@fixtures, "degenerate_box.pdf")
  # `flatten.pdf` with fonts on its root `/Pages`, so a page without resources of
  # its own is refused, and a widget that warns when flattened.
  # Page 0 is allowed; pages 1 to 3 name a destination or thread indirectly.
  @merge_deep_chain_pdf Path.join(@fixtures, "merge_deep_chain.pdf")
  @merge_too_deep_pdf Path.join(@fixtures, "merge_too_deep.pdf")
  # Page 0 is allowed; pages 1 to 6 carry a page action on the form.
  # Its page draws a form XObject carrying `/StructParent`.
  @merge_tagged_xobject_pdf Path.join(@fixtures, "merge_tagged_xobject.pdf")
  @merge_tagged_xobject_plural_pdf Path.join(@fixtures, "merge_tagged_xobject_plural.pdf")
  # Its page carries `/StructParents`.
  @actualtext_pdf Path.join(@fixtures, "actualtext.pdf")
  @crop_box_pdf Path.join(@fixtures, "crop_box.pdf")

  describe "open/1" do
    test "returns {:ok, %Editor{}} for a valid PDF file" do
      assert {:ok, %Editor{ref: ref, source_path: path}} = Editor.open(@valid_pdf)
      assert is_reference(ref)
      assert path == @valid_pdf
    end

    test "returns {:error, reason} for a file that is not a valid PDF" do
      assert {:error, %Error{reason: :invalid_pdf}} = Editor.open(@invalid_pdf)
    end

    test "an encrypted document without its password names the option" do
      assert {:error, %Error{reason: :encrypted, message: message}} =
               Editor.open(@encrypted_pdf)

      assert message =~ ":password"
    end
  end

  describe "open!/1" do
    test "returns an Editor struct for a valid PDF file" do
      assert %Editor{} = Editor.open!(@valid_pdf)
    end

    test "raises for a file that is not a valid PDF" do
      assert_raise Error, fn -> Editor.open!(@invalid_pdf) end
    end

    test "raises for an encrypted document opened without its password" do
      assert_raise Error, ~r/encrypted/, fn -> Editor.open!(@encrypted_pdf) end
    end
  end

  describe "from_binary/1" do
    test "returns {:ok, %Editor{}} for valid PDF bytes" do
      pdf_bytes = File.read!(@valid_pdf)
      assert {:ok, %Editor{ref: ref, source_path: nil}} = Editor.from_binary(pdf_bytes)
      assert is_reference(ref)
    end

    test "returns {:error, reason} for invalid bytes" do
      assert {:error, %Error{reason: :invalid_pdf}} = Editor.from_binary("not a pdf")
    end

    test "returns {:error, reason} for empty binary" do
      assert {:error, %Error{reason: :invalid_pdf}} = Editor.from_binary(<<>>)
    end

    test "refuses encrypted bytes without a password" do
      assert {:error, %Error{reason: :encrypted}} =
               Editor.from_binary(File.read!(@encrypted_pdf))
    end
  end

  describe "from_binary!/1" do
    test "returns an Editor struct for valid PDF bytes" do
      pdf_bytes = File.read!(@valid_pdf)
      assert %Editor{} = Editor.from_binary!(pdf_bytes)
    end

    test "raises for invalid bytes" do
      assert_raise Error, fn -> Editor.from_binary!("not a pdf") end
    end
  end

  describe "source_path/1" do
    test "returns the original path after open/1" do
      editor = Editor.open!(@valid_pdf)
      assert Editor.source_path(editor) == @valid_pdf
    end

    test "returns nil after from_binary/1" do
      editor = Editor.from_binary!(File.read!(@valid_pdf))
      assert Editor.source_path(editor) == nil
    end
  end

  describe "version/1" do
    test "returns the source document's version as a {major, minor} tuple" do
      editor = Editor.open!(@valid_pdf)
      assert Editor.version(editor) == {1, 4}
    end

    test "agrees with the same document opened read-only" do
      editor = Editor.open!(@valid_pdf)
      doc = Document.open!(@valid_pdf)

      assert Editor.version(editor) == Document.version(doc)
    end

    test "is cached at open, so it survives close/1" do
      editor = Editor.open!(@valid_pdf)
      :ok = Editor.close(editor)

      assert Editor.version(editor) == {1, 4}
    end
  end

  describe "page_count/1 and page_count!/1" do
    test "counts the pages of the document being edited" do
      editor = Editor.open!(@valid_pdf)

      assert {:ok, 3} = Editor.page_count(editor)
      assert Editor.page_count!(editor) == 3
    end

    test "counts the same after from_binary/1" do
      editor = Editor.from_binary!(File.read!(@valid_pdf))
      assert Editor.page_count!(editor) == 3
    end

    test "agrees with the same document opened read-only" do
      editor = Editor.open!(@valid_pdf)
      doc = Document.open!(@valid_pdf)

      assert Editor.page_count!(editor) == Document.page_count!(doc)
    end

    test "answers 0 for a document with no pages" do
      editor = Editor.open!(@no_pages_pdf)
      assert {:ok, 0} = Editor.page_count(editor)
    end

    test "is unchanged by an edit that does not touch the page tree" do
      editor = Editor.open!(@form_pdf)
      before = Editor.page_count!(editor)

      Form.put_value!(editor, "full_name", "Ada")

      assert Editor.page_count!(editor) == before
    end

    test "reports a closed editor rather than a cached number" do
      editor = Editor.open!(@valid_pdf)
      :ok = Editor.close(editor)

      assert {:error, %Error{reason: :closed}} = Editor.page_count(editor)
      assert_raise Error, "Editor is closed", fn -> Editor.page_count!(editor) end
    end
  end

  describe "modified?/1" do
    test "is false for a freshly opened editor" do
      refute Editor.modified?(Editor.open!(@form_pdf))
    end

    test "flips once the editor is changed" do
      editor = Editor.open!(@form_pdf)
      Form.put_value!(editor, "full_name", "Ada")

      assert Editor.modified?(editor)
    end

    test "to_binary/2 clears it, even though it writes no file" do
      editor = Editor.open!(@form_pdf)
      Form.put_value!(editor, "full_name", "Ada")

      {:ok, _bytes} = Editor.to_binary(editor)

      refute Editor.modified?(editor)
    end

    test "raises on a closed editor" do
      editor = Editor.open!(@valid_pdf)
      :ok = Editor.close(editor)

      assert_raise Error, "Editor is closed", fn -> Editor.modified?(editor) end
    end
  end

  describe "to_binary/1" do
    test "returns {:ok, bytes} where bytes is a non-empty binary" do
      editor = Editor.open!(@form_pdf)
      assert {:ok, bytes} = Editor.to_binary(editor)
      assert is_binary(bytes)
      assert byte_size(bytes) > 0
    end

    test "returned bytes are a valid PDF (round-trips into a new editor)" do
      editor = Editor.open!(@form_pdf)
      {:ok, bytes} = Editor.to_binary(editor)
      assert {:ok, %Editor{}} = Editor.from_binary(bytes)
    end

    test "form field mutations are present in the saved bytes" do
      editor = Editor.open!(@form_pdf)
      Form.put_value!(editor, "full_name", "Jane Doe")
      {:ok, bytes} = Editor.to_binary(editor)
      assert String.contains?(bytes, "Jane Doe")
    end

    test "to_binary/2 with compress and garbage_collect disabled still round-trips" do
      editor = Editor.open!(@form_pdf)

      assert {:ok, bytes} =
               Editor.to_binary(editor, compress: false, garbage_collect: false)

      assert byte_size(bytes) > 0
      assert {:ok, %Editor{}} = Editor.from_binary(bytes)
    end

    test "to_binary/2 with incremental: true appends to the source" do
      source = File.read!(@form_pdf)

      for editor <- [Editor.open!(@form_pdf), Editor.from_binary!(source)] do
        on_exit(fn -> Editor.close(editor) end)
        Form.put_value!(editor, "full_name", "Ada")

        bytes = Editor.to_binary!(editor, incremental: true)

        assert String.starts_with?(bytes, source)
        assert "Ada" == bytes |> Document.from_binary!() |> Form.value!("full_name")
        # Only a full rewrite carries every edit, so only it clears the flag.
        assert Editor.modified?(editor)
      end
    end

    test "linearize: true is refused where pages inherit from the page tree" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :unsupported}} = Editor.to_binary(editor, linearize: true)
      assert {:ok, _} = Editor.to_binary(editor)
    end

    test "linearize: true reads a page tree that loops back once" do
      looping =
        RawPdf.build([
          "<< /Type /Catalog /Pages 2 0 R >>",
          "<< /Type /Pages /Kids [3 0 R 2 0 R] /Count 1 >>",
          "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] >>"
        ])

      editor = Editor.from_binary!(looping)
      on_exit(fn -> Editor.close(editor) end)

      assert {:ok, _} = Editor.to_binary(editor, linearize: true)
    end

    test "linearize: true writes a linearized file" do
      editor = Editor.from_binary!(RawPdf.page("", "", "", []))
      on_exit(fn -> Editor.close(editor) end)

      assert Editor.to_binary!(editor, linearize: true) =~ "/Linearized"
      refute Editor.to_binary!(editor) =~ "/Linearized"

      assert_raise ArgumentError, ~r/^:linearize cannot be combined with incremental/, fn ->
        Editor.to_binary(editor, linearize: true, incremental: true)
      end
    end

    test "to_binary/2 with a non-boolean option raises, naming the option" do
      editor = Editor.open!(@form_pdf)

      assert_raise ArgumentError, ~r/:compress/, fn ->
        Editor.to_binary(editor, compress: "yes")
      end
    end

    test "to_binary/2 with an unknown option raises" do
      editor = Editor.open!(@form_pdf)

      assert_raise ArgumentError, ~r/:compres/, fn ->
        Editor.to_binary(editor, compres: true)
      end
    end
  end

  describe "to_binary!/1" do
    test "returns a binary directly" do
      editor = Editor.open!(@form_pdf)
      assert is_binary(Editor.to_binary!(editor))
    end
  end

  describe "save/2" do
    setup do
      path =
        Path.join(System.tmp_dir!(), "pdf_elixide_save_#{System.unique_integer([:positive])}.pdf")

      on_exit(fn -> File.rm(path) end)
      {:ok, out_path: path}
    end

    test "writes a non-empty PDF file to the given path", %{out_path: out_path} do
      editor = Editor.open!(@valid_pdf)
      assert {:ok, ^editor} = Editor.save(editor, out_path)
      assert File.exists?(out_path)
      assert File.stat!(out_path).size > 0
    end

    test "the written file round-trips into a new editor", %{out_path: out_path} do
      editor = Editor.open!(@form_pdf)
      Editor.save!(editor, out_path)
      assert {:ok, %Editor{}} = Editor.from_binary(File.read!(out_path))
    end

    test "returns {:error, reason} when the target directory does not exist" do
      editor = Editor.open!(@valid_pdf)

      bogus =
        Path.join([
          "/",
          "nonexistent_pdf_elixide_dir_#{System.unique_integer([:positive])}",
          "out.pdf"
        ])

      assert {:error, _reason} = Editor.save(editor, bogus)
    end

    test "save/3 with incremental: true writes a round-trippable PDF",
         %{out_path: out_path} do
      editor = Editor.open!(@form_pdf)
      assert {:ok, ^editor} = Editor.save(editor, out_path, incremental: true)
      assert File.stat!(out_path).size > 0
      assert {:ok, %Editor{}} = Editor.from_binary(File.read!(out_path))
    end

    test "save/3 with compress and garbage_collect disabled still round-trips",
         %{out_path: out_path} do
      editor = Editor.open!(@form_pdf)

      assert {:ok, ^editor} =
               Editor.save(editor, out_path, compress: false, garbage_collect: false)

      assert {:ok, %Editor{}} = Editor.from_binary(File.read!(out_path))
    end

    test "the returned editor is still usable", %{out_path: out_path} do
      second_path = out_path <> ".second"
      on_exit(fn -> File.rm(second_path) end)

      editor = Editor.open!(@form_pdf)

      assert {:ok, editor} = Editor.save(editor, out_path)
      assert {:ok, _editor} = Editor.save(editor, second_path)

      assert {:ok, %Editor{}} = Editor.from_binary(File.read!(out_path))
      assert {:ok, %Editor{}} = Editor.from_binary(File.read!(second_path))
    end
  end

  describe "save/3 over an existing file" do
    @describetag :tmp_dir

    setup %{tmp_dir: tmp_dir} do
      path = Path.join(tmp_dir, "source.pdf")
      File.cp!(@valid_pdf, path)

      %{path: path, original: File.read!(path)}
    end

    test "appends to the file it was opened from", %{
      path: path,
      original: original,
      tmp_dir: tmp_dir
    } do
      editor = open_editor(path) |> Editor.set_title!("Changed")

      assert {:ok, ^editor} = Editor.save(editor, path, incremental: true)
      assert String.starts_with?(File.read!(path), original)
      assert Document.metadata!(open(path)).title == "Changed"
      assert File.ls!(tmp_dir) == ["source.pdf"]
    end

    test "replaces the file when a save succeeds", %{path: path, tmp_dir: tmp_dir} do
      editor = open_editor(path) |> Editor.set_title!("Changed")

      assert {:ok, ^editor} = Editor.save(editor, path)
      assert Document.metadata!(open(path)).title == "Changed"
      assert File.ls!(tmp_dir) == ["source.pdf"]
    end

    @tag skip: match?({:win32, _}, :os.type()) and "Windows has no file mode or symlinks to keep"
    test "keeps the file's mode and writes through a symlink", %{path: path, tmp_dir: tmp_dir} do
      File.chmod!(path, 0o640)
      link = Path.join(tmp_dir, "link.pdf")
      File.ln_s!(path, link)

      editor = open_editor(path) |> Editor.set_title!("Changed")
      assert {:ok, ^editor} = Editor.save(editor, link)

      assert {:ok, %File.Stat{type: :symlink}} = File.lstat(link)
      assert Bitwise.band(File.stat!(path).mode, 0o777) == 0o640
      assert Document.metadata!(open(path)).title == "Changed"
      assert Enum.sort(File.ls!(tmp_dir)) == ["link.pdf", "source.pdf"]
    end

    @tag skip: match?({:win32, _}, :os.type()) and "Windows has no file mode or symlinks to keep"
    test "creates the file a dangling symlink points at", %{path: path, tmp_dir: tmp_dir} do
      link = Path.join(tmp_dir, "link.pdf")
      File.ln_s!("intended.pdf", link)

      editor = open_editor(path)
      assert {:ok, ^editor} = Editor.save(editor, link)

      assert {:ok, %File.Stat{type: :symlink}} = File.lstat(link)
      assert {:ok, %Editor{}} = Editor.from_binary(File.read!(Path.join(tmp_dir, "intended.pdf")))
    end

    test "stays modified when the written file cannot be put in place", %{
      path: path,
      tmp_dir: tmp_dir
    } do
      in_the_way = Path.join(tmp_dir, "in_the_way.pdf")
      File.mkdir!(in_the_way)
      editor = open_editor(path) |> Editor.set_title!("Changed")

      assert {:error, %Error{reason: :io}} = Editor.save(editor, in_the_way)
      assert Editor.modified?(editor)
      assert Enum.sort(File.ls!(tmp_dir)) == ["in_the_way.pdf", "source.pdf"]

      assert {:ok, ^editor} = Editor.save(editor, Path.join(tmp_dir, "saved.pdf"))
      refute Editor.modified?(editor)
    end

    # Resupplying the source's /Info must not count as a user edit.
    test "stays unmodified when an unmodified editor's file cannot be put in place", %{
      path: path,
      tmp_dir: tmp_dir
    } do
      in_the_way = Path.join(tmp_dir, "in_the_way.pdf")
      File.mkdir!(in_the_way)

      for source <- [path, @metadata_pdf] do
        editor = open_editor(source)

        assert {:error, %Error{reason: :io}} = Editor.save(editor, in_the_way)
        refute Editor.modified?(editor), "#{Path.basename(source)} reads as modified"
      end
    end
  end

  describe ":encryption on a write" do
    setup do
      path =
        Path.join(System.tmp_dir!(), "pdf_elixide_enc_#{System.unique_integer([:positive])}.pdf")

      on_exit(fn -> File.rm(path) end)
      {:ok, out_path: path}
    end

    for algorithm <- [:aes256, :aes128, :rc4_128] do
      test "#{algorithm} writes a file whose content survives the round trip",
           %{out_path: out_path} do
        editor = Editor.open!(@valid_pdf)

        Editor.save!(editor, out_path,
          encryption: [
            user_password: "secret",
            owner_password: "owner",
            algorithm: unquote(algorithm)
          ]
        )

        assert Document.encrypted?(Document.open!(out_path))

        doc = Document.open!(out_path, password: "secret")

        assert Enum.map(0..2, &String.trim(Document.text!(doc, &1))) ==
                 ["Page One", "Page Two", "Page Three"]
      end
    end

    test "the default algorithm is :aes128", %{out_path: out_path} do
      editor = Editor.open!(@valid_pdf)
      Editor.save!(editor, out_path, encryption: [user_password: "secret"])

      # `/V 4 /R 4` is AES-128; the `/Encrypt` dictionary is written unencrypted,
      # so it can be read out of the raw bytes.
      bytes = File.read!(out_path)
      assert bytes =~ "/V 4"
      assert bytes =~ "/R 4"
    end

    test "a wrong password is refused", %{out_path: out_path} do
      editor = Editor.open!(@valid_pdf)
      Editor.save!(editor, out_path, encryption: [user_password: "secret"])

      assert {:error, %Error{reason: :wrong_password}} =
               Document.open(out_path, password: "wrong")
    end

    test "an empty user password opens without one but still carries the flags",
         %{out_path: out_path} do
      editor = Editor.open!(@valid_pdf)
      Editor.save!(editor, out_path, encryption: [permissions: [copy: false]])

      doc = Document.open!(out_path)
      assert Document.encrypted?(doc)
      assert String.trim(Document.text!(doc, 0)) == "Page One"
      refute Document.permissions!(doc).copy
    end

    test "the flags read back the way they were written", %{out_path: out_path} do
      editor = Editor.open!(@valid_pdf)

      Editor.save!(editor, out_path,
        encryption: [
          user_password: "secret",
          permissions: [print_low_res: false, print_high_res: false, copy: false]
        ]
      )

      doc = Document.open!(out_path, password: "secret")

      assert %Document.Permissions{
               print_low_res: false,
               print_high_res: false,
               copy: false,
               modify: true,
               annotate: true,
               fill_forms: true,
               accessibility: true,
               assemble: true
             } = Document.permissions!(doc)
    end

    test "to_binary/2 encrypts too" do
      editor = Editor.open!(@valid_pdf)
      bytes = Editor.to_binary!(editor, encryption: [user_password: "secret"])

      assert {:error, %Error{reason: :wrong_password}} =
               Document.from_binary(bytes, password: "wrong")

      doc = Document.from_binary!(bytes, password: "secret")
      assert String.trim(Document.text!(doc, 0)) == "Page One"
    end

    test "an unencrypted save leaves no permission dictionary", %{out_path: out_path} do
      editor = Editor.open!(@valid_pdf)
      Editor.save!(editor, out_path)

      doc = Document.open!(out_path)
      refute Document.encrypted?(doc)
      assert Document.permissions!(doc) == nil
    end

    test ":rc4_40 raises, naming the algorithm" do
      editor = Editor.open!(@valid_pdf)

      assert_raise ArgumentError, ~r/:rc4_40/, fn ->
        Editor.to_binary(editor, encryption: [algorithm: :rc4_40])
      end
    end

    test "incremental: true with :encryption raises rather than writing plaintext",
         %{out_path: out_path} do
      editor = Editor.open!(@valid_pdf)

      assert_raise ArgumentError, ~r/:encryption/, fn ->
        Editor.save(editor, out_path, incremental: true, encryption: [user_password: "secret"])
      end

      refute File.exists?(out_path)
    end

    test "incremental: true on its own is still accepted", %{out_path: out_path} do
      editor = Editor.open!(@valid_pdf)
      assert {:ok, ^editor} = Editor.save(editor, out_path, incremental: true)
    end

    test "the owner password opens the document too", %{out_path: out_path} do
      editor = Editor.open!(@valid_pdf)

      Editor.save!(editor, out_path,
        encryption: [user_password: "user-pw", owner_password: "owner-pw"]
      )

      doc = Document.open!(out_path, password: "owner-pw")
      assert String.trim(Document.text!(doc, 0)) == "Page One"
    end

    test "one editor alternates encrypted and unencrypted writes", %{out_path: out_path} do
      editor = Editor.open!(@valid_pdf)
      plain = out_path <> ".plain"
      second = out_path <> ".second"
      on_exit(fn -> Enum.each([plain, second], &File.rm/1) end)

      Editor.save!(editor, out_path, encryption: [user_password: "first"])
      Editor.save!(editor, plain)
      Editor.save!(editor, second, encryption: [user_password: "second"])

      refute Document.encrypted?(Document.open!(plain))
      assert String.trim(Document.text!(Document.open!(plain), 0)) == "Page One"

      assert String.trim(Document.text!(Document.open!(out_path, password: "first"), 0)) ==
               "Page One"

      assert String.trim(Document.text!(Document.open!(second, password: "second"), 0)) ==
               "Page One"

      assert {:error, %Error{reason: :wrong_password}} =
               Document.open(out_path, password: "second")
    end

    # The non-ASCII filename exercises the encrypted UTF-16BE `/UF` string.
    test "an attachment survives an encrypted save", %{out_path: out_path} do
      editor = Editor.open!(@valid_pdf)

      editor
      |> Editor.embed_file!("résumé.txt", "body")
      |> Editor.save!(out_path, encryption: [user_password: "secret"])

      doc = Document.open!(out_path, password: "secret")

      assert [%EmbeddedFile{name: "résumé.txt", data: "body"}] = Document.embedded_files!(doc)
    end

    # Disable compression and check a plaintext control so absence of these
    # bytes demonstrates encryption rather than deflate.
    test "metadata is encrypted along with everything else" do
      editor = Editor.open!(@metadata_pdf)

      plain = Editor.to_binary!(editor, compress: false)
      assert plain =~ "xmpmeta"
      assert plain =~ "Test Title"

      encrypted =
        Editor.to_binary!(editor, compress: false, encryption: [user_password: "secret"])

      refute encrypted =~ "xmpmeta"
      refute encrypted =~ "Test Title"

      assert Document.encrypted?(Document.from_binary!(encrypted))
      assert {:ok, doc} = Document.from_binary(encrypted, password: "secret")
      assert Document.metadata!(doc).title == "Test Title"
    end

    test "a wrong-typed value inside :encryption raises, naming :encryption" do
      editor = Editor.open!(@valid_pdf)

      assert_raise ArgumentError, ~r/:encryption/, fn ->
        Editor.to_binary(editor, encryption: [user_password: 1])
      end

      assert_raise ArgumentError, ~r/:encryption/, fn ->
        Editor.to_binary(editor, encryption: [permissions: [copy: "yes"]])
      end
    end
  end

  describe ":password on the editor" do
    setup do
      path =
        Path.join(System.tmp_dir!(), "pdf_elixide_src_#{System.unique_integer([:positive])}.pdf")

      on_exit(fn -> File.rm(path) end)
      {:ok, out_path: path}
    end

    for {name, fixture, password} <- [
          {:readable_count, @encrypted_pdf, "secret"},
          {:object_streams, @encrypted_objstm_pdf, "secret"},
          {:aes128_latin1, @encrypted_latin1_pdf, "caf" <> <<0xE9>>}
        ] do
      @fixture fixture
      @password password

      test "#{name}: the password opens the source and its content survives a rewrite" do
        editor = Editor.open!(@fixture, password: @password)
        bytes = Editor.to_binary!(editor)
        doc = Document.from_binary!(bytes)

        refute Document.encrypted?(doc)

        assert Enum.map(0..2, &String.trim(Document.text!(doc, &1))) ==
                 ["Page One", "Page Two", "Page Three"]
      end

      test "#{name}: a wrong password is refused" do
        assert {:error, %Error{reason: :wrong_password}} =
                 Editor.open(@fixture, password: "wrong")
      end

      test "#{name}: from_binary/2 takes the password too" do
        editor = Editor.from_binary!(File.read!(@fixture), password: @password)

        assert String.trim(Document.text!(Document.from_binary!(Editor.to_binary!(editor)), 0)) ==
                 "Page One"
      end

      test "#{name}: re-keying carries the content to the new password", %{out_path: out_path} do
        @fixture
        |> Editor.open!(password: @password)
        |> Editor.save!(out_path, encryption: [user_password: "second"])

        assert {:error, %Error{reason: :wrong_password}} =
                 Document.open(out_path, password: @password)

        doc = Document.open!(out_path, password: "second")
        assert String.trim(Document.text!(doc, 0)) == "Page One"
      end

      test "#{name}: an incremental save keeps the encryption and the password",
           %{out_path: out_path} do
        for editor <- [
              Editor.open!(@fixture, password: @password),
              Editor.from_binary!(File.read!(@fixture), password: @password)
            ] do
          Editor.set_title!(editor, "Appended Title")
          assert {:ok, ^editor} = Editor.save(editor, out_path, incremental: true)

          bytes = File.read!(out_path)
          assert String.starts_with?(bytes, File.read!(@fixture))
          refute bytes =~ "Appended Title"

          doc = Document.open!(out_path, password: @password)
          assert Document.metadata!(doc).title == "Appended Title"
          assert String.trim(Document.text!(doc, 0)) == "Page One"
        end
      end

      test "#{name}: a redaction removes the text it covers" do
        editor = Editor.open!(@fixture, password: @password)

        rect = %Rect{x: 0.0, y: 0.0, width: 612.0, height: 792.0}
        Editor.add_redaction!(editor, 0, rect)
        assert %{glyphs_removed: removed} = Editor.apply_redactions!(editor)
        assert removed > 0

        doc = editor |> Editor.to_binary!() |> Document.from_binary!()
        assert Enum.map(0..1, &String.trim(Document.text!(doc, &1))) == ["", "Page Two"]
      end

      test "#{name}: marking, metadata and page structure still work" do
        editor = Editor.open!(@fixture, password: @password)

        assert {:ok, ^editor} = Editor.mark_redactions(editor)
        assert {:ok, ^editor} = Editor.set_title(editor, "Still Editable")
        assert {:ok, ^editor} = Editor.rotate_page_by(editor, 0, 90)
        assert Editor.metadata!(editor).title == "Still Editable"

        doc = editor |> Editor.to_binary!() |> Document.from_binary!()
        assert Document.metadata!(doc).title == "Still Editable"
      end
    end

    test "an edit made through the password reaches the output", %{out_path: out_path} do
      @encrypted_pdf
      |> Editor.open!(password: "secret")
      |> Editor.set_title!("Decrypted Title")
      |> Editor.save!(out_path)

      doc = Document.open!(out_path)
      assert Document.metadata!(doc).title == "Decrypted Title"
      assert String.trim(Document.text!(doc, 0)) == "Page One"
    end

    test "an unencrypted path-opened editor still saves incrementally", %{out_path: out_path} do
      plain = Editor.open!(@valid_pdf)

      assert Editor.source_path(plain) == @valid_pdf
      assert {:ok, ^plain} = Editor.save(plain, out_path, incremental: true)
    end

    test "metadata stored unencrypted survives a rewrite and an incremental save" do
      for fixture <- [@encrypted_cleartext_metadata_pdf, @encrypted_indirect_metadata_flag_pdf],
          opts <- [[], [incremental: true]] do
        editor = Editor.open!(fixture, password: "secret")
        bytes = Editor.to_binary!(editor, opts)
        doc = Document.from_binary!(bytes, password: "secret")

        assert {:ok, %{title: "Test Title"}} = Document.xmp_metadata(doc)
      end
    end

    test "a null /Metadata entry is not metadata to preserve" do
      editor = Editor.open!(@encrypted_null_metadata_pdf, password: "secret")

      assert {:ok, bytes} = Editor.to_binary(editor)
      out = Document.from_binary!(bytes)
      assert Document.page_count!(out) == 3

      # Compared with the source rather than pinned to `{:ok, nil}`: both read
      # the null entry alike.
      src = Document.open!(@encrypted_null_metadata_pdf, password: "secret")
      assert Document.xmp_metadata(out) == Document.xmp_metadata(src)
      assert Document.metadata!(src).title == "Test Title"
      assert Document.metadata!(out).title == "Test Title"
      :ok = Document.close(src)
    end

    test "scrubbing removes metadata stored unencrypted" do
      editor = Editor.open!(@encrypted_cleartext_metadata_pdf, password: "secret")

      assert {:ok, %PdfElixide.SanitizeReport{}} = Editor.sanitize(editor, scrub_metadata: true)

      doc = editor |> Editor.to_binary!() |> Document.from_binary!()
      assert {:ok, nil} = Document.xmp_metadata(doc)
      assert Document.page_count!(doc) == 3
    end

    test "an encrypted document whose metadata is encrypted too still rewrites" do
      editor = Editor.open!(@encrypted_pdf, password: "secret")

      assert {:ok, bytes} = Editor.to_binary(editor)
      refute Document.encrypted?(Document.from_binary!(bytes))
    end

    test "a string written before the document was encrypted reads back decrypted" do
      editor = Editor.open!(@encrypted_flatten_pdf, password: "secret")

      assert Form.value!(editor, "full_name") == "John Doe"
      assert [%Form.Field.Text{name: "full_name"}] = Form.fields!(editor)
    end

    test "an unknown option raises, naming the key" do
      assert_raise ArgumentError, ~r/:passwrod/, fn ->
        Editor.open(@valid_pdf, passwrod: "secret")
      end
    end

    test "password: nil is a no-op on an unencrypted document" do
      assert {:ok, %Editor{}} = Editor.open(@valid_pdf, password: nil)
    end

    test "a password on an unencrypted document is inert" do
      editor = Editor.open!(@valid_pdf, password: "ignored")

      assert Editor.source_path(editor) == @valid_pdf
      assert Editor.page_count!(editor) == 3
    end
  end

  describe "save!/2" do
    setup do
      path =
        Path.join(
          System.tmp_dir!(),
          "pdf_elixide_save_bang_#{System.unique_integer([:positive])}.pdf"
        )

      on_exit(fn -> File.rm(path) end)
      {:ok, out_path: path}
    end

    test "returns the editor on success", %{out_path: out_path} do
      editor = Editor.open!(@valid_pdf)
      assert ^editor = Editor.save!(editor, out_path)
      assert File.exists?(out_path)
    end

    test "raises when the target directory does not exist" do
      editor = Editor.open!(@valid_pdf)

      bogus =
        Path.join([
          "/",
          "nonexistent_pdf_elixide_dir_#{System.unique_integer([:positive])}",
          "out.pdf"
        ])

      assert_raise Error, fn -> Editor.save!(editor, bogus) end
    end
  end

  describe "close/1 and closed?/1" do
    setup do
      path =
        Path.join(
          System.tmp_dir!(),
          "pdf_elixide_close_#{System.unique_integer([:positive])}.pdf"
        )

      on_exit(fn -> File.rm(path) end)
      {:ok, out_path: path}
    end

    test "closed?/1 flips once the editor is closed" do
      editor = Editor.open!(@valid_pdf)
      refute Editor.closed?(editor)

      assert :ok = Editor.close(editor)
      assert Editor.closed?(editor)
    end

    test "close/1 is idempotent" do
      editor = Editor.open!(@valid_pdf)

      assert :ok = Editor.close(editor)
      assert :ok = Editor.close(editor)
    end

    test "using a closed editor returns a :closed error", %{out_path: out_path} do
      editor = Editor.open!(@form_pdf)
      :ok = Editor.close(editor)

      assert {:error, %Error{reason: :closed, message: "Editor is closed"}} =
               Editor.to_binary(editor)

      assert {:error, %Error{reason: :closed}} = Editor.save(editor, out_path)
      assert {:error, %Error{reason: :closed}} = Editor.page_count(editor)
      assert {:error, %Error{reason: :closed}} = Form.fields(editor)

      assert {:error, %Error{reason: :closed}} =
               Form.put_value(editor, "full_name", "Ada")

      assert {:error, %Error{reason: :closed}} = Editor.delete_page(editor, 0)
      assert {:error, %Error{reason: :closed}} = Editor.move_page(editor, 0, 0)
      assert {:error, %Error{reason: :closed}} = Editor.rotation(editor, 0)
      assert {:error, %Error{reason: :closed}} = Editor.set_rotation(editor, 0, 90)
      assert {:error, %Error{reason: :closed}} = Editor.rotate_page_by(editor, 0, 90)
      assert {:error, %Error{reason: :closed}} = Editor.rotate_all_by(editor, 90)

      refute File.exists?(out_path)
    end

    test "bang variants raise on a closed editor", %{out_path: out_path} do
      editor = Editor.open!(@valid_pdf)
      :ok = Editor.close(editor)

      error = assert_raise Error, fn -> Editor.to_binary!(editor) end
      assert error.reason == :closed

      assert_raise Error, "Editor is closed", fn -> Editor.save!(editor, out_path) end
      assert_raise Error, "Editor is closed", fn -> Editor.page_count!(editor) end
      assert_raise Error, "Editor is closed", fn -> Editor.rotation!(editor, 0) end
      assert_raise Error, "Editor is closed", fn -> Editor.set_rotation!(editor, 0, 90) end
      assert_raise Error, "Editor is closed", fn -> Editor.rotate_page_by!(editor, 0, 90) end
      assert_raise Error, "Editor is closed", fn -> Editor.rotate_all_by!(editor, 90) end
      assert_raise Error, "Editor is closed", fn -> Editor.delete_page!(editor, 0) end
      assert_raise Error, "Editor is closed", fn -> Editor.move_page!(editor, 0, 0) end
    end

    test "the struct-reading functions keep working after close" do
      editor = Editor.open!(@valid_pdf)
      :ok = Editor.close(editor)

      assert Editor.source_path(editor) == @valid_pdf
      assert Editor.version(editor) == {1, 4}
      assert inspect(editor) == "#PdfElixide.Editor<sample.pdf>"
    end

    test "edits saved before closing are unaffected", %{out_path: out_path} do
      editor = Editor.open!(@form_pdf)
      Form.put_value!(editor, "full_name", "Ada")
      Editor.save!(editor, out_path)

      :ok = Editor.close(editor)

      reopened = Editor.open!(out_path)
      assert {:ok, fields} = Form.fields(reopened)
      assert Enum.any?(fields, &(&1.name == "full_name" and &1.value == "Ada"))
    end
  end

  describe "the editing pipeline" do
    setup do
      path =
        Path.join(
          System.tmp_dir!(),
          "pdf_elixide_pipeline_#{System.unique_integer([:positive])}.pdf"
        )

      on_exit(fn -> File.rm(path) end)
      {:ok, out_path: path}
    end

    test "open, fill, save and close compose as one expression", %{out_path: out_path} do
      assert :ok =
               @form_pdf
               |> Editor.open!()
               |> Form.put_value!("full_name", "Jane Doe")
               |> Form.put_value!("subscribe", true)
               |> Editor.save!(out_path)
               |> Editor.close()

      reopened = Document.open!(out_path)
      assert {:ok, "Jane Doe"} = Form.value(reopened, "full_name")
      assert {:ok, true} = Form.value(reopened, "subscribe")
    end

    test "the tuple half reads as one with/1", %{out_path: out_path} do
      values = %{"full_name" => "Jane Doe", "country" => ["Canada"]}

      result =
        with {:ok, editor} <- Editor.open(@form_pdf),
             {:ok, editor} <- Form.put_values(editor, values),
             {:ok, editor} <- Editor.save(editor, out_path) do
          Editor.close(editor)
        end

      assert result == :ok

      reopened = Document.open!(out_path)
      assert {:ok, "Jane Doe"} = Form.value(reopened, "full_name")
      assert {:ok, ["Canada"]} = Form.value(reopened, "country")
    end
  end

  # `sample.pdf` carries one distinguishable line per page, so the page *order*
  # is observable in the reopened document rather than only the page count.
  defp page_texts(editor) do
    doc = Document.from_binary!(Editor.to_binary!(editor))
    texts = doc |> Enum.map(&Document.Page.text!/1) |> Enum.map(&String.trim/1)
    Document.close(doc)

    texts
  end

  describe "delete_page/2" do
    test "returns the same editor and marks it modified" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)
      refute Editor.modified?(editor)

      assert {:ok, ^editor} = Editor.delete_page(editor, 1)
      assert Editor.modified?(editor)
    end

    test "drops the page, shifting the ones after it down" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.delete_page!(editor, 1)

      assert page_texts(editor) == ["Page One", "Page Three"]
    end

    test "page_count/1 answers the new count before any save" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)
      assert Editor.page_count!(editor) == 3

      Editor.delete_page!(editor, 0)

      assert Editor.page_count!(editor) == 2
    end

    test "deleting every page empties the editor and still writes a file" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      for _ <- 1..3, do: Editor.delete_page!(editor, 0)

      assert Editor.page_count!(editor) == 0
      assert {:ok, bytes} = Editor.to_binary(editor)
      assert byte_size(bytes) > 0
    end

    test "returns {:error, :out_of_range} for a page past the end" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :out_of_range}} = Editor.delete_page(editor, 3)
    end

    test "returns {:error, :out_of_range} on a document with no pages" do
      editor = Editor.open!(@no_pages_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :out_of_range}} = Editor.delete_page(editor, 0)
    end

    test "raises for a negative page index" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise FunctionClauseError, fn -> Editor.delete_page(editor, -1) end
    end
  end

  describe "move_page/3" do
    test "returns the same editor and marks it modified" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)
      refute Editor.modified?(editor)

      assert {:ok, ^editor} = Editor.move_page(editor, 0, 2)
      assert Editor.modified?(editor)
    end

    test "moves a page later, leaving it at the destination index" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.move_page!(editor, 0, 2)

      assert page_texts(editor) == ["Page Two", "Page Three", "Page One"]
    end

    test "moves a page earlier" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.move_page!(editor, 2, 0)

      assert page_texts(editor) == ["Page Three", "Page One", "Page Two"]
    end

    test "moving a page onto its own index leaves the order alone" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.move_page!(editor, 1, 1)

      assert page_texts(editor) == ["Page One", "Page Two", "Page Three"]
    end

    test "leaves the page count alone" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.move_page!(editor, 0, 2)

      assert Editor.page_count!(editor) == 3
    end

    test "returns {:error, :out_of_range} for a source past the end" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :out_of_range}} = Editor.move_page(editor, 3, 0)
    end

    test "returns {:error, :out_of_range} for a destination past the end" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :out_of_range}} = Editor.move_page(editor, 0, 3)
    end

    test "raises for a negative index in either position" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise FunctionClauseError, fn -> Editor.move_page(editor, -1, 0) end
      assert_raise FunctionClauseError, fn -> Editor.move_page(editor, 0, -1) end
    end

    test "counts from what a deletion left behind" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor |> Editor.delete_page!(1) |> Editor.move_page!(1, 0)

      assert page_texts(editor) == ["Page Three", "Page One"]
    end
  end

  defp binary_texts(bytes) do
    doc = Document.from_binary!(bytes)
    texts = doc |> Enum.map(&Document.Page.text!/1) |> Enum.map(&String.trim/1)
    Document.close(doc)

    texts
  end

  describe "keep_pages/2" do
    test "returns the same editor and marks it modified" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)
      refute Editor.modified?(editor)

      assert {:ok, ^editor} = Editor.keep_pages(editor, [2, 0])
      assert Editor.modified?(editor)
    end

    test "keeps the listed pages in the order given" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.keep_pages!(editor, [2, 0])

      assert Editor.page_count!(editor) == 2
      assert page_texts(editor) == ["Page Three", "Page One"]
    end

    test "later page operations count over the selection" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor
      |> Editor.keep_pages!([2, 0, 1])
      |> Editor.delete_page!(0)
      |> Editor.move_page!(1, 0)

      assert page_texts(editor) == ["Page Two", "Page One"]
    end

    test "a pending rotation stays with its page" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor |> Editor.set_rotation!(0, 90) |> Editor.keep_pages!([2, 0])

      assert rotations(editor) == [0, 90]
      assert saved_rotations(editor) == [0, 90]
    end

    test "a whole-document form flatten reaches the page that was kept" do
      editor = Editor.open!(@flatten_pdf)
      on_exit(fn -> Editor.close(editor) end)

      bytes =
        editor
        |> Editor.keep_pages!([1])
        |> Form.flatten!()
        |> Editor.to_binary!()

      doc = Document.from_binary!(bytes)
      on_exit(fn -> Document.close(doc) end)

      assert Form.fields!(doc) == []
      assert Document.annotations!(doc, 0) == []
    end

    test "returns {:error, :out_of_range} and leaves the pages alone" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :out_of_range}} = Editor.keep_pages(editor, [0, 3])
      refute Editor.modified?(editor)
      assert Editor.page_count!(editor) == 3
    end

    test "returns {:error, :invalid_pdf} for a page the document cannot resolve" do
      editor = Editor.open!(@broken_page_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :invalid_pdf}} = Editor.keep_pages(editor, [2])
      assert Editor.page_count!(editor) == 3
    end

    test "raises for an empty list, a repeated index or a negative one" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise ArgumentError, ~r/at least one/, fn -> Editor.keep_pages(editor, []) end

      assert_raise ArgumentError, ~r/more than once/, fn ->
        Editor.keep_pages(editor, [1, 1])
      end

      assert_raise ArgumentError, ~r/non-negative/, fn -> Editor.keep_pages(editor, [-1]) end
      assert_raise FunctionClauseError, fn -> Editor.keep_pages(editor, untyped(0)) end
      refute Editor.modified?(editor)
    end
  end

  describe "extract_pages/2" do
    test "writes the listed pages in the order given" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:ok, bytes} = Editor.extract_pages(editor, [2, 0])
      assert binary_texts(bytes) == ["Page Three", "Page One"]
    end

    test "leaves the editor's pages and pending edits alone" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.move_page!(editor, 0, 2)
      Editor.extract_pages!(editor, [0])

      assert Editor.modified?(editor)
      assert page_texts(editor) == ["Page Two", "Page Three", "Page One"]
    end

    test "counts over pending page operations and carries pending edits" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor |> Editor.move_page!(0, 2) |> Editor.set_rotation!(2, 90)
      doc = Document.from_binary!(Editor.extract_pages!(editor, [2]))
      on_exit(fn -> Document.close(doc) end)

      assert [page] = Enum.to_list(doc)
      assert String.trim(Document.Page.text!(page)) == "Page One"
      assert Document.Page.rotation!(page) == 90
    end

    test "carries a pending attachment on every call" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.embed_file!(editor, "data.csv", "a,b\n")

      for _ <- 1..2 do
        doc = Document.from_binary!(Editor.extract_pages!(editor, [0]))
        assert [%EmbeddedFile{name: "data.csv"}] = Document.embedded_files!(doc)
        Document.close(doc)
      end
    end

    test "leaves an unedited editor without /Info unmodified" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.extract_pages!(editor, [0])

      refute Editor.modified?(editor)
    end

    test "leaves an unedited editor whose source has /Info unmodified" do
      editor = Editor.open!(@metadata_pdf)
      on_exit(fn -> Editor.close(editor) end)
      refute Editor.modified?(editor)

      bytes = Editor.extract_pages!(editor, [0])

      refute Editor.modified?(editor)
      assert Document.metadata!(Document.from_binary!(bytes)).title == "Test Title"
    end

    test "leaves an unedited editor unmodified once an attachment has been written" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)
      editor |> Editor.embed_file!("data.csv", "a,b\n") |> Editor.to_binary!()
      refute Editor.modified?(editor)

      bytes = Editor.extract_pages!(editor, [0])

      refute Editor.modified?(editor)
      extracted = Document.from_binary!(bytes)
      on_exit(fn -> Document.close(extracted) end)
      assert [%EmbeddedFile{name: "data.csv"}] = Document.embedded_files!(extracted)
    end

    test "writes an encrypted source without encryption" do
      editor = Editor.open!(@encrypted_pdf, password: "secret")
      on_exit(fn -> Editor.close(editor) end)

      doc = Document.from_binary!(Editor.extract_pages!(editor, [0]))
      on_exit(fn -> Document.close(doc) end)

      refute Document.encrypted?(doc)
      assert Document.page_count!(doc) == 1
    end

    test "reports a bad selection before refusing the source" do
      editor = Editor.open!(@encrypted_cleartext_metadata_pdf, password: "secret")
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :out_of_range}} = Editor.extract_pages(editor, [9])

      assert {:error, %Error{reason: :out_of_range}} =
               Editor.extract_page_ranges(editor, [0..9])
    end

    test "returns {:error, :out_of_range} for a page past the end" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :out_of_range}} = Editor.extract_pages(editor, [3])
    end

    test "returns {:error, :invalid_pdf} rather than writing a page it cannot resolve" do
      editor = Editor.open!(@broken_page_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :invalid_pdf}} = Editor.extract_pages(editor, [2])
      assert {:ok, bytes} = Editor.extract_pages(editor, [1, 0])
      assert length(binary_texts(bytes)) == 2
    end

    test "raises for an empty list or a repeated index" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise ArgumentError, fn -> Editor.extract_pages(editor, []) end
      assert_raise ArgumentError, fn -> Editor.extract_pages(editor, [0, 0]) end
    end
  end

  describe "extract_page_ranges/2" do
    test "writes one binary per inclusive range, overlaps allowed" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:ok, chunks} = Editor.extract_page_ranges(editor, [0..0, 1..2, 0..1])

      assert Enum.map(chunks, &binary_texts/1) == [
               ["Page One"],
               ["Page Two", "Page Three"],
               ["Page One", "Page Two"]
             ]
    end

    test "carries a pending attachment in every chunk" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.embed_file!(editor, "data.csv", "a,b\n")

      for bytes <- Editor.extract_page_ranges!(editor, [0..0, 1..1, 2..2]) do
        doc = Document.from_binary!(bytes)
        assert [%EmbeddedFile{name: "data.csv"}] = Document.embedded_files!(doc)
        Document.close(doc)
      end
    end

    test "returns {:error, :out_of_range} for a range past the last page" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :out_of_range}} =
               Editor.extract_page_ranges(editor, [0..0, 2..3])
    end

    test "refuses a vast range before expanding it" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :out_of_range}} =
               Editor.extract_page_ranges(editor, [0..1_000_000_000_000])
    end

    # The largest 64-bit index, which a half-open end one past it would overflow.
    test "returns {:error, :out_of_range} for a range ending at the largest index" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :out_of_range}} =
               Editor.extract_page_ranges(editor, [0..18_446_744_073_709_551_615])
    end

    test "raises for no ranges, an empty range or a step other than 1" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      for ranges <- [[], [1..0//1], [0..2//2], [2..0//-1], [-1..0//1]] do
        assert_raise ArgumentError, fn -> Editor.extract_page_ranges(editor, ranges) end
      end
    end
  end

  describe "bookmark_segments/1,2 and split_by_bookmarks/1,2" do
    defp planned(editor, opts \\ []) do
      editor |> Editor.bookmark_segments!(opts) |> Enum.map(&{&1.title, &1.pages})
    end

    test "plans what the document plans, and writes each part" do
      editor = Editor.open!(@outline_pdf)
      doc = Document.open!(@outline_pdf)
      on_exit(fn -> Editor.close(editor) end)
      on_exit(fn -> Document.close(doc) end)

      assert {:ok, segments} = Editor.bookmark_segments(editor, depth: :all)
      assert segments == Document.bookmark_segments!(doc, depth: :all)

      assert {:ok, parts} = Editor.split_by_bookmarks(editor, depth: :all)
      assert Enum.map(parts, &elem(&1, 0)) == segments
      assert Enum.map(parts, &(&1 |> elem(1) |> binary_texts() |> length())) == [1, 1, 1]
    end

    test "carries pending edits and the information dictionary into every part" do
      editor = Editor.open!(@outline_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor |> Editor.set_title!("Book") |> Editor.set_rotation!(2, 90)

      assert [{%{title: "Chapter 1"}, first}, {%{title: "Chapter 2"}, second}] =
               Editor.split_by_bookmarks!(editor)

      for bytes <- [first, second] do
        doc = Document.from_binary!(bytes)
        assert Document.metadata!(doc).title == "Book"
        Document.close(doc)
      end

      doc = Document.from_binary!(second)
      assert [page] = Enum.to_list(doc)
      assert Document.Page.rotation!(page) == 90
      Document.close(doc)
    end

    test "follows each bookmark's page after page operations" do
      editor = Editor.open!(@outline_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.move_page!(editor, 2, 0)
      assert planned(editor) == [{"Chapter 2", 0..0}, {"Chapter 1", 1..2}]

      Editor.delete_page!(editor, 1)
      assert planned(editor) == [{"Chapter 2", 0..1}]
    end

    test "skips a bookmark whose page was deleted" do
      editor = Editor.open!(@outline_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.delete_page!(editor, 0)

      assert planned(editor) == [{nil, 0..0}, {"Chapter 2", 1..1}]
      assert planned(editor, include_front_matter: false) == [{"Chapter 2", 1..1}]
    end

    test "returns {:ok, []} with no outline, and refuses nothing for it" do
      for {path, opts} <- [
            {@valid_pdf, []},
            {@encrypted_cleartext_metadata_pdf, [password: "secret"]}
          ] do
        editor = Editor.open!(path, opts)
        assert {:ok, []} = Editor.bookmark_segments(editor)
        assert {:ok, []} = Editor.split_by_bookmarks(editor)
        Editor.close(editor)
      end
    end

    test "accepts a depth too wide for 32 bits as every level" do
      editor = Editor.open!(@outline_pdf)
      on_exit(fn -> Editor.close(editor) end)
      every_level = Editor.bookmark_segments!(editor, depth: :all)

      for depth <- [4_294_967_296, Integer.pow(10, 30)] do
        assert Editor.bookmark_segments!(editor, depth: depth) == every_level

        assert editor |> Editor.split_by_bookmarks!(depth: depth) |> Enum.map(&elem(&1, 0)) ==
                 every_level
      end
    end

    test "returns {:error, :closed} on a closed editor" do
      editor = Editor.open!(@outline_pdf)
      Editor.close(editor)

      assert {:error, %Error{reason: :closed}} = Editor.bookmark_segments(editor)
      assert {:error, %Error{reason: :closed}} = Editor.split_by_bookmarks(editor)
    end
  end

  describe "merge/2 and merge_binary/2" do
    defp merged_texts(editor), do: binary_texts(Editor.to_binary!(editor))

    defp source_texts(path), do: binary_texts(File.read!(path))

    defp editor_of(path) do
      editor = Editor.open!(path)
      on_exit(fn -> Editor.close(editor) end)
      editor
    end

    test "appends every page of a file, returning the same editor" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:ok, ^editor} = Editor.merge(editor, @fonts_pdf)

      assert Editor.page_count!(editor) == 5
      assert merged_texts(editor) == source_texts(@valid_pdf) ++ source_texts(@fonts_pdf)
    end

    test "appends every page of a binary" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.merge_binary!(editor, File.read!(@fonts_pdf))

      assert merged_texts(editor) == source_texts(@valid_pdf) ++ source_texts(@fonts_pdf)
    end

    test "reports the editor modified until a full write" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)
      refute Editor.modified?(editor)

      Editor.merge!(editor, @fonts_pdf)
      assert Editor.modified?(editor)

      Editor.to_binary!(editor)
      refute Editor.modified?(editor)
      assert Editor.page_count!(editor) == 5
    end

    test "leaves the cached version alone" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert Editor.version(Editor.merge!(editor, @fonts_pdf)) == Editor.version(editor)
      assert Editor.version(editor) == {1, 4}
    end

    test "merged pages move and delete like any other" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)
      [first_merged, second_merged] = source_texts(@fonts_pdf)

      editor
      |> Editor.merge!(@fonts_pdf)
      |> Editor.move_page!(4, 0)
      |> Editor.delete_page!(4)

      assert merged_texts(editor) == [second_merged, "Page One", "Page Two", "Page Three"]
      refute first_merged in merged_texts(editor)
    end

    # Its first pages inherit rotation and both boxes from nested `/Pages` nodes.
    # They declare no resources, so the base is one whose root declares none.
    test "merged pages keep the rotation and boxes they inherited" do
      editor = Editor.open!(@structured_pdf)
      on_exit(fn -> Editor.close(editor) end)
      source = Document.open!(@inherited_boxes_pdf)
      on_exit(fn -> Document.close(source) end)
      first = Editor.page_count!(editor)

      Editor.merge!(editor, @inherited_boxes_pdf)
      written = Document.from_binary!(Editor.to_binary!(editor))
      on_exit(fn -> Document.close(written) end)

      for index <- 0..2 do
        page = Enum.at(source, index)
        merged = Enum.at(written, first + index)

        assert Editor.rotation!(editor, first + index) == Document.Page.rotation!(page)
        assert Editor.media_box!(editor, first + index) == Document.Page.media_box!(page)
        assert Document.Page.rotation!(merged) == Document.Page.rotation!(page)
        assert Document.Page.media_box!(merged) == Document.Page.media_box!(page)
        assert Document.Page.crop_box!(merged) == Document.Page.crop_box!(page)
      end
    end

    test "applies pending edits and keeps them" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor
      |> Editor.set_rotation!(0, 90)
      |> Editor.set_title!("Merged")
      |> Editor.embed_file!("data.csv", "a,b\n")
      |> Editor.merge!(@fonts_pdf)

      assert Editor.rotation!(editor, 0) == 90
      assert Editor.metadata!(editor).title == "Merged"
      assert [%EmbeddedFile{name: "data.csv"}] = Editor.embedded_files!(editor)
      assert saved_rotations(editor) |> hd() == 90
    end

    test "attachments can still be added after a merge" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor
      |> Editor.embed_file!("data.csv", "a,b\n")
      |> Editor.merge!(@fonts_pdf)
      |> Editor.embed_file!("more.csv", "c,d\n")

      written = Document.from_binary!(Editor.to_binary!(editor))
      on_exit(fn -> Document.close(written) end)

      assert written |> Document.embedded_files!() |> Enum.map(& &1.name) == [
               "data.csv",
               "more.csv"
             ]
    end

    test "carries a page's annotations" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)
      source = Document.open!(@annotations_pdf)
      on_exit(fn -> Document.close(source) end)

      Editor.merge!(editor, @annotations_pdf)
      written = Document.from_binary!(Editor.to_binary!(editor))
      on_exit(fn -> Document.close(written) end)

      kept = &Enum.map(&1, fn a -> {a.subtype, a.rect, a.action, a.contents} end)
      own = Document.annotations!(source, 0)
      assert own != []
      assert kept.(Document.annotations!(written, 3)) == kept.(own)
    end

    test "carries a page's layers" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.merge!(editor, @render_layers_pdf)
      written = Document.from_binary!(Editor.to_binary!(editor))
      on_exit(fn -> Document.close(written) end)

      assert Document.layers!(written) == ["Shown Layer", "Hidden Layer"]
    end

    # `sample.pdf` declares its font on the `/Pages` node, not on each page.
    test "carries the resources a page inherits" do
      editor = Editor.open!(@fonts_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.merge!(editor, @valid_pdf)

      assert merged_texts(editor) == source_texts(@fonts_pdf) ++ source_texts(@valid_pdf)
    end

    # `degenerate_box.pdf`'s pages declare no resources; `sample.pdf`'s root
    # declares a font.
    test "a page without resources takes none from this document" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.merge!(editor, @degenerate_box_pdf)
      written = Document.from_binary!(Editor.to_binary!(editor))
      on_exit(fn -> Document.close(written) end)

      assert Document.fonts!(written, 0) != []
      assert Document.fonts!(written, 3) == []
    end

    test "tagged pages keep their text and this document its own structure" do
      own = Document.open!(@structured_pdf)
      on_exit(fn -> Document.close(own) end)
      count = Document.page_count!(own)

      for incoming <- [
            @actualtext_pdf,
            @merge_tagged_xobject_pdf,
            @merge_tagged_xobject_plural_pdf
          ] do
        editor = Editor.open!(@structured_pdf)
        on_exit(fn -> Editor.close(editor) end)
        source = Document.open!(incoming)
        on_exit(fn -> Document.close(source) end)

        Editor.merge!(editor, incoming)
        written = Document.from_binary!(Editor.to_binary!(editor))
        on_exit(fn -> Document.close(written) end)

        assert Document.text!(written, count) == Document.text!(source, 0)

        for index <- 0..(count - 1) do
          assert Document.to_markdown!(written, index) == Document.to_markdown!(own, index)
        end
      end
    end

    test "refuses a page whose links go to other pages or named destinations" do
      for name <- ["merge_page_references.pdf", "merge_indirect_destinations.pdf"] do
        editor = Editor.open!(@fonts_pdf)
        on_exit(fn -> Editor.close(editor) end)

        assert {:error, %Error{reason: :unsupported, message: message}} =
                 Editor.merge(editor, Path.join(@fixtures, name))

        assert message =~ "has a link or action that goes to"
        assert Editor.page_count!(editor) == 2
        refute Editor.modified?(editor)
      end
    end

    test "refuses a link to another page, and keeps one to its own page" do
      link = fn page ->
        "<< /Type /Annot /Subtype /Link /Rect [10 10 35 35] /Dest [#{page} 0 R /Fit] >>"
      end

      two_pages = fn target ->
        RawPdf.build([
          "<< /Type /Catalog /Pages 2 0 R >>",
          "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>",
          "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Annots [5 0 R] >>",
          "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] >>",
          link.(target)
        ])
      end

      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :unsupported}} = Editor.merge_binary(editor, two_pages.(4))
      assert Editor.page_count!(editor) == 3

      # Taken one page at a time, the link is given up instead.
      source = Editor.from_binary!(two_pages.(4))
      on_exit(fn -> Editor.close(source) end)
      Editor.merge_binary!(editor, Editor.extract_pages!(source, [0]))
      assert Editor.page_count!(editor) == 4

      Editor.merge_binary!(editor, two_pages.(3))
      written = Document.from_binary!(Editor.to_binary!(editor))
      on_exit(fn -> Document.close(written) end)

      assert [%{destination: {:explicit, 4, "Fit", _}}] = Document.annotations!(written, 4)
    end

    test "refuses a form action that would reach the other document's fields" do
      field = fn name ->
        "<< /T (#{name}) /FT /Tx /V (#{name}) /Type /Annot /Subtype /Widget " <>
          "/Rect [80 40 150 90] /P 3 0 R >>"
      end

      button = fn action ->
        "<< /Type /Annot /Subtype /Link /Rect [100 200 150 220] /A << #{action} >> >>"
      end

      form = fn name, action ->
        RawPdf.page("", "/AcroForm << /Fields [5 0 R] >>", "/Annots [5 0 R 6 0 R]", [
          field.(name),
          button.(action)
        ])
      end

      plain = "/S /URI /URI (https://example.com)"
      submit = "/S /SubmitForm /F (https://example.com/form)"

      merge = fn own, incoming ->
        editor = Editor.from_binary!(own)
        on_exit(fn -> Editor.close(editor) end)
        {Editor.merge_binary(editor, incoming), Editor.page_count!(editor)}
      end

      for action <- [
            submit,
            "/S /ResetForm",
            "/S /ResetForm /Fields [5 0 R] /Flags 1",
            "/S /ImportData /F (values.fdf)",
            "/S /ResetForm /Fields [(mine)]",
            "/S /Hide /T (mine)"
          ] do
        assert {{:error, %Error{reason: :unsupported, message: message}}, 1} =
                 merge.(form.("mine", plain), form.("theirs", action))

        assert message =~ "act on the other's fields"
      end

      # This document's own action would take in the merged fields.
      assert {{:error, %Error{reason: :unsupported}}, 1} =
               merge.(form.("mine", submit), form.("theirs", plain))

      for action <- [
            plain,
            "/S /ResetForm /Fields [5 0 R]",
            "/S /ResetForm /Fields [(theirs)]",
            "/S /Hide /T (theirs)"
          ] do
        assert {{:ok, _}, 2} = merge.(form.("mine", plain), form.("theirs", action))
      end

      # No fields for the action to reach.
      assert {{:ok, _}, 2} = merge.(RawPdf.page("", "", "", []), form.("theirs", submit))
    end

    test "refuses a link that gives its page by number" do
      incoming =
        RawPdf.build([
          "<< /Type /Catalog /Pages 2 0 R >>",
          "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>",
          "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Annots [5 0 R] >>",
          "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] >>",
          "<< /Type /Annot /Subtype /Link /Rect [10 10 35 35] /Dest [1 /Fit] >>"
        ])

      editor = Editor.open!(@fonts_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :unsupported, message: message}} =
               Editor.merge_binary(editor, incoming)

      assert message =~ "has a link or action that goes to"
      assert Editor.page_count!(editor) == 2
    end

    defp resettable(name, field_entries \\ "", catalog \\ "", objects \\ []) do
      field =
        "<< /T (#{name}) /FT /Tx /V (#{name}) /Type /Annot /Subtype /Widget " <>
          "/Rect [80 40 150 90] /P 3 0 R #{field_entries} >>"

      RawPdf.page("", "/AcroForm << /Fields [5 0 R] >> #{catalog}", "/Annots [5 0 R]", [
        field | objects
      ])
    end

    defp assert_fields_kept_apart(own, incoming) do
      editor = Editor.from_binary!(own)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :unsupported, message: message}} =
               Editor.merge_binary(editor, incoming)

      assert message =~ "act on the other's fields"
      assert Editor.page_count!(editor) == 1
    end

    test "refuses a reset naming no fields, which takes in every one" do
      reset = "/AA << /K << /S /ResetForm /Fields [] >> >>"

      assert_fields_kept_apart(resettable("mine"), resettable("theirs", reset))
    end

    test "refuses a reset held by a bookmark" do
      own =
        resettable("mine", "", "/Outlines 6 0 R", [
          "<< /Type /Outlines /First 7 0 R /Last 7 0 R /Count 1 >>",
          "<< /Title (Reset) /Parent 6 0 R /A << /S /ResetForm >> >>"
        ])

      assert_fields_kept_apart(own, resettable("theirs"))
    end

    test "refuses a reset held by a field with no widget" do
      own =
        RawPdf.page("", "/AcroForm << /Fields [5 0 R] >>", "", [
          "<< /T (mine) /FT /Tx /AA << /K << /S /ResetForm >> >> >>"
        ])

      assert_fields_kept_apart(own, resettable("theirs"))
    end

    test "ignores a form action on a page already deleted" do
      own =
        RawPdf.build([
          "<< /Type /Catalog /Pages 2 0 R /AcroForm << /Fields [5 0 R] >> >>",
          "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>",
          "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Annots [5 0 R] >>",
          "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Annots [6 0 R] >>",
          "<< /T (mine) /FT /Tx /Type /Annot /Subtype /Widget /Rect [80 40 150 90] /P 3 0 R >>",
          "<< /Type /Annot /Subtype /Link /Rect [10 10 35 35] /A << /S /ResetForm >> >>"
        ])

      editor = Editor.from_binary!(own)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :unsupported}} =
               Editor.merge_binary(editor, resettable("theirs"))

      Editor.delete_page!(editor, 1)
      assert {:ok, _} = Editor.merge_binary(editor, resettable("theirs"))
    end

    test "refuses a field shown on several pages, not a form spread over them" do
      two_pages = fn fields, annots, objects ->
        {first, second} = annots

        RawPdf.build([
          "<< /Type /Catalog /Pages 2 0 R /AcroForm << /Fields [#{fields}] >> >>",
          "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>",
          "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Annots [#{first}] >>",
          "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Annots [#{second}] >>"
          | objects
        ])
      end

      widget = fn page, extra ->
        "<< /Type /Annot /Subtype /Widget /Parent 5 0 R /Rect [10 10 90 30] " <>
          "/P #{page} 0 R #{extra} >>"
      end

      shared =
        two_pages.("5 0 R", {"6 0 R", "7 0 R"}, [
          "<< /T (shared) /FT /Tx /V (old) /Kids [6 0 R 7 0 R] >>",
          widget.(3, ""),
          widget.(4, "")
        ])

      spread =
        two_pages.("5 0 R", {"6 0 R", "7 0 R"}, [
          "<< /T (person) /Kids [6 0 R 7 0 R] >>",
          widget.(3, "/T (first) /FT /Tx /V (Ada)"),
          widget.(4, "/T (last) /FT /Tx /V (Lovelace)")
        ])

      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)
      Editor.mark_redactions!(editor, 0)
      before = page_text(editor_of(@redact_pdf), 0)

      assert {:error, %Error{reason: :unsupported, message: message}} =
               Editor.merge_binary(editor, shared)

      assert message =~ "'shared'"

      # The refusal carried out no redaction, so unmarking still withdraws it.
      Editor.unmark_redactions!(editor, 0)
      assert page_text(editor, 0) == before

      Editor.merge_binary!(editor, spread)
      Form.put_value!(editor, "person.last", "Byron")
      written = Document.from_binary!(Editor.to_binary!(editor))
      on_exit(fn -> Document.close(written) end)

      assert Form.value!(written, "person.first") == "Ada"
      assert Form.value!(written, "person.last") == "Byron"
    end

    # Pages with form actions and `/SeparationInfo`; `fonts.pdf` has no fields.
    test "pages that refer to the rest of their document keep their text" do
      for name <- [
            "merge_named_fields.pdf",
            "merge_null_resources.pdf"
          ] do
        path = Path.join(@fixtures, name)
        editor = Editor.open!(@fonts_pdf)
        on_exit(fn -> Editor.close(editor) end)

        Editor.merge!(editor, path)

        assert merged_texts(editor) == source_texts(@fonts_pdf) ++ source_texts(path)
      end
    end

    test "does not carry the incoming outline" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.merge!(editor, @outline_pdf)

      assert Editor.to_binary!(editor) |> Document.from_binary!() |> Document.outline!() == []
    end

    test "a field whose name is taken joins as a second field of that name" do
      editor = Editor.open!(@flatten_pdf)
      on_exit(fn -> Editor.close(editor) end)
      Form.put_value!(editor, "full_name", "Ada")

      Editor.merge!(editor, @flatten_pdf)
      written = Document.from_binary!(Editor.to_binary!(editor))
      on_exit(fn -> Document.close(written) end)

      assert ["Ada", other] =
               for(%{name: "full_name", value: value} <- Form.fields!(written), do: value)

      assert other != "Ada"
    end

    test "the written version covers the newer of the two documents" do
      editor = Editor.open!(@fonts_pdf)
      on_exit(fn -> Editor.close(editor) end)
      assert Editor.version(editor) == {1, 3}

      Editor.merge!(editor, @structured_pdf)

      assert "%PDF-1.7" <> _ = Editor.to_binary!(editor)
    end

    # Nested deeper than a dirty scheduler's stack can recurse through.
    test "a page whose objects nest deeply merges or is refused, changing nothing" do
      editor = Editor.open!(@fonts_pdf)
      on_exit(fn -> Editor.close(editor) end)

      for path <- [@merge_deep_chain_pdf, @merge_too_deep_pdf] do
        before = Editor.page_count!(editor)

        case Editor.merge(editor, path) do
          {:ok, ^editor} -> assert Editor.page_count!(editor) == before + 1
          {:error, %Error{}} -> assert Editor.page_count!(editor) == before
        end
      end
    end

    test "a pending redaction is carried out by the merge" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)
      Editor.add_redaction!(editor, 1, %Rect{x: 95.0, y: 695.0, width: 155.0, height: 30.0})

      Editor.merge!(editor, @fonts_pdf)

      assert Editor.page_count!(editor) == 4
      assert page_text(editor, 1) == ""
      refute Editor.marked_for_redaction?(editor, 1)
    end

    test "merges a document that opens without a password" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.merge!(editor, @encrypted_owner_only_pdf)

      assert merged_texts(editor) == source_texts(@valid_pdf) ++ source_texts(@fonts_pdf)
    end

    test "keeps the flatten warnings a pending flatten produced" do
      editor = Editor.open!(@flatten_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor |> Form.flatten!() |> Editor.merge!(@fonts_pdf)

      assert Enum.any?(Editor.flatten_warnings!(editor), &(&1 =~ "orphan"))
    end

    test "keeps this document's form fields and a pending value" do
      editor = Editor.open!(@flatten_pdf)
      on_exit(fn -> Editor.close(editor) end)
      names = editor |> Form.fields!() |> Enum.map(& &1.name) |> Enum.sort()

      editor
      |> Form.put_value!("full_name", "Ada")
      |> Editor.merge!(@fonts_pdf)

      written = Document.from_binary!(Editor.to_binary!(editor))
      on_exit(fn -> Document.close(written) end)

      assert written |> Form.fields!() |> Enum.map(& &1.name) |> Enum.sort() == names
      assert Form.value!(written, "full_name") == "Ada"
    end

    test "merges into an encrypted source opened with its password" do
      editor = Editor.open!(@encrypted_pdf, password: "secret")
      on_exit(fn -> Editor.close(editor) end)
      source = Document.open!(@encrypted_pdf, password: "secret")
      on_exit(fn -> Document.close(source) end)
      own = source |> Enum.map(&Document.Page.text!/1) |> Enum.map(&String.trim/1)

      Editor.merge!(editor, @fonts_pdf)

      assert editor |> merged_texts() |> Enum.take(length(own)) == own
    end

    test "carries a pending rotation to the right page after a deletion" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor
      |> Editor.delete_page!(0)
      |> Editor.set_rotation!(1, 90)
      |> Editor.merge!(@fonts_pdf)

      written = Document.from_binary!(Editor.to_binary!(editor))
      on_exit(fn -> Document.close(written) end)
      pages = Enum.to_list(written)

      assert pages |> Enum.take(2) |> Enum.map(&String.trim(Document.Page.text!(&1))) ==
               ["Page Two", "Page Three"]

      assert Enum.map(pages, &Document.Page.rotation!/1) == [0, 90, 0, 0]
    end

    # Page 1 inherits its 180 from an intermediate `/Pages` node.
    test "keeps the rotation this document's pages inherit" do
      editor = Editor.open!(@rotation_pdf)
      on_exit(fn -> Editor.close(editor) end)
      source = Document.open!(@rotation_pdf)
      on_exit(fn -> Document.close(source) end)
      own = Enum.map(source, &Document.Page.rotation!/1)

      Editor.merge!(editor, @fonts_pdf)

      written = Document.from_binary!(Editor.to_binary!(editor))
      on_exit(fn -> Document.close(written) end)

      assert written |> Enum.map(&Document.Page.rotation!/1) |> Enum.take(length(own)) == own
    end

    test "merges a page without resources where this document declares none" do
      editor = Editor.open!(@structured_pdf)
      on_exit(fn -> Editor.close(editor) end)
      first = Editor.page_count!(editor)

      Editor.merge!(editor, @degenerate_box_pdf)

      written = Document.from_binary!(Editor.to_binary!(editor))
      on_exit(fn -> Document.close(written) end)
      assert Document.fonts!(written, first) == []
    end

    test "refuses an editor with no pages" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      for _ <- 1..3, do: Editor.delete_page!(editor, 0)

      assert {:error, %Error{reason: :unsupported}} = Editor.merge(editor, @fonts_pdf)
    end

    # Page 0 is redacted before page 1's undefined font fails the pass.
    test "refuses an editor whose destructive pass failed partway" do
      editor = Editor.open!(@redact_partial_pdf)
      on_exit(fn -> Editor.close(editor) end)
      Editor.mark_redactions!(editor)
      assert {:error, %Error{reason: :unsupported}} = Editor.apply_redactions(editor)

      assert {:error, %Error{reason: :unsupported, message: message}} =
               Editor.merge(editor, @fonts_pdf)

      assert message =~ "redaction"
      assert Editor.page_count!(editor) == 2
    end

    test "merging a document with no pages changes nothing" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:ok, ^editor} = Editor.merge(editor, @no_pages_pdf)
      assert Editor.page_count!(editor) == 3
      refute Editor.modified?(editor)
    end

    test "merging a document with no pages succeeds even into an editor with none" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)
      for _ <- 1..3, do: Editor.delete_page!(editor, 0)

      assert {:ok, ^editor} = Editor.merge(editor, @no_pages_pdf)
      assert Editor.page_count!(editor) == 0
    end

    test "returns :encrypted for a document that needs a password" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :encrypted}} = Editor.merge(editor, @encrypted_pdf)
    end

    test "returns :invalid_pdf for bytes that are not a PDF or a page tree it cannot walk" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :invalid_pdf}} =
               Editor.merge_binary(editor, File.read!(@invalid_pdf))

      assert {:error, %Error{reason: :invalid_pdf}} = Editor.merge(editor, @broken_page_pdf)
      assert Editor.page_count!(editor) == 3
    end

    @tag :tmp_dir
    test "an incremental save is refused, even after a full one", %{tmp_dir: tmp_dir} do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.merge!(editor, @fonts_pdf)
      Editor.save!(editor, Path.join(tmp_dir, "full.pdf"))

      assert {:error, %Error{reason: :unsupported, message: message}} =
               Editor.save(editor, Path.join(tmp_dir, "incremental.pdf"), incremental: true)

      assert message =~ "merged"
    end

    test "returns :closed on a closed editor" do
      editor = Editor.open!(@valid_pdf)
      Editor.close(editor)

      assert {:error, %Error{reason: :closed}} = Editor.merge(editor, @fonts_pdf)
      assert {:error, %Error{reason: :closed}} = Editor.merge(editor, "missing.pdf")

      assert {:error, %Error{reason: :closed}} =
               Editor.merge_binary(editor, File.read!(@invalid_pdf))
    end

    test "rejects a merge_binary/2 argument that is not a binary" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise FunctionClauseError, fn -> Editor.merge_binary(editor, untyped(nil)) end
    end
  end

  # `rotation.pdf` carries one page per branch of /Rotate resolution: 90 on the
  # leaf, 180 inherited from an intermediate /Pages node, -90 and the invalid 45.
  defp saved_rotations(editor) do
    doc = Document.from_binary!(Editor.to_binary!(editor))
    rotations = Enum.map(doc, &Document.Page.rotation!/1)
    Document.close(doc)

    rotations
  end

  defp rotations(editor) do
    for page <- 0..(Editor.page_count!(editor) - 1), do: Editor.rotation!(editor, page)
  end

  describe "rotation/2" do
    test "answers what the read side answers for the same page" do
      editor = Editor.open!(@rotation_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert rotations(editor) == [90, 180, 270, 0]
      assert rotations(editor) == saved_rotations(editor)
    end

    test "reflects a pending rotation before any save" do
      editor = Editor.open!(@rotation_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.set_rotation!(editor, 0, 180)

      assert {:ok, 180} = Editor.rotation(editor, 0)
    end

    test "returns {:error, :out_of_range} for a page past the end" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :out_of_range}} = Editor.rotation(editor, 3)
    end

    test "raises for a negative page index" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise FunctionClauseError, fn -> Editor.rotation(editor, -1) end
    end
  end

  describe "set_rotation/3" do
    test "returns the same editor and marks it modified" do
      editor = Editor.open!(@rotation_pdf)
      on_exit(fn -> Editor.close(editor) end)
      refute Editor.modified?(editor)

      assert {:ok, ^editor} = Editor.set_rotation(editor, 0, 180)
      assert Editor.modified?(editor)
    end

    test "writes the angle into the saved document" do
      editor = Editor.open!(@rotation_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor |> Editor.set_rotation!(0, 0) |> Editor.set_rotation!(3, 270)

      assert saved_rotations(editor) == [0, 180, 270, 270]
    end

    test "is absolute rather than a delta" do
      editor = Editor.open!(@rotation_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.set_rotation!(editor, 1, 90)

      assert Editor.rotation!(editor, 1) == 90
    end

    test "returns {:error, :out_of_range} for a page past the end" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :out_of_range}} = Editor.set_rotation(editor, 3, 90)
    end

    test "raises for an angle that is not a quadrant" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise FunctionClauseError, fn -> Editor.set_rotation(editor, 0, 45) end
      assert_raise FunctionClauseError, fn -> Editor.set_rotation(editor, 0, -90) end
      assert_raise FunctionClauseError, fn -> Editor.set_rotation(editor, 0, 360) end
    end

    test "raises for a negative page index" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise FunctionClauseError, fn -> Editor.set_rotation(editor, -1, 90) end
    end
  end

  describe "rotate_page_by/3" do
    test "returns the same editor and marks it modified" do
      editor = Editor.open!(@rotation_pdf)
      on_exit(fn -> Editor.close(editor) end)
      refute Editor.modified?(editor)

      assert {:ok, ^editor} = Editor.rotate_page_by(editor, 0, 90)
      assert Editor.modified?(editor)
    end

    test "adds to the angle the page already has, wrapping past 360" do
      editor = Editor.open!(@rotation_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.rotate_page_by!(editor, 0, 90)
      Editor.rotate_page_by!(editor, 1, 270)

      assert Editor.rotation!(editor, 0) == 180
      assert Editor.rotation!(editor, 1) == 90
    end

    test "adds to an inherited angle" do
      editor = Editor.open!(@rotation_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.rotate_page_by!(editor, 1, 90)

      assert Editor.rotation!(editor, 1) == 270
    end

    test "turns anticlockwise for a negative delta" do
      editor = Editor.open!(@rotation_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.rotate_page_by!(editor, 0, -90)

      assert Editor.rotation!(editor, 0) == 0
    end

    test "raises for a delta that is not a multiple of 90" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise FunctionClauseError, fn -> Editor.rotate_page_by(editor, 0, 45) end
      assert_raise FunctionClauseError, fn -> Editor.rotate_page_by(editor, 0, 134) end
      assert_raise FunctionClauseError, fn -> Editor.rotate_page_by!(editor, 0, -45) end
    end

    test "leaves an invalid /Rotate at zero rather than rounding it up" do
      editor = Editor.open!(@rotation_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.rotate_page_by!(editor, 3, 0)

      assert Editor.rotation!(editor, 3) == 0
    end

    test "returns {:error, :out_of_range} for a page past the end" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :out_of_range}} = Editor.rotate_page_by(editor, 3, 90)
    end

    test "accepts a delta larger than a machine integer" do
      editor = Editor.open!(@rotation_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.rotate_page_by!(editor, 0, 36_000_000_090)

      assert Editor.rotation!(editor, 0) == 180
    end

    test "raises for a negative page index or a non-integer delta" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise FunctionClauseError, fn -> Editor.rotate_page_by(editor, -1, 90) end
      assert_raise FunctionClauseError, fn -> Editor.rotate_page_by(editor, 0, untyped(90.0)) end
      assert_raise FunctionClauseError, fn -> Editor.rotate_page_by!(editor, 0, untyped(90.0)) end
    end
  end

  describe "rotate_all_by/2" do
    test "turns every page from its own angle" do
      editor = Editor.open!(@rotation_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:ok, ^editor} = Editor.rotate_all_by(editor, 90)

      assert rotations(editor) == [180, 270, 0, 90]
      assert saved_rotations(editor) == [180, 270, 0, 90]
    end

    test "changes nothing on a document with no pages" do
      editor = Editor.open!(@no_pages_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:ok, ^editor} = Editor.rotate_all_by(editor, 90)
      refute Editor.modified?(editor)
    end

    # `broken_page.pdf`'s /Count claims three pages where the tree holds two, so
    # page 2 clears the bounds check and then fails to resolve — the only fixture
    # where a later page's read fails after an earlier page's has succeeded.
    test "turns no page at all when a later page cannot be read" do
      editor = Editor.open!(@broken_page_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :invalid_pdf}} = Editor.rotate_all_by(editor, 90)

      assert Editor.rotation!(editor, 0) == 0
      refute Editor.modified?(editor)
    end

    test "accepts a delta larger than a machine integer" do
      editor = Editor.open!(@rotation_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.rotate_all_by!(editor, -36_000_000_090)

      assert rotations(editor) == [0, 90, 180, 270]
    end

    test "raises for a non-integer delta or one that is not a multiple of 90" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise FunctionClauseError, fn -> Editor.rotate_all_by(editor, untyped(90.0)) end
      assert_raise FunctionClauseError, fn -> Editor.rotate_all_by(editor, 45) end
      assert_raise FunctionClauseError, fn -> Editor.rotate_all_by!(editor, 134) end
    end
  end

  describe "rotation and the page operations" do
    test "a rotation follows its page through a move" do
      editor = Editor.open!(@rotation_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.move_page!(editor, 0, 3)

      assert rotations(editor) == [180, 270, 0, 90]
      assert saved_rotations(editor) == [180, 270, 0, 90]
    end

    test "a rotation set before a move travels with the page" do
      editor = Editor.open!(@rotation_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor |> Editor.set_rotation!(0, 270) |> Editor.move_page!(0, 3)

      assert Editor.rotation!(editor, 3) == 270
      assert saved_rotations(editor) == [180, 270, 0, 270]
    end

    test "deleting a page does not shift the rotations of the survivors" do
      editor = Editor.open!(@rotation_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.delete_page!(editor, 0)

      assert rotations(editor) == [180, 270, 0]
      assert saved_rotations(editor) == [180, 270, 0]
    end

    test "rotating after a deletion turns the page that survived" do
      editor = Editor.open!(@rotation_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor |> Editor.delete_page!(0) |> Editor.rotate_page_by!(0, 90)

      assert saved_rotations(editor) == [270, 270, 0]
    end
  end

  @letter %Rect{x: +0.0, y: +0.0, width: 612.0, height: 792.0}
  @small_box %Rect{x: +0.0, y: +0.0, width: 100.0, height: 50.0}
  @widest_box %Rect{x: -1.0e18, y: -1.0e18, width: 2.0e18, height: 2.0e18}
  @all_sides [left: 10, right: 10, top: 10, bottom: 10]

  defp saved_boxes(editor) do
    doc = Document.from_binary!(Editor.to_binary!(editor))
    boxes = Enum.map(doc, &{Document.Page.media_box!(&1), saved_crop(&1)})
    Document.close(doc)

    boxes
  end

  defp assert_boxes_match(%Rect{} = box, expected) do
    for field <- [:x, :y, :width, :height] do
      assert_in_delta Map.fetch!(box, field) / Map.fetch!(expected, field), 1.0, 1.0e-6
    end
  end

  # A malformed crop box reports its reason so the whole document stays listable.
  defp saved_crop(page) do
    case Document.Page.crop_box(page) do
      {:ok, rect} -> rect
      {:error, %Error{reason: reason}} -> reason
    end
  end

  defp boxes(editor) do
    for page <- 0..(Editor.page_count!(editor) - 1) do
      {Editor.media_box!(editor, page), Editor.crop_box!(editor, page)}
    end
  end

  describe "media_box/2" do
    test "answers what the read side answers for the same page" do
      editor = Editor.open!(@media_box_pdf)
      on_exit(fn -> Editor.close(editor) end)
      doc = Document.open!(@media_box_pdf)
      on_exit(fn -> Document.close(doc) end)

      for page <- 0..4 do
        assert Editor.media_box!(editor, page) ==
                 Document.Page.media_box!(Document.page!(doc, page))
      end

      assert %Rect{width: 300.0, height: 500.0} = Editor.media_box!(editor, 2)
    end

    test "reports a page with no /MediaBox above it as US Letter" do
      editor = Editor.open!(@media_box_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert Editor.media_box!(editor, 5) == %Rect{x: 0.0, y: 0.0, width: 612.0, height: 792.0}
    end

    test "reflects a pending box before any save" do
      editor = Editor.open!(@media_box_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.set_media_box!(editor, 5, @small_box)

      assert Editor.media_box!(editor, 5) == @small_box
    end

    test "returns {:error, :out_of_range} for a page past the end" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :out_of_range}} = Editor.media_box(editor, 3)
      assert_raise Error, fn -> Editor.media_box!(editor, 3) end
    end

    test "raises for a negative page index" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise FunctionClauseError, fn -> Editor.media_box(editor, -1) end
    end
  end

  describe "crop_box/2" do
    test "answers what the read side answers for the same page" do
      editor = Editor.open!(@crop_box_pdf)
      on_exit(fn -> Editor.close(editor) end)
      doc = Document.open!(@crop_box_pdf)
      on_exit(fn -> Document.close(doc) end)

      for page <- [0, 1, 2, 3, 4, 6, 7] do
        assert Editor.crop_box!(editor, page) ==
                 Document.Page.crop_box!(Document.page!(doc, page))
      end

      assert %Rect{x: 50.0, y: 50.0, width: 250.0, height: 350.0} = Editor.crop_box!(editor, 1)
      assert Editor.crop_box!(editor, 2) == %Rect{x: 0.0, y: 0.0, width: 100.0, height: 100.0}
      assert Editor.crop_box!(editor, 4) == nil
      assert Editor.crop_box!(editor, 7) == nil
    end

    test "reports a malformed /CropBox as :invalid_pdf" do
      editor = Editor.open!(@crop_box_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :invalid_pdf}} = Editor.crop_box(editor, 5)
    end

    test "reflects a pending box before any save" do
      editor = Editor.open!(@crop_box_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.set_crop_box!(editor, 4, @small_box)

      assert Editor.crop_box!(editor, 4) == @small_box
    end

    test "returns {:error, :out_of_range} for a page past the end" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :out_of_range}} = Editor.crop_box(editor, 3)
    end
  end

  describe "set_media_box/3" do
    test "returns the same editor and marks it modified" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      refute Editor.modified?(editor)
      assert {:ok, ^editor} = Editor.set_media_box(editor, 0, @small_box)
      assert Editor.modified?(editor)
    end

    test "writes the box into the saved document" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.set_media_box!(editor, 1, @small_box)

      assert saved_boxes(editor) == [{@letter, nil}, {@small_box, nil}, {@letter, nil}]
    end

    test "gives a page with no /MediaBox one that reads back after a save" do
      editor = Editor.open!(@media_box_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.set_media_box!(editor, 5, @small_box)

      assert saved_boxes(editor) |> Enum.at(5) == {@small_box, nil}
    end

    test "normalizes reversed corners and reports the box as it will be written" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.set_media_box!(editor, 0, %Rect{x: 100.0, y: 50.0, width: -100.0, height: -50.0})

      assert Editor.media_box!(editor, 0) == @small_box
      assert saved_boxes(editor) |> hd() == {@small_box, nil}
    end

    test "leaves an existing /CropBox alone" do
      editor = Editor.open!(@crop_box_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.set_media_box!(editor, 0, @small_box)

      crop = %Rect{x: 10.0, y: 20.0, width: 200.0, height: 300.0}
      assert Editor.crop_box!(editor, 0) == crop
      assert saved_boxes(editor) |> hd() == {@small_box, crop}
    end

    test "returns {:error, :out_of_range} for a page past the end" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :out_of_range}} = Editor.set_media_box(editor, 3, @small_box)
      refute Editor.modified?(editor)
    end

    test "raises for a box whose corner overflows a 32-bit float" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise ArgumentError, ~r/32-bit float/, fn ->
        Editor.set_media_box(editor, 0, %Rect{x: 2.0e38, y: 0.0, width: 2.0e38, height: 10.0})
      end

      refute Editor.modified?(editor)
    end

    test "raises for a field of the wrong type, naming it" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise ArgumentError, ~r/Could not decode field :width/, fn ->
        Editor.set_media_box(editor, 0, %Rect{x: 0.0, y: 0.0, width: "10", height: 10.0})
      end

      refute Editor.modified?(editor)
    end

    test "raises for a box with a corner past 1.0e18 points" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      for rect <- [
            %Rect{x: -1.0e20, y: 0, width: 2.0e20, height: 792},
            %Rect{x: 1.0e18, y: 0, width: 1.0e18, height: 792}
          ] do
        assert_raise ArgumentError, ~r/^invalid rect, expected corners of at most 1.0e18/, fn ->
          Editor.set_media_box(editor, 0, rect)
        end
      end

      refute Editor.modified?(editor)
    end

    test "the largest box it accepts reads back" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.set_media_box!(editor, 0, @widest_box)

      assert_boxes_match(saved_boxes(editor) |> hd() |> elem(0), @widest_box)
    end

    test "raises for a negative page index" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise FunctionClauseError, fn -> Editor.set_media_box(editor, -1, @small_box) end
    end
  end

  describe "set_crop_box/3" do
    test "returns the same editor and marks it modified" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:ok, ^editor} = Editor.set_crop_box(editor, 0, @small_box)
      assert Editor.modified?(editor)
    end

    test "writes the box into the saved document without touching the media box" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.set_crop_box!(editor, 2, @small_box)

      assert saved_boxes(editor) == [{@letter, nil}, {@letter, nil}, {@letter, @small_box}]
    end

    test "replaces an inherited crop box on the page alone" do
      editor = Editor.open!(@crop_box_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.set_crop_box!(editor, 1, @small_box)

      assert Editor.crop_box!(editor, 1) == @small_box
      assert saved_boxes(editor) |> Enum.at(1) == {@letter, @small_box}
    end

    test "is not checked against the media box" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      outside = %Rect{x: 1000.0, y: 1000.0, width: 10.0, height: 10.0}
      Editor.set_crop_box!(editor, 0, outside)

      assert saved_boxes(editor) |> hd() == {@letter, outside}
    end

    test "returns {:error, :out_of_range} for a page past the end" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :out_of_range}} = Editor.set_crop_box(editor, 3, @small_box)
    end

    test "raises for a box whose corner overflows a 32-bit float" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise ArgumentError, ~r/32-bit float/, fn ->
        Editor.set_crop_box(editor, 0, %Rect{x: 0.0, y: -2.0e38, width: 10.0, height: -2.0e38})
      end
    end

    test "raises for a field of the wrong type, naming it" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise ArgumentError, ~r/Could not decode field :width/, fn ->
        Editor.set_crop_box(editor, 0, %Rect{x: 0.0, y: 0.0, width: "10", height: 10.0})
      end

      refute Editor.modified?(editor)
    end

    test "raises for a box with a corner past 1.0e18 points" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise ArgumentError, ~r/^invalid rect, expected corners of at most 1.0e18/, fn ->
        Editor.set_crop_box(editor, 0, %Rect{x: 0, y: -1.0e20, width: 612, height: 2.0e20})
      end

      refute Editor.modified?(editor)
    end

    test "the largest box it accepts reads back" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor |> Editor.set_media_box!(0, @widest_box) |> Editor.set_crop_box!(0, @widest_box)

      assert_boxes_match(saved_boxes(editor) |> hd() |> elem(1), @widest_box)
    end
  end

  describe "crop_margins/2" do
    test "returns the same editor and marks it modified" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:ok, ^editor} = Editor.crop_margins(editor, @all_sides)
      assert Editor.modified?(editor)
    end

    test "insets every page's media box, inherited and reversed ones included" do
      editor = Editor.open!(@media_box_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor
      |> Editor.set_media_box!(5, %Rect{x: 0.0, y: 0.0, width: 200.0, height: 100.0})
      |> Editor.crop_margins!(left: 10, right: 20, top: 30, bottom: 40)

      assert Enum.map(saved_boxes(editor), &elem(&1, 1)) == [
               %Rect{x: 20.0, y: 60.0, width: 582.0, height: 722.0},
               %Rect{x: 10.0, y: 40.0, width: 582.0, height: 722.0},
               %Rect{x: 10.0, y: 40.0, width: 270.0, height: 430.0},
               %Rect{x: 10.0, y: 40.0, width: 270.0, height: 330.0},
               %Rect{x: 10.0, y: 40.0, width: 270.0, height: 330.0},
               %Rect{x: 10.0, y: 40.0, width: 170.0, height: 30.0}
             ]
    end

    test "defaults an omitted side to zero" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.crop_margins!(editor, left: 100)

      assert Editor.crop_box!(editor, 0) == %Rect{x: 100.0, y: 0.0, width: 512.0, height: 792.0}
      assert Editor.crop_box!(Editor.crop_margins!(editor, []), 0) == @letter
    end

    test "replaces the crop box a page already has" do
      editor = Editor.open!(@crop_box_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.crop_margins!(editor, @all_sides)

      inset = %Rect{x: 10.0, y: 10.0, width: 592.0, height: 772.0}
      assert Enum.map(boxes(editor), &elem(&1, 1)) == List.duplicate(inset, 8)
    end

    test "changes nothing on a document with no pages" do
      editor = Editor.open!(@no_pages_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:ok, ^editor} = Editor.crop_margins(editor, @all_sides)
      refute Editor.modified?(editor)
    end

    test "crops no page at all when one page's media box cannot be read" do
      editor = Editor.open!(@broken_page_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :invalid_pdf}} = Editor.crop_margins(editor, @all_sides)
      assert Editor.crop_box!(editor, 0) == nil
      refute Editor.modified?(editor)
    end

    test "crops no page at all when the margins leave one page with no area" do
      editor = Editor.open!(@media_box_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.set_media_box!(editor, 5, @small_box)
      Editor.to_binary!(editor)
      refute Editor.modified?(editor)

      assert {:error, %Error{reason: :other, message: message}} =
               Editor.crop_margins(editor, left: 50, right: 50)

      assert message =~ "page 5"
      assert Editor.crop_box!(editor, 0) == nil
      refute Editor.modified?(editor)
    end

    test "raises for an unknown key, a negative margin, an oversized one or a non-number" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise ArgumentError, ~r/:lef/, fn -> Editor.crop_margins(editor, lef: 1) end
      assert_raise ArgumentError, ~r/:top/, fn -> Editor.crop_margins(editor, top: -1) end
      assert_raise ArgumentError, ~r/:right/, fn -> Editor.crop_margins(editor, right: 1.0e39) end
      assert_raise ArgumentError, ~r/:bottom/, fn -> Editor.crop_margins(editor, bottom: "1") end
      refute Editor.modified?(editor)
    end

    test "an integer margin too large for 64 bits is a margin, not an argument error" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{}} = Editor.crop_margins(editor, left: 10_000_000_000_000_000_000)
    end
  end

  describe "page boxes and the page operations" do
    test "a crop box follows its page through a move" do
      editor = Editor.open!(@crop_box_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.move_page!(editor, 0, 6)

      leaf = %Rect{x: 10.0, y: 20.0, width: 200.0, height: 300.0}
      assert Editor.crop_box!(editor, 6) == leaf
      assert saved_boxes(editor) |> Enum.at(6) == {@letter, leaf}
    end

    test "a box set before a move travels with the page" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor |> Editor.set_media_box!(0, @small_box) |> Editor.move_page!(0, 2)

      assert Editor.media_box!(editor, 2) == @small_box
      assert saved_boxes(editor) == [{@letter, nil}, {@letter, nil}, {@small_box, nil}]
    end

    test "deleting a page does not shift the boxes of the survivors" do
      editor = Editor.open!(@crop_box_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.delete_page!(editor, 0)

      inherited = %Rect{x: 50.0, y: 50.0, width: 250.0, height: 350.0}
      assert Editor.crop_box!(editor, 0) == inherited
      assert Editor.crop_box!(editor, 3) == nil
      assert saved_boxes(editor) |> hd() == {@letter, inherited}
    end

    test "setting a box after a deletion changes the page that survived" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor |> Editor.delete_page!(0) |> Editor.set_crop_box!(0, @small_box)

      assert saved_boxes(editor) == [{@letter, @small_box}, {@letter, nil}]
    end
  end

  @erase_rect %Rect{x: 72.0, y: 700.0, width: 200.0, height: 40.0}

  defp saved_whiteouts(editor) do
    doc = Document.from_binary!(Editor.to_binary!(editor))

    pages =
      Enum.map(doc, fn page ->
        rects = page |> Document.Page.rects!() |> Enum.map(&{&1.bbox, &1.fill_color})
        {String.trim(Document.Page.text!(page)), rects}
      end)

    Document.close(doc)

    pages
  end

  describe "erase_region/3" do
    test "returns the same editor and marks it modified" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)
      refute Editor.modified?(editor)

      assert {:ok, ^editor} = Editor.erase_region(editor, 0, @erase_rect)
      assert Editor.modified?(editor)
    end

    test "paints a white rectangle over the region and leaves the text beneath it" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.erase_region!(editor, 0, @erase_rect)

      white = %PdfElixide.Color.RGB{r: 1.0, g: 1.0, b: 1.0}

      assert saved_whiteouts(editor) == [
               {"Page One", [{@erase_rect, white}]},
               {"Page Two", []},
               {"Page Three", []}
             ]
    end

    test "normalizes reversed corners" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.erase_region!(editor, 0, %Rect{x: 272.0, y: 740.0, width: -200.0, height: -40.0})

      assert [{_, [{@erase_rect, _}]} | _] = saved_whiteouts(editor)
    end

    test "returns {:error, :out_of_range} for a page past the end" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :out_of_range}} = Editor.erase_region(editor, 3, @erase_rect)
    end

    # The fixture's `/Contents` refers to an array object rather than a stream.
    test "covers a page whose content streams are an indirect array" do
      editor = Editor.open!(@indirect_contents_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.erase_region!(editor, 0, @erase_rect)

      assert [{text, [{@erase_rect, _white}]} | _] = saved_whiteouts(editor)
      assert text =~ "Indirect"
    end

    test "raises for a negative page index" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise FunctionClauseError, fn -> Editor.erase_region(editor, -1, @erase_rect) end
    end

    test "returns {:error, :closed} for a closed editor" do
      editor = Editor.open!(@valid_pdf)
      Editor.close(editor)

      assert {:error, %Error{reason: :closed}} = Editor.erase_region(editor, 0, @erase_rect)
    end
  end

  describe "erase_regions/3" do
    test "paints every rectangle in the list" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      other = %Rect{x: 72.0, y: 600.0, width: 100.0, height: 20.0}
      Editor.erase_regions!(editor, 0, [@erase_rect, other])

      assert [{"Page One", rects} | _] = saved_whiteouts(editor)
      assert Enum.map(rects, &elem(&1, 0)) == [@erase_rect, other]
    end

    test "raises for an empty list" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise ArgumentError, ~r/at least one region/, fn ->
        Editor.erase_regions(editor, 0, untyped([]))
      end

      refute Editor.modified?(editor)
    end

    test "raises for a wrong-typed field, naming it" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise ArgumentError, ~r/Could not decode field :x/, fn ->
        Editor.erase_regions(editor, 0, [%Rect{x: "72", y: 700.0, width: 200.0, height: 40.0}])
      end
    end

    # In the first two only the far corner overflows; each field fits on its own.
    test "raises for a region whose corner overflows a 32-bit float" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise ArgumentError, ~r/expected corners that fit a 32-bit float/, fn ->
        Editor.erase_regions(editor, 0, [%Rect{x: 2.0e38, y: 0.0, width: 2.0e38, height: 10.0}])
      end

      assert_raise ArgumentError, ~r/expected corners that fit a 32-bit float/, fn ->
        Editor.erase_region(editor, 0, %Rect{x: 0.0, y: -2.0e38, width: 10.0, height: -2.0e38})
      end

      assert_raise ArgumentError, ~r/expected corners that fit a 32-bit float/, fn ->
        Editor.erase_regions(editor, 0, [%Rect{x: 1.0e300, y: 0.0, width: 10.0, height: 10.0}])
      end

      refute Editor.modified?(editor)
    end

    test "accepts an integer coordinate too large for 64 bits that fits a 32-bit float" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)
      big = 10_000_000_000_000_000_000

      assert {:ok, _} = Editor.erase_region(editor, 0, %Rect{x: big, y: 0, width: 1, height: 1})
      assert {:ok, _} = Editor.add_redaction(editor, 0, %Rect{x: big, y: 0, width: 1, height: 1})
    end

    test "raises for a region whose corners fit a 32-bit float but whose size does not" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise ArgumentError, ~r/expected a width and height that fit a 32-bit float/, fn ->
        Editor.erase_region(editor, 0, %Rect{x: -3.0e38, y: 0.0, width: 6.0e38, height: 10.0})
      end

      assert_raise ArgumentError, ~r/expected a width and height that fit a 32-bit float/, fn ->
        Editor.set_crop_box(editor, 0, %Rect{x: 0.0, y: 3.0e38, width: 10.0, height: -6.0e38})
      end

      refute Editor.modified?(editor)
    end

    test "returns {:error, :out_of_range} for a page past the end" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :out_of_range}} =
               Editor.erase_regions(editor, 3, [@erase_rect])
    end
  end

  describe "clear_erase_regions/2" do
    test "drops the pending regions so the written page is untouched" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor |> Editor.erase_region!(0, @erase_rect) |> Editor.clear_erase_regions!(0)

      assert [{"Page One", []} | _] = saved_whiteouts(editor)
    end

    test "leaves the other pages' regions alone" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor
      |> Editor.erase_region!(0, @erase_rect)
      |> Editor.erase_region!(1, @erase_rect)
      |> Editor.clear_erase_regions!(0)

      assert [{"Page One", []}, {"Page Two", [_]}, {"Page Three", []}] = saved_whiteouts(editor)
    end

    test "returns {:error, :out_of_range} for a page past the end" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :out_of_range}} = Editor.clear_erase_regions(editor, 3)
    end

    test "raises for a negative page index" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise FunctionClauseError, fn -> Editor.clear_erase_regions(editor, -1) end
    end
  end

  describe "erased regions and the page operations" do
    test "a region follows its page through a move" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor |> Editor.erase_region!(0, @erase_rect) |> Editor.move_page!(0, 2)

      assert [{"Page Two", []}, {"Page Three", []}, {"Page One", [_]}] = saved_whiteouts(editor)
    end

    test "erasing after a deletion paints the page that survived" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor |> Editor.delete_page!(0) |> Editor.erase_region!(0, @erase_rect)

      assert [{"Page Two", [_]}, {"Page Three", []}] = saved_whiteouts(editor)
    end
  end

  describe "erased regions and flattening" do
    test "covers a flattened annotation once the flattened document is reopened" do
      flattened = Editor.open!(@flatten_pdf)
      on_exit(fn -> Editor.close(flattened) end)

      bytes = flattened |> Editor.flatten_annotations!() |> Editor.to_binary!()

      editor = Editor.from_binary!(bytes)
      on_exit(fn -> Editor.close(editor) end)

      Editor.erase_region!(editor, 0, %Rect{x: 0.0, y: 0.0, width: 612.0, height: 792.0})

      assert editor |> Editor.to_binary!(compress: false) |> PdfElixide.ContentOrder.page0() ==
               [:original, :flattened, :whiteout]
    end
  end

  @redact_rect %Rect{x: 95.0, y: 695.0, width: 105.0, height: 30.0}
  @red %PdfElixide.Color.RGB{r: 1.0, g: 0.0, b: 0.0}

  defp page_text(editor, index) do
    doc = written(editor)
    text = doc |> Document.text!(index) |> String.trim()
    Document.close(doc)
    text
  end

  describe "mark_redactions/2" do
    test "returns the same editor and marks it modified" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      refute Editor.modified?(editor)
      assert {:ok, ^editor} = Editor.mark_redactions(editor, 0)
      assert Editor.modified?(editor)
    end

    test "paints each redaction annotation in its own interior color" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.mark_redactions!(editor, 0)

      doc = written(editor)
      rects = doc |> Document.rects!(0) |> Enum.map(&{&1.bbox, &1.fill_color})
      Document.close(doc)

      # The second annotation declares no /IC, so nothing is drawn there.
      assert rects == [{@redact_rect, @red}]
    end

    test "removes the covered text from the written bytes" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.mark_redactions!(editor, 0)
      bytes = Editor.to_binary!(editor, compress: false)

      assert :binary.match(bytes, "Secret") == :nomatch
      assert page_text(editor, 0) == "Kept"
    end

    test "removes the redaction annotations and keeps the rest" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      doc = Document.open!(@redact_pdf)

      assert doc |> Document.annotations!(0) |> Enum.map(& &1.subtype) == [
               :redact,
               :redact,
               :link
             ]

      Document.close(doc)

      Editor.mark_redactions!(editor, 0)

      written = written(editor)
      assert [%{subtype: :link}] = Document.annotations!(written, 0)
      Document.close(written)
    end

    test "leaves an unmarked page alone" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.mark_redactions!(editor, 0)

      doc = written(editor)
      assert Document.rects!(doc, 1) == []
      Document.close(doc)
    end

    test "returns {:error, :out_of_range} for a page past the end" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :out_of_range}} = Editor.mark_redactions(editor, 2)
    end

    test "raises for a negative page index" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise FunctionClauseError, fn -> Editor.mark_redactions(editor, -1) end
    end

    test "returns {:error, :closed} for a closed editor" do
      editor = Editor.open!(@redact_pdf)
      Editor.close(editor)

      assert {:error, %Error{reason: :closed}} = Editor.mark_redactions(editor, 0)
    end

    test "removes text from a page whose content streams are an indirect array" do
      editor = Editor.open!(@redact_indirect_pdf)
      on_exit(fn -> Editor.close(editor) end)
      plain = Document.open!(@redact_indirect_pdf)
      before = Document.text!(plain, 0)
      Document.close(plain)
      assert before =~ "Indirect"

      Editor.mark_redactions!(editor, 0)

      refute page_text(editor, 0) == before
    end

    test "allows an indirect content array on a page with no redaction annotations" do
      editor = Editor.open!(@indirect_contents_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:ok, ^editor} = Editor.mark_redactions(editor, 0)
    end

    test "a /Contents that is not a stream leaves nothing to remove" do
      editor = Editor.open!(@redact_unreadable_annotated_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.mark_redactions!(editor, 0)

      assert page_text(editor, 0) == ""
    end

    # A page carrying no redaction annotation produces no overlay and contributes
    # no region, so the mark stays harmless whatever its /Contents — the guard
    # must not become blanket.
    test "allows an indirect /Contents that is not a stream with no annotations" do
      editor = Editor.open!(@redact_unreadable_contents_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:ok, ^editor} = Editor.mark_redactions(editor, 0)
      assert {:ok, %PdfElixide.RedactionReport{regions: 0}} = Editor.apply_redactions(editor)
    end
  end

  describe "mark_redactions/1" do
    test "marks every page" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:ok, ^editor} = Editor.mark_redactions(editor)

      assert Editor.marked_for_redaction?(editor, 0)
      assert Editor.marked_for_redaction?(editor, 1)
    end

    test "marks the page that survived a deletion" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      # After the deletion, output page 0 is source page 1.
      editor |> Editor.delete_page!(0) |> Editor.mark_redactions!()

      assert Editor.marked_for_redaction?(editor, 0)
    end

    test "removes the covered text from every page on the next write" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.mark_redactions!(editor)

      assert page_text(editor, 0) == "Kept"
      assert page_text(editor, 1) == "Second"
    end
  end

  describe "unmark_redactions/2" do
    test "leaves the next write painting nothing" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor |> Editor.mark_redactions!(0) |> Editor.unmark_redactions!(0)

      doc = written(editor)
      assert Document.rects!(doc, 0) == []
      Document.close(doc)
    end

    test "leaves modified?/1 as it was" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:ok, ^editor} = Editor.unmark_redactions(editor, 0)
      refute Editor.modified?(editor)
    end

    test "refuses a page with a region added with add_redaction/3" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)
      Editor.add_redaction!(editor, 1, %Rect{x: 95.0, y: 695.0, width: 155.0, height: 30.0})

      assert {:error, %Error{reason: :unsupported}} = Editor.unmark_redactions(editor, 1)

      assert Editor.marked_for_redaction?(editor, 1)
      assert page_text(editor, 1) == ""
    end

    test "returns {:error, :out_of_range} for a page past the end" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :out_of_range}} = Editor.unmark_redactions(editor, 2)
    end
  end

  describe "marked_for_redaction?/2" do
    test "answers before and after a mark" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      refute Editor.marked_for_redaction?(editor, 0)
      Editor.mark_redactions!(editor, 0)
      assert Editor.marked_for_redaction?(editor, 0)
      refute Editor.marked_for_redaction?(editor, 1)
    end

    test "raises :out_of_range for a page past the end" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise Error, fn -> Editor.marked_for_redaction?(editor, 2) end
    end
  end

  describe "marked_for_redaction/2" do
    test "answers in a tuple before and after a mark" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert Editor.marked_for_redaction(editor, 0) == {:ok, false}
      Editor.mark_redactions!(editor, 0)
      assert Editor.marked_for_redaction(editor, 0) == {:ok, true}
    end

    test "returns :out_of_range for a page past the end" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :out_of_range}} = Editor.marked_for_redaction(editor, 2)
    end
  end

  describe "redaction_count/2" do
    test "counts one region per quadrilateral of each redaction annotation" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      # The second annotation declares two /QuadPoints quads.
      assert Editor.redaction_count!(editor, 0) == 3
      assert Editor.redaction_count!(editor, 1) == 0
    end

    test "rises with each queued region" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.add_redaction!(editor, 1, @redact_rect)

      assert Editor.redaction_count!(editor, 1) == 1
    end

    test "returns {:error, :out_of_range} for a page past the end" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :out_of_range}} = Editor.redaction_count(editor, 2)
    end
  end

  describe "add_redaction/3,4" do
    test "returns the same editor and marks it modified" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:ok, ^editor} = Editor.add_redaction(editor, 1, @redact_rect)
      assert Editor.modified?(editor)
    end

    test "removes the covered text on the next write" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      region = %Rect{x: 95.0, y: 695.0, width: 155.0, height: 30.0}
      Editor.add_redaction!(editor, 1, region, @red)

      assert :binary.match(Editor.to_binary!(editor, compress: false), "Second") == :nomatch
      doc = written(editor)
      assert doc |> Document.rects!(1) |> Enum.map(&{&1.bbox, &1.fill_color}) == [{region, @red}]
      Document.close(doc)
    end

    test "normalizes reversed corners" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      reversed = %Rect{x: 250.0, y: 725.0, width: -155.0, height: -30.0}
      Editor.add_redaction!(editor, 1, reversed)

      assert %{glyphs_removed: removed} = Editor.apply_redactions!(editor)
      assert removed > 0
    end

    test "raises for a region whose corner overflows a 32-bit float" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      overflowing = %Rect{x: 2.0e38, y: 0.0, width: 2.0e38, height: 10.0}

      assert_raise ArgumentError,
                   ~r/^invalid rect, expected corners that fit a 32-bit float/,
                   fn ->
                     Editor.add_redaction(editor, 1, overflowing)
                   end

      refute Editor.modified?(editor)
    end

    test "raises for a wrong-typed rectangle field, naming it" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise ArgumentError, ~r/Could not decode field :x/, fn ->
        Editor.add_redaction(editor, 1, %Rect{x: "95", y: 695.0, width: 10.0, height: 10.0})
      end
    end

    test "raises for a fill that is not an RGB color" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise FunctionClauseError, fn ->
        Editor.add_redaction(editor, 1, @redact_rect, untyped({1.0, 0.0, 0.0}))
      end
    end

    test "returns {:error, :out_of_range} for a page past the end" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :out_of_range}} =
               Editor.add_redaction(editor, 2, @redact_rect)
    end

    test "marks the page, so a write applies its own redaction annotations too" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      # Page 0 carries `/Redact` annotations; page 1 carries none.
      Editor.add_redaction!(editor, 0, %Rect{x: 0.0, y: 0.0, width: 10.0, height: 10.0}, @red)

      assert Editor.marked_for_redaction?(editor, 0)
      assert page_text(editor, 0) == "Kept"
    end

    test "raises for a fill component outside 0.0..1.0" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise ArgumentError, ~r/fill/, fn ->
        Editor.add_redaction(editor, 1, @redact_rect, %PdfElixide.Color.RGB{
          r: 2.0,
          g: 0.0,
          b: 0.0
        })
      end

      refute Editor.modified?(editor)
      assert {:ok, ^editor} = Editor.add_redaction(editor, 1, @redact_rect, @red)
    end
  end

  describe "apply_redactions/1,2" do
    # The written bytes, followed by every compressed stream in the clear.
    defp inflated(bytes) do
      for [stream] <- Regex.scan(~r/stream\r?\n(.*?)endstream/s, bytes, capture: :all_but_first),
          into: bytes do
        z = :zlib.open()
        :ok = :zlib.inflateInit(z)

        try do
          z |> :zlib.inflate(stream) |> IO.iodata_to_binary()
        rescue
          ErlangError -> ""
        after
          :zlib.close(z)
        end
      end
    end

    test "removes the covered text from the written bytes and keeps the rest" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.mark_redactions!(editor, 0)

      assert %PdfElixide.RedactionReport{
               regions: 3,
               glyphs_removed: removed,
               bytes_removed: bytes
             } =
               Editor.apply_redactions!(editor)

      assert removed > 0
      assert bytes > 0

      written = Editor.to_binary!(editor)
      assert :binary.match(written, "Secret") == :nomatch
      assert :binary.match(written, "Kept") != :nomatch

      doc = Document.from_binary!(written)
      assert String.trim(Document.text!(doc, 0)) == "Kept"
      Document.close(doc)
    end

    # Page 0 carries a `/Link` beside its two `/Redact` annotations.
    test "removes the redaction annotations and keeps the rest of the page's" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.mark_redactions!(editor, 0)
      Editor.apply_redactions!(editor)

      doc = written(editor)
      assert [%{subtype: :link}] = Document.annotations!(doc, 0)
      Document.close(doc)
    end

    test "refuses a region added after the pass" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)
      Editor.mark_redactions!(editor, 0)
      Editor.apply_redactions!(editor)

      assert {:error, %Error{reason: :unsupported}} =
               Editor.add_redaction(editor, 1, @redact_rect)

      assert page_text(editor, 1) == "Second"
    end

    test "applies the redaction annotations of pages nobody marked" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert %{regions: 3, glyphs_removed: removed} = Editor.apply_redactions!(editor)

      assert removed > 0
      assert page_text(editor, 0) == "Kept"
    end

    test "removes text from an encrypted document" do
      path = Path.join(@fixtures, "encrypted_array_contents.pdf")
      editor = Editor.open!(path, password: "secret")
      on_exit(fn -> Editor.close(editor) end)

      assert editor |> Editor.to_binary!() |> Document.from_binary!() |> Document.text!(0) =~
               ~r/\w/

      Editor.add_redaction!(editor, 0, %Rect{x: 0.0, y: 0.0, width: 612.0, height: 792.0})

      assert %{glyphs_removed: removed} = Editor.apply_redactions!(editor)
      assert removed > 0
      assert page_text(editor, 0) == ""
    end

    # A second pass rebuilds the page from the source, hidden layers included.
    test "is refused once a write has carried redactions out" do
      for write <- [&Editor.to_binary!/1, &Editor.extract_pages!(&1, [0])] do
        editor = Editor.open!(@render_layers_pdf)
        on_exit(fn -> Editor.close(editor) end)
        region = %Rect{x: 1.0, y: 1.0, width: 2.0, height: 2.0}
        Editor.add_redaction!(editor, 0, region)
        write.(editor)

        assert {:error, %Error{reason: :unsupported}} =
                 Editor.apply_redactions(editor, strip_hidden_layers: false)

        assert {:error, %Error{reason: :unsupported}} = Editor.add_redaction(editor, 0, region)

        for _ <- 1..2 do
          bytes = Editor.to_binary!(editor, compress: false)
          assert bytes =~ "(Shown)"
          refute bytes =~ "(Hidden)"
        end
      end
    end

    test "still runs after a write that redacted nothing" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)
      Editor.to_binary!(editor)
      Editor.mark_redactions!(editor, 0)
      Editor.extract_pages!(editor, [1])

      assert {:ok, %{glyphs_removed: removed}} = Editor.apply_redactions(editor)
      assert removed > 0
    end

    test "still runs after a write refused to keep a signature" do
      editor = Editor.open!(Path.join(@fixtures, "form_signature_cms.pdf"))
      on_exit(fn -> Editor.close(editor) end)
      Editor.add_redaction!(editor, 0, %Rect{x: 1.0, y: 1.0, width: 2.0, height: 2.0})
      assert {:error, %Error{reason: :unsupported}} = Editor.to_binary(editor)

      Editor.allow_invalidating_signatures!(editor)
      assert {:ok, _} = Editor.apply_redactions(editor)
    end

    # The bar sits inside the padded region but outside the default one.
    test "a refusal is not retried with other options by a write" do
      region = %Rect{x: 100.0, y: 690.0, width: 80.0, height: 30.0}

      pdf =
        RawPdf.page(
          "BT /F1 16 Tf 104 700 Td (RED) Tj 90 0 Td (SECRET) Tj ET 190 690 10 5 re f",
          "",
          "",
          []
        )

      refused = fn options ->
        editor = Editor.from_binary!(pdf)
        on_exit(fn -> Editor.close(editor) end)
        Editor.add_redaction!(editor, 0, region)
        assert {:error, %Error{reason: :unsupported}} = Editor.apply_redactions(editor, options)
        editor
      end

      for write <- [
            &Editor.to_binary/1,
            &Editor.save(&1, Path.join(System.tmp_dir!(), "refused-redaction.pdf")),
            &Editor.extract_pages(&1, [0]),
            &Editor.extract_page_ranges(&1, [0..0]),
            &Editor.merge(&1, @valid_pdf),
            &PdfElixide.Compliance.convert(&1, :pdf_a_2b)
          ] do
        assert {:error, %Error{reason: :unsupported, message: message}} =
                 write.(refused.(edge_padding: 35.0))

        assert message =~ "apply_redactions failed"
      end
    end

    test "leaves metadata, scripts and attachments alone" do
      editor = Editor.open!(@sanitize_pdf)
      on_exit(fn -> Editor.close(editor) end)
      before = {Editor.metadata!(editor), Editor.embedded_files!(editor)}

      Editor.apply_redactions!(editor)
      written = Editor.to_binary!(editor, compress: false)
      doc = Document.from_binary!(written)

      assert Document.metadata!(doc).title == elem(before, 0).title
      assert Enum.map(Document.embedded_files!(doc), & &1.name) == ["note.txt"]
      assert written =~ "app.alert"
      assert {Editor.metadata!(editor), Editor.embedded_files!(editor)} == before
    end

    test "removes hidden layers from a redacted page unless told not to" do
      corner = %Rect{x: 1.0, y: 1.0, width: 2.0, height: 2.0}

      written = fn opts ->
        editor = Editor.open!(@render_layers_pdf)
        on_exit(fn -> Editor.close(editor) end)
        editor |> Editor.add_redaction!(0, corner) |> Editor.apply_redactions!(opts)
        Editor.to_binary!(editor, compress: false)
      end

      assert written.([]) =~ "(Shown)"
      refute written.([]) =~ "(Hidden)"
      assert written.(strip_hidden_layers: false) =~ "(Hidden)"
    end

    # The write gives a filled field an appearance and drops its widget at once.
    test "leaves no trace of a value filled in on the same editor" do
      page = %Rect{x: 0.0, y: 0.0, width: 612.0, height: 792.0}

      filled = fn ->
        editor = Editor.open!(@flatten_pdf)
        on_exit(fn -> Editor.close(editor) end)
        Form.put_value!(editor, "full_name", "FilledValue")
      end

      assert inflated(Editor.to_binary!(filled.())) =~ "FilledValue"

      redacted = fn -> Editor.add_redaction!(filled.(), 0, page) end
      applied = redacted.()
      Editor.apply_redactions!(applied)

      for bytes <- [
            Editor.to_binary!(redacted.()),
            Editor.to_binary!(applied),
            Editor.extract_pages!(redacted.(), [0, 1]),
            redacted.() |> Editor.merge!(@fonts_pdf) |> Editor.to_binary!(garbage_collect: false)
          ] do
        refute inflated(bytes) =~ "FilledValue"
      end
    end

    test "leaves no trace of a filled value once a signature may go" do
      pdf =
        RawPdf.page(
          "",
          "/AcroForm << /Fields [5 0 R 6 0 R] /DA (/Helv 12 Tf 0 g) " <>
            "/DR << /Font << /Helv 8 0 R >> >> >>",
          "/Annots [5 0 R]",
          [
            "<< /T (a) /FT /Tx /DA (/Helv 12 Tf 0 g) /Type /Annot /Subtype /Widget " <>
              "/P 3 0 R /Rect [85 685 250 715] >>",
            "<< /T (sig) /FT /Sig /V 7 0 R >>",
            "<< /Type /Sig /ByteRange [0 10 20 10] /Contents <00> >>",
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"
          ]
        )

      editor = Editor.from_binary!(pdf)
      on_exit(fn -> Editor.close(editor) end)
      editor |> Editor.allow_invalidating_signatures!() |> Form.put_value!("a", "FilledValue")
      assert inflated(Editor.to_binary!(editor)) =~ "FilledValue"

      Editor.add_redaction!(editor, 0, %Rect{x: 70.0, y: 670.0, width: 260.0, height: 80.0})
      refute inflated(Editor.to_binary!(editor)) =~ "FilledValue"
    end

    test "does nothing to a document with no redactions" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert Editor.apply_redactions!(editor) == %PdfElixide.RedactionReport{
               regions: 0,
               glyphs_removed: 0,
               bytes_removed: 0
             }

      assert page_text(editor, 0) == "Page One"
    end

    test "leaves the cleared area blank with draw_default_overlay: false" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.add_redaction!(editor, 1, @redact_rect)
      Editor.apply_redactions!(editor, draw_default_overlay: false)

      doc = written(editor)
      assert Document.rects!(doc, 1) == []
      Document.close(doc)
    end

    test "draws :default_fill over a region that declares no color" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.add_redaction!(editor, 1, @redact_rect)
      Editor.apply_redactions!(editor, default_fill: @red)

      doc = written(editor)
      assert doc |> Document.rects!(1) |> Enum.map(& &1.fill_color) == [@red]
      Document.close(doc)
    end

    test "returns {:error, :unsupported} for a font whose glyphs cannot be measured" do
      editor = Editor.open!(@redact_unknown_font_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.mark_redactions!(editor, 0)

      # The message is not pinned: it does not tell an undefined font from a
      # composite one.
      assert {:error, %Error{reason: :unsupported}} = Editor.apply_redactions(editor)
      assert {:error, %Error{reason: :unsupported}} = Editor.to_binary(editor)
    end

    test "raises for a negative :edge_padding" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise ArgumentError, ~r/:edge_padding/, fn ->
        Editor.apply_redactions(editor, edge_padding: -1.0)
      end

      assert_raise ArgumentError, ~r/:edge_padding, expected .* 32-bit float/, fn ->
        Editor.apply_redactions(editor, edge_padding: 1.0e39)
      end
    end

    test "raises for a :default_fill component outside 0.0..1.0" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise ArgumentError, ~r/:default_fill/, fn ->
        Editor.apply_redactions(editor,
          default_fill: %PdfElixide.Color.RGB{r: 2.0, g: 0.0, b: 0.0}
        )
      end
    end

    test "raises for an unknown option" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise ArgumentError, fn -> Editor.apply_redactions(editor, scrub: true) end
    end

    test "returns {:error, :closed} for a closed editor" do
      editor = Editor.open!(@redact_pdf)
      Editor.close(editor)

      assert {:error, %Error{reason: :closed}} = Editor.apply_redactions(editor)
    end

    test "refuses a second pass rather than rebuild the pages from the source" do
      editor = Editor.open!(@redact_actualtext_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.mark_redactions!(editor, 0)
      assert %{glyphs_removed: removed} = Editor.apply_redactions!(editor, edge_padding: 150.0)
      assert removed > 0

      # The padding was wide enough to take `Kept` too. A second pass rebuilds
      # the page from the unredacted source, so a narrower one would hand it back.
      assert :binary.match(Editor.to_binary!(editor), "Kept") == :nomatch

      assert {:error, %Error{reason: :unsupported}} = Editor.apply_redactions(editor)
      assert :binary.match(Editor.to_binary!(editor), "Kept") == :nomatch
    end

    test "refuses a second pass after a sanitize, which is not itself a pass" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.sanitize!(editor)
      Editor.mark_redactions!(editor, 0)

      assert %{glyphs_removed: removed} = Editor.apply_redactions!(editor)
      assert removed > 0
      assert {:error, %Error{reason: :unsupported}} = Editor.apply_redactions(editor)
    end

    test "removes the /ActualText of the glyphs it removed" do
      editor = Editor.open!(@redact_actualtext_pdf)
      on_exit(fn -> Editor.close(editor) end)
      source = File.read!(@redact_actualtext_pdf)
      assert source =~ "PRIVATE SECRET"

      Editor.mark_redactions!(editor, 0)
      assert %{glyphs_removed: removed} = Editor.apply_redactions!(editor)
      assert removed > 0

      written = Editor.to_binary!(editor, compress: false)
      refute written =~ "Shown"
      refute written =~ "PRIVATE SECRET"
    end

    test "a failed pass over pages nobody marked blocks every later write" do
      editor = Editor.open!(@redact_partial_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :unsupported}} = Editor.apply_redactions(editor)
      assert {:error, %Error{reason: :unsupported}} = Editor.to_binary(editor)
      assert {:error, %Error{reason: :unsupported}} = Editor.to_binary(editor, incremental: true)
    end

    test "a failed pass blocks every later write" do
      editor = Editor.open!(@redact_partial_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.mark_redactions!(editor)

      assert {:error, %Error{reason: :unsupported}} = Editor.apply_redactions(editor)
      assert {:error, %Error{reason: :unsupported}} = Editor.to_binary(editor)
      assert {:error, %Error{reason: :unsupported}} = Editor.to_binary(editor, incremental: true)
    end
  end

  describe "types stored as separate objects" do
    defp redactable(subtype) do
      RawPdf.page(
        "BT /F1 16 Tf 110 705 Td (SECRETBODY) Tj ET",
        "/AcroForm << /Fields [5 0 R] >>",
        "/Annots [6 0 R]",
        [
          "<< /T (a) /FT /Tx /V (PRIVATE) /Kids [6 0 R] >>",
          "<< /Type /Annot /Subtype #{subtype} /Parent 5 0 R /P 3 0 R " <>
            "/Rect [85 685 250 745] >>",
          "/Widget"
        ]
      )
    end

    @over_field %Rect{x: 70.0, y: 670.0, width: 260.0, height: 80.0}

    test "a redaction refuses a page with such a form field, on every path" do
      paths = [
        &Editor.apply_redactions/1,
        &Editor.to_binary/1,
        &Editor.extract_pages(&1, [0]),
        &Editor.merge(&1, @fonts_pdf),
        &PdfElixide.Compliance.convert(&1, :pdf_a_2b)
      ]

      for path <- paths do
        editor = Editor.from_binary!(redactable("7 0 R"))
        on_exit(fn -> Editor.close(editor) end)
        Editor.add_redaction!(editor, 0, @over_field)

        assert {:error, %Error{reason: :unsupported, message: message}} = path.(editor)
        assert message =~ "stored as a separate object, so"
      end

      # Nothing to redact, nothing to refuse.
      editor = Editor.from_binary!(redactable("7 0 R"))
      on_exit(fn -> Editor.close(editor) end)
      assert {:ok, _} = Editor.to_binary(editor)
      Editor.mark_redactions!(editor)
      assert {:ok, _} = Editor.to_binary(editor)

      editor = Editor.from_binary!(redactable("/Widget"))
      on_exit(fn -> Editor.close(editor) end)
      Editor.add_redaction!(editor, 0, @over_field)
      refute Editor.to_binary!(editor, compress: false) =~ "PRIVATE"
    end

    test "a redaction refuses a mark it would pass over" do
      source = fn subtype ->
        RawPdf.page(
          "BT /F1 16 Tf 110 705 Td (SECRETBODY) Tj ET",
          "",
          "/Annots [5 0 R]",
          ["<< /Type /Annot /Subtype #{subtype} /Rect [85 685 250 745] >>", "/Redact"]
        )
      end

      editor = Editor.from_binary!(source.("6 0 R"))
      on_exit(fn -> Editor.close(editor) end)
      assert {:error, %Error{reason: :unsupported}} = Editor.apply_redactions(editor)

      editor = Editor.from_binary!(source.("/Redact"))
      on_exit(fn -> Editor.close(editor) end)
      assert Editor.apply_redactions!(editor).glyphs_removed > 0
    end

    test "a sanitization refuses an attachment annotation it would pass over" do
      source = fn subtype ->
        RawPdf.page("", "", "/Annots [5 0 R]", [
          "<< /Type /Annot /Subtype #{subtype} /Rect [10 10 30 30] /Contents (COMMENT) " <>
            "/FS 6 0 R >>",
          "<< /Type /Filespec /F (secret.txt) /EF << /F 7 0 R >> >>",
          RawPdf.stream("data", "/Type /EmbeddedFile"),
          "/FileAttachment"
        ])
      end

      editor = Editor.from_binary!(source.("8 0 R"))
      on_exit(fn -> Editor.close(editor) end)
      assert {:error, %Error{reason: :unsupported}} = Editor.sanitize(editor)
      refute Editor.modified?(editor)
      assert {:ok, _} = Editor.sanitize(editor, remove_embedded_files: false)

      editor = Editor.from_binary!(source.("/FileAttachment"))
      on_exit(fn -> Editor.close(editor) end)
      Editor.sanitize!(editor)
      refute Editor.to_binary!(editor, compress: false) =~ "COMMENT"
    end

    test "a sanitization refuses an action in a field stored inside another object" do
      action = "/AA << /K << /S /JavaScript /JS (SECRETSCRIPT) >> >>"
      inline = &"/AcroForm << /Fields [<< /FT /Tx /T (a) #{&1} >>] >>"

      for {catalog, extra} <- [
            {inline.(action), []},
            {inline.("/Kids [5 0 R]"), ["<< /T (b) #{action} >>"]}
          ] do
        editor = Editor.from_binary!(RawPdf.page("", catalog, "", extra))
        on_exit(fn -> Editor.close(editor) end)

        assert {:error, %Error{reason: :unsupported}} = Editor.sanitize(editor)
        refute Editor.modified?(editor)
        assert {:ok, _} = Editor.sanitize(editor, remove_javascript: false)
      end

      editor = Editor.from_binary!(RawPdf.page("", inline.(""), "", []))
      on_exit(fn -> Editor.close(editor) end)
      assert {:ok, _} = Editor.sanitize(editor)

      referenced = "/AcroForm << /Fields [5 0 R] >>"
      field = "<< /FT /Tx /T (a) #{action} >>"
      editor = Editor.from_binary!(RawPdf.page("", referenced, "", [field]))
      on_exit(fn -> Editor.close(editor) end)
      Editor.sanitize!(editor)
      refute Editor.to_binary!(editor, compress: false) =~ "SECRETSCRIPT"
    end

    test "a value filled in and redacted is not written once every page is gone" do
      editor = Editor.from_binary!(redactable("/Widget"))
      on_exit(fn -> Editor.close(editor) end)

      editor
      |> Form.put_value!("a", "FRESH")
      |> Editor.add_redaction!(0, @over_field)
      |> Editor.apply_redactions!()

      Editor.delete_page!(editor, 0)
      assert {:error, %Error{reason: :unsupported, message: message}} = Editor.to_binary(editor)
      assert message =~ "deleted every page, and"

      # Without a filled value there is nothing to leave behind.
      editor = Editor.from_binary!(redactable("/Widget"))
      on_exit(fn -> Editor.close(editor) end)
      Editor.add_redaction!(editor, 0, @over_field)
      Editor.apply_redactions!(editor)
      Editor.delete_page!(editor, 0)
      refute Editor.to_binary!(editor, compress: false) =~ "PRIVATE"
    end
  end

  describe "sanitize/1,2" do
    test "strips metadata, JavaScript and embedded files" do
      editor = Editor.open!(@sanitize_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert [%EmbeddedFile{name: "note.txt"}] = Editor.embedded_files!(editor)

      assert %PdfElixide.SanitizeReport{roots_removed: roots, bytes_removed: bytes} =
               Editor.sanitize!(editor)

      assert roots > 0
      assert bytes > 0

      written = Editor.to_binary!(editor)
      assert :binary.match(written, "Sanitize me") == :nomatch
      assert :binary.match(written, "app.alert") == :nomatch
      assert :binary.match(written, "note.txt") == :nomatch

      doc = Document.from_binary!(written)
      assert %{title: nil, author: nil} = Document.metadata!(doc)
      assert Document.embedded_files!(doc) == []
      Document.close(doc)
    end

    test "reports the scrub through metadata/1" do
      editor = Editor.open!(@sanitize_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert %{title: "Sanitize me"} = Editor.metadata!(editor)
      Editor.sanitize!(editor)
      assert %{title: nil, author: nil} = Editor.metadata!(editor)
    end

    test "keeps the /Info dictionary with scrub_metadata: false" do
      editor = Editor.open!(@sanitize_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.sanitize!(editor, scrub_metadata: false)

      assert %{title: "Sanitize me"} = Editor.metadata!(editor)
      assert :binary.match(Editor.to_binary!(editor), "Sanitize me") != :nomatch
    end

    # `:roots_removed` counts catalog entries only, and `metadata_encodings.pdf`
    # has an /Info and none of them, so a real scrub reports zero here.
    test "reports no roots for a document whose only secret is its /Info" do
      editor = Editor.open!(@metadata_encodings_pdf)
      on_exit(fn -> Editor.close(editor) end)

      refute Editor.metadata!(editor).title == nil

      assert %PdfElixide.SanitizeReport{roots_removed: 0, bytes_removed: bytes} =
               Editor.sanitize!(editor)

      assert bytes > 0
      assert %{title: nil, author: nil} = Editor.metadata!(editor)
      assert %{title: nil} = editor |> written() |> Document.metadata!()
    end

    test "refuses a document whose /Info holds an indirect value" do
      editor = Editor.open!(@sanitize_indirect_info_pdf)
      on_exit(fn -> Editor.close(editor) end)

      # The fixture's /Title is an indirect object.
      assert %{title: "INDIRECT SECRET"} = Editor.metadata!(editor)

      assert {:error, %Error{reason: :unsupported}} = Editor.sanitize(editor)

      # Nothing changed: the refusal is before the call.
      assert %{title: "INDIRECT SECRET"} = Editor.metadata!(editor)
      assert :binary.match(Editor.to_binary!(editor), "INDIRECT SECRET") != :nomatch
    end

    test "sanitizes a document with an indirect /Info when not scrubbing metadata" do
      editor = Editor.open!(@sanitize_indirect_info_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert %PdfElixide.SanitizeReport{} = Editor.sanitize!(editor, scrub_metadata: false)
      assert %{title: "INDIRECT SECRET"} = Editor.metadata!(editor)
    end

    test "removes no page content" do
      editor = Editor.open!(@sanitize_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.sanitize!(editor)

      assert page_text(editor, 0) == "Body"
    end

    # `sanitize.pdf` already has a `/Names`, and `embed_file/3` refuses to
    # rebuild one; `sample.pdf` has none, so the attachment is queueable.
    test "discards an attachment queued but not yet written" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.embed_file!(editor, "secret.txt", "PRIVATE ATTACHMENT")
      Editor.sanitize!(editor)

      assert Editor.embedded_files!(editor) == []

      bytes = Editor.to_binary!(editor)
      assert :binary.match(bytes, "secret.txt") == :nomatch
      assert :binary.match(bytes, "PRIVATE ATTACHMENT") == :nomatch
    end

    test "stops listing the source's attachments once they are removed" do
      editor = Editor.open!(@sanitize_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert [%EmbeddedFile{name: "note.txt"}] = Editor.embedded_files!(editor)
      Editor.sanitize!(editor)

      assert Editor.embedded_files!(editor) == []
    end

    test "keeps listing the source's attachments with remove_embedded_files: false" do
      editor = Editor.open!(@sanitize_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.sanitize!(editor, remove_embedded_files: false)

      assert [%EmbeddedFile{name: "note.txt"}] = Editor.embedded_files!(editor)
    end

    test "keeps a queued attachment when not asked to remove embedded files" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.embed_file!(editor, "secret.txt", "PRIVATE ATTACHMENT")
      Editor.sanitize!(editor, remove_embedded_files: false)

      assert [%EmbeddedFile{name: "secret.txt"}] = Editor.embedded_files!(editor)
      assert :binary.match(Editor.to_binary!(editor), "PRIVATE ATTACHMENT") != :nomatch
    end

    test "raises for an option sanitizing does not read" do
      editor = Editor.open!(@sanitize_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise ArgumentError, fn -> Editor.sanitize(editor, edge_padding: 1.0) end
    end
  end

  describe "a pending edit and an incremental save" do
    setup %{tmp_dir: tmp_dir} do
      {:ok, path: Path.join(tmp_dir, "incremental.pdf")}
    end

    defp refuses(editor, path) do
      assert {:error, %Error{reason: :unsupported, message: message}} =
               Editor.save(editor, path, incremental: true)

      refute File.exists?(path)
      message
    end

    @tag :tmp_dir
    test "refuses a page deletion", %{path: path} do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.delete_page!(editor, 1)

      assert refuses(editor, path) =~ "removed or reordered pages"
    end

    @tag :tmp_dir
    test "refuses keeping only some pages", %{path: path} do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.keep_pages!(editor, [2, 0])

      assert refuses(editor, path) =~ "removed or reordered pages"
    end

    @tag :tmp_dir
    test "refuses a page move", %{path: path} do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.move_page!(editor, 0, 2)

      assert refuses(editor, path) =~ "removed or reordered pages"
    end

    @tag :tmp_dir
    test "allows a move that was undone", %{path: path} do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor |> Editor.move_page!(0, 2) |> Editor.move_page!(2, 0)

      assert {:ok, ^editor} = Editor.save(editor, path, incremental: true)
    end

    # Deleting the last page leaves survivors' source and output indices equal.
    @tag :tmp_dir
    test "refuses the deletion of the last page", %{path: path} do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.delete_page!(editor, 2)

      assert refuses(editor, path) =~ "removed or reordered pages"
    end

    @tag :tmp_dir
    test "refuses a page rotation", %{path: path} do
      editor = Editor.open!(@rotation_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.set_rotation!(editor, 0, 90)

      assert refuses(editor, path) =~ "page rotation"
    end

    @tag :tmp_dir
    test "refuses a media box", %{path: path} do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.set_media_box!(editor, 0, %Rect{x: 0.0, y: 0.0, width: 100.0, height: 50.0})

      assert refuses(editor, path) =~ "box changes"
    end

    @tag :tmp_dir
    test "refuses a crop box", %{path: path} do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.crop_margins!(editor, left: 36.0, right: 36.0, top: 36.0, bottom: 36.0)

      assert refuses(editor, path) =~ "box changes"
    end

    @tag :tmp_dir
    test "refuses an erased region, and clearing it lifts the refusal", %{path: path} do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.erase_region!(editor, 0, %Rect{x: 0.0, y: 0.0, width: 100.0, height: 50.0})
      assert refuses(editor, path) =~ "whiteout regions"

      Editor.clear_erase_regions!(editor, 0)
      assert {:ok, ^editor} = Editor.save(editor, path, incremental: true)
    end

    @tag :tmp_dir
    test "clearing one page's regions leaves another page's refusal", %{path: path} do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      region = %Rect{x: 0.0, y: 0.0, width: 100.0, height: 50.0}
      editor |> Editor.erase_region!(0, region) |> Editor.erase_region!(1, region)

      Editor.clear_erase_regions!(editor, 1)

      assert refuses(editor, path) =~ "whiteout regions"
    end

    @tag :tmp_dir
    test "refuses a redaction mark, and unmarking lifts the refusal", %{path: path} do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.mark_redactions!(editor, 0)
      assert refuses(editor, path) =~ "redactions"

      Editor.unmark_redactions!(editor, 0)
      assert {:ok, ^editor} = Editor.save(editor, path, incremental: true)
    end

    # Page 1 has no /Redact annotation; marking it still counts.
    @tag :tmp_dir
    test "unmarking one page leaves another page's refusal", %{path: path} do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor |> Editor.mark_redactions!(0) |> Editor.mark_redactions!(1)
      Editor.unmark_redactions!(editor, 1)

      assert refuses(editor, path) =~ "redactions"
    end

    @tag :tmp_dir
    test "refuses a queued redaction region, and unmarking does not lift it", %{path: path} do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.add_redaction!(editor, 0, %Rect{x: 0.0, y: 0.0, width: 100.0, height: 50.0})

      assert refuses(editor, path) =~ "redactions"

      assert {:error, %Error{reason: :unsupported}} = Editor.unmark_redactions(editor, 0)
      assert refuses(editor, path) =~ "redactions"
    end

    @tag :tmp_dir
    test "refuses an annotation flatten mark", %{path: path} do
      editor = Editor.open!(@flatten_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.flatten_annotations!(editor)

      assert refuses(editor, path) =~ "flattening"
    end

    @tag :tmp_dir
    test "refuses a form flatten mark", %{path: path} do
      editor = Editor.open!(@flatten_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Form.flatten!(editor)

      assert refuses(editor, path) =~ "removing the form"
    end

    @tag :tmp_dir
    test "refuses a per-page annotation flatten mark", %{path: path} do
      editor = Editor.open!(@flatten_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.flatten_annotations!(editor, 0)

      assert refuses(editor, path) =~ "flattening"
    end

    @tag :tmp_dir
    test "refuses a per-page form flatten mark", %{path: path} do
      editor = Editor.open!(@flatten_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Form.flatten!(editor, 0)

      assert refuses(editor, path) =~ "flattening"
    end

    @tag :tmp_dir
    test "refuses a whole-document redaction mark", %{path: path} do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.mark_redactions!(editor)

      assert refuses(editor, path) =~ "redactions"
    end

    # With no pages to mark, only the AcroForm flag records this flatten.
    @tag :tmp_dir
    test "refuses a form flatten that marked no page", %{path: path} do
      editor = Editor.open!(@no_pages_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Form.flatten!(editor)

      assert refuses(editor, path) =~ "removing the form"
    end

    @tag :tmp_dir
    test "refuses a pending attachment", %{path: path} do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.embed_file!(editor, "data.csv", "a,b\n")

      assert refuses(editor, path) =~ "embedded files"
    end

    @tag :tmp_dir
    test "names every pending category at once", %{path: path} do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor
      |> Editor.delete_page!(1)
      |> Editor.rotate_all_by!(90)
      |> Editor.embed_file!("data.csv", "a,b\n")

      message = refuses(editor, path)

      assert message =~ "removed or reordered pages"
      assert message =~ "page rotation"
      assert message =~ "embedded files"
    end

    @tag :tmp_dir
    test "a full rewrite in between does not lift the refusal", %{path: path, tmp_dir: tmp_dir} do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.delete_page!(editor, 1)
      Editor.save!(editor, Path.join(tmp_dir, "full.pdf"))

      assert refuses(editor, path) =~ "removed or reordered pages"
    end

    @tag :tmp_dir
    test "a full rewrite does not lift it for an attachment either", %{
      path: path,
      tmp_dir: tmp_dir
    } do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.embed_file!(editor, "data.csv", "a,b\n")
      Editor.save!(editor, Path.join(tmp_dir, "full.pdf"))

      assert refuses(editor, path) =~ "embedded files"
    end

    @tag :tmp_dir
    test "to_binary/2 refuses it too" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.delete_page!(editor, 1)

      assert {:error, %Error{reason: :unsupported, message: message}} =
               Editor.to_binary(editor, incremental: true)

      assert message =~ "removed or reordered pages"
    end

    @tag :tmp_dir
    test "an untouched editor still saves incrementally", %{path: path} do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:ok, ^editor} = Editor.save(editor, path, incremental: true)
    end

    @tag :tmp_dir
    test "a form field fill still saves incrementally", %{path: path} do
      editor = Editor.open!(@form_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Form.put_value!(editor, "full_name", "Ada")

      assert {:ok, ^editor} = Editor.save(editor, path, incremental: true)

      doc = Document.open!(path)
      on_exit(fn -> Document.close(doc) end)

      assert %{value: "Ada"} = doc |> Form.fields!() |> Enum.find(&(&1.name == "full_name"))
    end

    @tag :tmp_dir
    test "a binary-sourced editor saves incrementally too", %{path: path} do
      source = File.read!(@form_pdf)
      editor = Editor.from_binary!(source)
      on_exit(fn -> Editor.close(editor) end)

      Form.put_value!(editor, "full_name", "Ada")
      Editor.save!(editor, path, incremental: true)

      assert String.starts_with?(File.read!(path), source)
      assert "Ada" == path |> Document.open!() |> Form.value!("full_name")
    end

    @tag :tmp_dir
    test "a refused save leaves the modified flag where it was", %{path: path} do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.delete_page!(editor, 1)
      before = Editor.modified?(editor)

      refuses(editor, path)

      assert Editor.modified?(editor) == before
    end

    @tag :tmp_dir
    test "a metadata edit still saves incrementally", %{path: path} do
      editor = Editor.open!(@metadata_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.set_title!(editor, "Updated")

      assert {:ok, ^editor} = Editor.save(editor, path, incremental: true)

      doc = Document.open!(path)
      on_exit(fn -> Document.close(doc) end)

      assert %Document.Metadata{title: "Updated"} = Document.metadata!(doc)
    end
  end

  describe "a destructive pass and an incremental save" do
    @tag :tmp_dir
    test "refuses the save rather than write the unredacted original", %{tmp_dir: tmp_dir} do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.mark_redactions!(editor, 0)
      Editor.apply_redactions!(editor)

      path = Path.join(tmp_dir, "incremental.pdf")

      assert {:error, %Error{reason: :unsupported, message: message}} =
               Editor.save(editor, path, incremental: true)

      assert message =~ "incremental"
      refute File.exists?(path)

      # The control: a full rewrite does carry the removal.
      full = Path.join(tmp_dir, "full.pdf")
      Editor.save!(editor, full)
      assert :binary.match(File.read!(full), "Secret") == :nomatch
    end

    @tag :tmp_dir
    test "refuses it after a sanitization too", %{tmp_dir: tmp_dir} do
      editor = Editor.open!(@sanitize_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.sanitize!(editor)

      assert {:error, %Error{reason: :unsupported}} =
               Editor.save(editor, Path.join(tmp_dir, "incremental.pdf"), incremental: true)
    end

    @tag :tmp_dir
    test "refuses it after a pass that failed partway", %{tmp_dir: tmp_dir} do
      editor = Editor.open!(@redact_partial_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.mark_redactions!(editor)
      assert {:error, %Error{reason: :unsupported}} = Editor.apply_redactions(editor)

      # The refusal has to survive the failure: page 0 was rewritten before
      # page 1 errored, so an incremental save would write the original back.
      assert {:error, %Error{reason: :unsupported, message: message}} =
               Editor.save(editor, Path.join(tmp_dir, "incremental.pdf"), incremental: true)

      assert message =~ "incremental"
    end
  end

  # `Q` restores the text state, so a region measured with the state the block
  # left behind would miss the glyphs it covers.
  describe "a page whose text state a q/Q restores" do
    # Only the tail of the word at the 24pt it is drawn in.
    @qq_tail %PdfElixide.Geometry.Rect{x: 145.0, y: 695.0, width: 40.0, height: 35.0}

    test "loses the letters a region covers" do
      for {page, removed, left} <- [{0, 3, "Sec"}, {1, 4, "Con"}] do
        editor = Editor.open!(@redact_qq_text_state_pdf)
        on_exit(fn -> Editor.close(editor) end)

        Editor.add_redaction!(editor, page, @qq_tail)

        assert %{glyphs_removed: ^removed} = Editor.apply_redactions!(editor)
        assert page_text(editor, page) == left
      end
    end

    # Page 2 sets the leading with a `TD` inside the block and page 3 with a `TL`.
    test "loses a word whose line a restored leading places" do
      for {page, word} <- [{2, "Ledger"}, {3, "Baseline"}] do
        editor = Editor.open!(@redact_qq_text_state_pdf)
        on_exit(fn -> Editor.close(editor) end)

        source = Document.open!(@redact_qq_text_state_pdf)
        on_exit(fn -> Document.close(source) end)
        [%{text: ^word} = shown] = Document.words!(source, page)

        Editor.add_redaction!(editor, page, shown.bbox)
        Editor.apply_redactions!(editor)

        assert page_text(editor, page) == ""
      end
    end
  end

  describe "a sanitization and a save that does not collect" do
    @tag :tmp_dir
    test "refuses the save rather than copy the scrubbed objects back out", %{tmp_dir: tmp_dir} do
      editor = Editor.open!(@sanitize_objstm_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.sanitize!(editor)
      path = Path.join(tmp_dir, "uncollected.pdf")

      assert {:error, %Error{reason: :unsupported, message: message}} =
               Editor.save(editor, path, garbage_collect: false)

      assert message =~ "garbage_collect"
      refute File.exists?(path)

      # The control: collecting is what carries the scrub, and the fixture
      # keeps its /Info inside an object stream, so this is the shape the
      # refusal protects.
      collected = Path.join(tmp_dir, "collected.pdf")
      Editor.save!(editor, collected, compress: false)
      assert :binary.match(File.read!(collected), "OBJSTMTITLE") == :nomatch
    end

    test "refuses to_binary/2 the same way" do
      editor = Editor.open!(@sanitize_objstm_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.sanitize!(editor)

      assert {:error, %Error{reason: :unsupported}} =
               Editor.to_binary(editor, garbage_collect: false)
    end

    test "allows it before one" do
      editor = Editor.open!(@sanitize_objstm_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:ok, bytes} = Editor.to_binary(editor, garbage_collect: false)
      assert byte_size(bytes) > 0
    end

    test "is refused after a redaction, applied or pending, until it is withdrawn" do
      for redact <- [
            &tap(&1, fn editor -> Editor.apply_redactions!(editor) end),
            &Editor.mark_redactions!(&1, 0),
            &Editor.add_redaction!(&1, 0, %Rect{x: 1.0, y: 1.0, width: 5.0, height: 5.0})
          ] do
        editor = Editor.open!(@redact_pdf)
        on_exit(fn -> Editor.close(editor) end)
        redact.(editor)

        assert {:error, %Error{reason: :unsupported}} =
                 Editor.to_binary(editor, garbage_collect: false)
      end

      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)
      editor |> Editor.mark_redactions!(0) |> Editor.unmark_redactions!(0)

      assert {:ok, _} = Editor.to_binary(editor, garbage_collect: false)
    end

    test "stays refused when a write came before the unmarking" do
      for write <- [&Editor.to_binary!/1, &Editor.extract_pages!(&1, [0])] do
        editor = Editor.open!(@redact_pdf)
        on_exit(fn -> Editor.close(editor) end)
        Editor.mark_redactions!(editor, 0)
        write.(editor)
        Editor.unmark_redactions!(editor, 0)

        assert {:error, %Error{reason: :unsupported}} =
                 Editor.to_binary(editor, garbage_collect: false)

        assert {:ok, _} = Editor.to_binary(editor)
      end
    end
  end

  describe "redaction and the page operations" do
    test "a mark follows its page through a move" do
      editor = Editor.open!(@redact_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor |> Editor.mark_redactions!(0) |> Editor.move_page!(0, 1)

      assert page_text(editor, 0) == "Second"
      assert page_text(editor, 1) == "Kept"
    end
  end

  describe "flatten_annotations/1" do
    test "returns the same editor and marks it modified" do
      editor = Editor.open!(@flatten_pdf)
      refute Editor.modified?(editor)

      assert {:ok, ^editor} = Editor.flatten_annotations(editor)
      assert Editor.modified?(editor)
    end

    test "draws the annotation appearances into the page and removes the drawn ones" do
      editor = Editor.open!(@flatten_pdf)

      {:ok, flattened} = editor |> Editor.flatten_annotations!() |> Editor.to_binary()
      {:ok, doc} = Document.from_binary(flattened)

      assert Document.text!(doc, 0) =~ "FLATTENED"
      # Widgets are the form's to flatten, and the square has no appearance.
      assert doc |> Document.annotations!(0) |> Enum.map(& &1.subtype) ==
               [:widget, :widget, :square]
    end

    # With no page to mark, only the bulk call can set the modified flag.
    test "marks a document with no pages modified anyway" do
      editor = Editor.open!(@no_pages_pdf)
      on_exit(fn -> Editor.close(editor) end)
      refute Editor.modified?(editor)

      assert {:ok, ^editor} = Editor.flatten_annotations(editor)
      assert Editor.modified?(editor)
    end

    test "returns {:error, :closed} for a closed editor" do
      editor = Editor.open!(@flatten_pdf)
      :ok = Editor.close(editor)

      assert {:error, %Error{reason: :closed}} = Editor.flatten_annotations(editor)
    end
  end

  describe "flatten_annotations/2" do
    test "leaves the other pages alone" do
      editor = Editor.open!(@flatten_pdf)

      {:ok, flattened} = editor |> Editor.flatten_annotations!(0) |> Editor.to_binary()
      {:ok, doc} = Document.from_binary(flattened)

      source = Document.open!(@flatten_pdf)
      on_exit(fn -> Document.close(source) end)

      assert length(Document.annotations!(doc, 0)) < length(Document.annotations!(source, 0))
      assert length(Document.annotations!(doc, 1)) == length(Document.annotations!(source, 1))
    end

    test "returns {:error, :out_of_range} for a page past the end" do
      editor = Editor.open!(@flatten_pdf)

      assert {:error, %Error{reason: :out_of_range}} = Editor.flatten_annotations(editor, 2)
    end

    test "raises for a negative page index" do
      editor = Editor.open!(@flatten_pdf)

      assert_raise FunctionClauseError, fn -> Editor.flatten_annotations(editor, -1) end
    end
  end

  describe "flatten_warnings/1" do
    test "is empty before a write, since flattening is deferred" do
      editor = Editor.open!(@flatten_pdf)
      Form.flatten!(editor)

      assert {:ok, []} = Editor.flatten_warnings(editor)
    end

    test "names the field that could not be given an appearance" do
      editor = Editor.open!(@flatten_pdf)
      {:ok, _} = editor |> Form.flatten!() |> Editor.to_binary()

      assert [warning] = Editor.flatten_warnings!(editor)
      assert warning =~ "orphan"
    end

    test "returns {:error, :closed} for a closed editor" do
      editor = Editor.open!(@flatten_pdf)
      :ok = Editor.close(editor)

      assert {:error, %Error{reason: :closed}} = Editor.flatten_warnings(editor)
    end
  end

  defp attached(editor) do
    doc = Document.from_binary!(Editor.to_binary!(editor))
    files = Document.embedded_files!(doc)
    Document.close(doc)

    files
  end

  describe "signatures stored in an unusual way" do
    defp locking(opts) do
      type = Keyword.get(opts, :type, "/Sig")
      action = Keyword.get(opts, :action, "/Include")
      perms = if opts[:certified], do: "/Perms << /DocMDP 6 0 R >>"

      certifies =
        if opts[:certified] do
          "<< /Type /SigRef /TransformMethod /DocMDP " <>
            "/TransformParams << /Type /TransformParams /P 2 /V /1.2 >> >>"
        end

      RawPdf.page("", "/AcroForm << /Fields [5 0 R 9 0 R 10 0 R] >> #{perms}", "", [
        "<< /T (sig) /FT #{type} /V 6 0 R >>",
        "<< /Type /Sig /ByteRange [0 10 20 10] /Contents <00> /Reference [#{certifies} " <>
          "<< /Type /SigRef /TransformMethod /FieldMDP /TransformParams " <>
          "<< /Type /TransformParams /Action #{action} /Fields [(second)] >> >>] >>",
        "/Sig",
        "/Include",
        "<< /T (first) /FT /Tx /V (a) >>",
        "<< /T (second) /FT /Tx /V (b) >>"
      ])
    end

    test "a field lock that cannot be read refuses every value" do
      for certified <- [true, false],
          shape <- [[type: "7 0 R"], [action: "8 0 R"], [type: "7 0 R", action: "8 0 R"]] do
        editor = Editor.from_binary!(locking([certified: certified] ++ shape))
        on_exit(fn -> Editor.close(editor) end)

        assert {:error, %Error{reason: :unsupported}} = Form.put_value(editor, "first", "x")
        assert {:error, %Error{reason: :unsupported}} = Form.put_value(editor, "second", "x")
        assert {:ok, _} = editor |> Editor.allow_invalidating_signatures!() |> fill_second()
      end
    end

    test "a field lock that can be read refuses only its own fields" do
      for certified <- [true, false] do
        editor = Editor.from_binary!(locking(certified: certified))
        on_exit(fn -> Editor.close(editor) end)

        assert {:ok, _} = Form.put_value(editor, "first", "x")
        assert {:error, %Error{reason: :unsupported}} = fill_second(editor)
      end
    end

    defp fill_second(editor), do: Form.put_value(editor, "second", "x")

    @lock_params "<< /Type /TransformParams /Action /Include /Fields [(second)] >>"

    test "a lock on the signature field itself that cannot be read refuses the value" do
      assert_second_locked("/Lock << /Type /SigFieldLock /Action 9 0 R /Fields [(second)] >>", "")
    end

    test "a lock whose method is an indirect object refuses the value" do
      assert_second_locked(
        "",
        "<< /Type /SigRef /TransformMethod 8 0 R /TransformParams #{@lock_params} >>"
      )
    end

    defp assert_second_locked(field_entries, reference) do
      pdf =
        RawPdf.page("", "/AcroForm << /Fields [5 0 R 7 0 R] >>", "", [
          "<< /T (sig) /FT /Sig /V 6 0 R #{field_entries} >>",
          "<< /Type /Sig /ByteRange [0 10 20 10] /Contents <00> /Reference [#{reference}] >>",
          "<< /T (second) /FT /Tx /V (b) >>",
          "/FieldMDP",
          "/Include"
        ])

      editor = Editor.from_binary!(pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :unsupported}} = fill_second(editor)
    end

    test "a lock held only by the document's certification refuses the value" do
      pdf =
        RawPdf.page("", "/AcroForm << /Fields [5 0 R] >> /Perms << /DocMDP 6 0 R >>", "", [
          "<< /T (second) /FT /Tx /V (b) >>",
          "<< /Type /Sig /ByteRange [0 10 20 10] /Contents <00> /Reference [" <>
            "<< /Type /SigRef /TransformMethod /DocMDP " <>
            "/TransformParams << /Type /TransformParams /P 2 /V /1.2 >> >> " <>
            "<< /Type /SigRef /TransformMethod /FieldMDP /TransformParams #{@lock_params} >>] >>"
        ])

      editor = Editor.from_binary!(pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :unsupported}} = fill_second(editor)
    end

    test "a signature stored inside its field is kept by a default save" do
      pdf =
        RawPdf.page("", "/AcroForm << /Fields [5 0 R] >>", "", [
          "<< /T (sig) /FT /Sig " <>
            "/V << /Type /Sig /ByteRange [0 10 20 10] /Contents <00> >> >>"
        ])

      editor = Editor.from_binary!(pdf)
      on_exit(fn -> Editor.close(editor) end)
      Editor.set_title!(editor, "New")

      assert editor |> Editor.to_binary!() |> String.starts_with?(pdf)
    end

    # Nested deeper than the form is read.
    defp deep_form(first, signature, deepest \\ "/FT /Tx") do
      last = 266

      chain =
        for n <- 8..last do
          kids = if n == last, do: deepest, else: "/Kids [#{n + 1} 0 R]"
          "<< /T (level#{n}) #{kids} >>"
        end

      RawPdf.page("", "/AcroForm << /Fields [5 0 R 8 0 R] >>", "", [
        first,
        signature,
        "/Sig" | chain
      ])
    end

    test "a form too deep to read keeps a signature it may hold" do
      signature = "<< /Type /Sig /ByteRange [0 10 20 10] /Contents <00> >>"
      signed = deep_form("<< /T (sig) /FT 7 0 R /V 6 0 R >>", signature)
      editor = Editor.from_binary!(signed)
      on_exit(fn -> Editor.close(editor) end)
      Editor.set_title!(editor, "New")

      assert {:error, %Error{reason: :unsupported}} = Editor.to_binary(editor)
      assert String.starts_with?(Editor.to_binary!(editor, incremental: true), signed)
      Editor.allow_invalidating_signatures!(editor)
      assert {:ok, _} = Editor.to_binary(editor)

      # One the default save sees is kept by it, and an unsigned form is written.
      plain = deep_form("<< /T (sig) /FT /Sig /V 6 0 R >>", signature)
      editor = Editor.from_binary!(plain)
      on_exit(fn -> Editor.close(editor) end)
      assert String.starts_with?(editor |> Editor.set_title!("New") |> Editor.to_binary!(), plain)

      editor = Editor.from_binary!(deep_form("<< /T (a) /FT /Tx >>", "null"))
      on_exit(fn -> Editor.close(editor) end)
      assert {:ok, _} = editor |> Editor.set_title!("New") |> Editor.to_binary()
    end

    test "a signature below the depth a form is read to is still protected" do
      signature = "<< /Type /Sig /ByteRange [0 10 20 10] /Contents <00> >>"
      pdf = deep_form("<< /T (a) /FT /Tx >>", signature, "/FT /Sig /V 6 0 R")
      editor = Editor.from_binary!(pdf)
      on_exit(fn -> Editor.close(editor) end)
      Editor.set_title!(editor, "New")

      assert {:error, %Error{reason: :unsupported}} = Editor.to_binary(editor)
      assert editor |> Editor.to_binary!(incremental: true) |> String.starts_with?(pdf)
    end
  end

  describe "a signed source" do
    @signed_pdf Path.join(@fixtures, "form_signature_cms.pdf")

    test "a filled field and a redaction that removes nothing keep the signature" do
      for step <- [
            &(&1 |> Editor.mark_redactions!(0) |> Editor.unmark_redactions!(0)),
            &tap(&1, fn editor -> Editor.apply_redactions!(editor) end)
          ] do
        editor = Editor.open!(@signed_pdf)
        on_exit(fn -> Editor.close(editor) end)

        editor |> Form.put_value!("signer_name", "Ada") |> step.()
        written = Editor.to_binary!(editor)

        doc = Document.from_binary!(written)
        assert [signature] = PdfElixide.Signature.list!(doc)
        assert PdfElixide.Signature.verify(signature, written) == {:ok, :valid}
        assert Form.value!(doc, "signer_name") == "Ada"
      end
    end

    test "a signature whose field type is an indirect object is still protected" do
      signature = "<< /Type /Sig /Filter /Adobe.PPKLite /ByteRange [0 1 3 1] /Contents <00> >>"

      pdf =
        RawPdf.page("", "/AcroForm << /Fields [5 0 R] >>", "", [
          "<< /T (signature) /FT 7 0 R /V 6 0 R >>",
          signature,
          "/Sig"
        ])

      editor = Editor.from_binary!(pdf)
      on_exit(fn -> Editor.close(editor) end)
      Editor.set_title!(editor, "New")

      assert {:error, %Error{reason: :unsupported}} = Editor.to_binary(editor)
      assert editor |> Editor.to_binary!(incremental: true) |> String.starts_with?(pdf)

      Editor.allow_invalidating_signatures!(editor)
      assert {:ok, _} = Editor.to_binary(editor)
    end

    test "a certification only the catalog names is protected, usage rights are not" do
      pdf = fn key ->
        RawPdf.page(
          "",
          "/Perms << /#{key} 5 0 R >> /OpenAction << /S /JavaScript /JS (SECRETJS) >>",
          "",
          ["<< /Type /Sig /Filter /Adobe.PPKLite /ByteRange [0 1 3 1] /Contents <00> >>"]
        )
      end

      certified = Editor.from_binary!(pdf.("DocMDP"))
      on_exit(fn -> Editor.close(certified) end)

      assert {:error, %Error{reason: :unsupported}} = Editor.merge(certified, @valid_pdf)

      assert {:error, %Error{reason: :unsupported}} =
               PdfElixide.Compliance.convert(certified, :pdf_a_2b)

      Editor.sanitize!(certified)
      assert {:error, %Error{reason: :unsupported}} = Editor.to_binary(certified)
      Editor.allow_invalidating_signatures!(certified)
      refute Editor.to_binary!(certified) =~ "SECRETJS"

      reader = Editor.from_binary!(pdf.("UR3"))
      on_exit(fn -> Editor.close(reader) end)
      Editor.sanitize!(reader)
      refute Editor.to_binary!(reader) =~ "SECRETJS"
    end

    test "a certification that forbids changes allows a merge once it may go" do
      pdf =
        RawPdf.page("", "/AcroForm << /Fields [5 0 R] >> /Perms << /DocMDP 6 0 R >>", "", [
          "<< /T (sig) /FT /Sig /V 6 0 R >>",
          "<< /Type /Sig /ByteRange [0 10 20 10] /Contents <00> /Reference [" <>
            "<< /Type /SigRef /TransformMethod /DocMDP " <>
            "/TransformParams << /Type /TransformParams /P 1 /V /1.2 >> >>] >>"
        ])

      editor = Editor.from_binary!(pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :unsupported}} = Editor.merge(editor, @fonts_pdf)
      Editor.allow_invalidating_signatures!(editor)
      assert {:ok, _} = Editor.merge(editor, @fonts_pdf)
    end

    # Same length, so the cross-reference table still holds.
    test "a signature beside an unreadable field is still protected" do
      signed = File.read!(@signed_pdf)
      pdf = String.replace(signed, "/Fields [6 0 R 7 0 R]", "/Fields[6 0 R 99 0 R]")
      assert pdf != signed

      editor = Editor.from_binary!(pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :invalid_pdf}} = PdfElixide.Signature.list(editor)
      assert {:error, %Error{reason: :unsupported}} = Editor.merge(editor, @valid_pdf)

      assert {:error, %Error{reason: :unsupported}} =
               PdfElixide.Compliance.convert(editor, :pdf_a_2b)

      Editor.allow_invalidating_signatures!(editor)
      assert {:ok, _} = Editor.merge(editor, @valid_pdf)
    end

    test "an unreadable field alone needs the same permission" do
      unsigned = File.read!(@signed_pdf)
      pdf = String.replace(unsigned, "/Fields [6 0 R 7 0 R]", "/Fields[7 0 R 99 0 R]")

      editor = Editor.from_binary!(pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :unsupported, message: message}} =
               Editor.merge(editor, @valid_pdf)

      assert message =~ "cannot all be read"
    end

    defp signed_editor do
      editor = Editor.open!(@signed_pdf)
      on_exit(fn -> Editor.close(editor) end)
      editor
    end

    defp verdict(bytes) do
      doc = Document.from_binary!(bytes)
      on_exit(fn -> Document.close(doc) end)
      [signature] = PdfElixide.Signature.list!(doc)
      PdfElixide.Signature.verify!(signature, bytes)
    end

    test "a default write appends, so the signature stays valid" do
      editor = signed_editor()
      source = File.read!(@signed_pdf)

      bytes = editor |> Form.put_value!("signer_name", "Ada") |> Editor.to_binary!()

      assert String.starts_with?(bytes, source)
      assert verdict(bytes) == :valid
      assert "Ada" == bytes |> Document.from_binary!() |> Form.value!("signer_name")
    end

    test "a change only a full rewrite can carry is refused at the write" do
      for change <- [
            &Editor.set_rotation!(&1, 0, 90),
            &Editor.embed_file!(&1, "a.txt", "a"),
            &Editor.flatten_annotations!/1,
            &(Editor.sanitize!(&1) && &1)
          ] do
        editor = change.(signed_editor())

        assert {:error, %Error{reason: :unsupported}} = Editor.to_binary(editor)

        assert {:ok, _bytes} =
                 editor |> Editor.allow_invalidating_signatures!() |> Editor.to_binary()
      end
    end

    test "a merge or a conversion is refused at the call" do
      for call <- [&Editor.merge(&1, @fonts_pdf), &PdfElixide.Compliance.convert(&1, :pdf_a_2b)] do
        editor = signed_editor()

        assert {:error, %Error{reason: :unsupported}} = call.(editor)
        assert {:ok, _} = editor |> Editor.allow_invalidating_signatures!() |> call.()
      end
    end
  end

  describe "embed_file/4" do
    test "returns the same editor and marks it modified" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)
      refute Editor.modified?(editor)

      assert {:ok, ^editor} = Editor.embed_file(editor, "data.csv", "a,b\n")
      assert Editor.modified?(editor)
    end

    test "writes the file into the saved document" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.embed_file!(editor, "data.csv", "a,b\n1,2\n",
        description: "Chart data",
        relationship: :data
      )

      assert [file] = attached(editor)
      assert file.name == "data.csv"
      assert file.data == "a,b\n1,2\n"
      assert file.description == "Chart data"
      assert file.relationship == :data
      assert file.size == 8
    end

    test "carries the file into every write, not only the first" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.embed_file!(editor, "data.csv", "a,b\n")

      assert [%{name: "data.csv"}] = attached(editor)
      assert [%{name: "data.csv"}] = attached(editor)
    end

    test "a refused incremental write leaves the modified flag alone" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.embed_file!(editor, "data.csv", "a,b\n")
      Editor.to_binary!(editor)
      refute Editor.modified?(editor)

      assert {:error, %Error{reason: :unsupported}} = Editor.to_binary(editor, incremental: true)
      refute Editor.modified?(editor)
    end

    @tag :tmp_dir
    test "survives a save to a file, garbage collection included", %{tmp_dir: tmp_dir} do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)
      path = Path.join(tmp_dir, "attached.pdf")

      editor
      |> Editor.embed_file!("notes.txt", "kept")
      |> Editor.save!(path, garbage_collect: true)

      doc = Document.open!(path)
      on_exit(fn -> Document.close(doc) end)

      assert [%{name: "notes.txt", data: "kept"}] = Document.embedded_files!(doc)
    end

    test "round-trips a name outside ASCII" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.embed_file!(editor, "résumé.txt", "body")

      assert [%{name: "résumé.txt"}] = attached(editor)
    end

    test "attaches several files in one session" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor
      |> Editor.embed_file!("a.txt", "first")
      |> Editor.embed_file!("b.txt", "second")

      assert [%{name: "a.txt", data: "first"}, %{name: "b.txt", data: "second"}] =
               attached(editor)
    end

    test "adds to the files a document already carries" do
      editor = Editor.open!(@attachments_pdf)
      on_exit(fn -> Editor.close(editor) end)
      before = Editor.embedded_files!(editor)
      assert before != []

      Editor.embed_file!(editor, "added.txt", "added")

      names = Enum.map(before, & &1.name) ++ ["added.txt"]
      assert editor |> attached() |> Enum.map(& &1.name) |> Enum.sort() == Enum.sort(names)
      assert editor |> Editor.embedded_files!() |> Enum.map(& &1.name) == names |> Enum.sort()
    end

    test "refuses a name whose stored entry it could not replace" do
      editor = Editor.open!(@attachments_pdf)
      on_exit(fn -> Editor.close(editor) end)
      before = Editor.embedded_files!(editor)

      # The fixture keys this one in UTF-16, and a write would key it otherwise.
      assert {:error, %Error{reason: :unsupported}} =
               Editor.embed_file(editor, "résumé.txt", "replaced")

      assert Editor.embedded_files!(editor) == before
      refute Editor.modified?(editor)
    end

    test "refuses a name stored for an attachment shown under another" do
      # `/F` is the shown name here; the key keeps the old one.
      pdf =
        @attachments_pdf
        |> File.read!()
        |> String.replace("[(data.csv) 9 0 R", "[(xxxx.csv) 9 0 R")

      editor = Editor.from_binary!(pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :unsupported, message: message}} =
               Editor.embed_file(editor, "xxxx.csv", "new")

      assert message =~ "data.csv"
    end

    test "refuses a document whose other attachments it would drop" do
      spec = "<< /Type /Filespec /F (old) /EF << /F 6 0 R >> >>"
      file = RawPdf.stream("DATA", "/Type /EmbeddedFile")

      for {tree, extra} <- [
            {"/Names 7 0 R", ["[(old) 5 0 R]"]},
            {"/Kids 7 0 R", ["[8 0 R]", "<< /Names [(old) 5 0 R] /Limits [(old) (old)] >>"]},
            {"/Names [7 0 R 5 0 R]", ["(old)"]}
          ] do
        catalog = "/Names << /EmbeddedFiles << #{tree} >> >>"
        editor = Editor.from_binary!(RawPdf.page("", catalog, "", [spec, file | extra]))
        on_exit(fn -> Editor.close(editor) end)

        assert [%{name: "old"}] = Editor.embedded_files!(editor)
        assert {:error, %Error{reason: :unsupported}} = Editor.embed_file(editor, "new", "NEW")
        refute Editor.modified?(editor)
      end
    end

    test "refuses to replace a file its relationship keeps in the document" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)
      Editor.embed_file!(editor, "data.txt", "old", relationship: :data)

      reopened = editor |> Editor.to_binary!() |> Editor.from_binary!()
      on_exit(fn -> Editor.close(reopened) end)

      for source <- [editor, reopened] do
        assert {:error, %Error{reason: :unsupported}} =
                 Editor.embed_file(source, "data.txt", "new")

        assert [%{data: "old"}] = Editor.embedded_files!(source)
        assert {:ok, _} = Editor.embed_file(source, "other.txt", "new", relationship: :data)
      end
    end

    test "replaces the file that already has the name" do
      editor = Editor.open!(@attachments_pdf)
      on_exit(fn -> Editor.close(editor) end)
      [%{name: name} | _] = before = Editor.embedded_files!(editor)

      Editor.embed_file!(editor, name, "replaced")

      assert length(Editor.embedded_files!(editor)) == length(before)
      assert %{data: "replaced"} = editor |> attached() |> Enum.find(&(&1.name == name))
    end

    # `attachments.pdf` above has an indirect `/Names`; this one is direct.
    test "keeps the other entries of a direct name tree" do
      editor = Editor.open!(@sanitize_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.embed_file!(editor, "added.txt", "added")
      bytes = Editor.to_binary!(editor, compress: false)

      assert bytes =~ "app.alert"

      assert bytes
             |> Document.from_binary!()
             |> Document.embedded_files!()
             |> Enum.map(& &1.name) == ["added.txt", "note.txt"]
    end

    test "attaches to a document whose name tree a sanitize emptied" do
      editor = Editor.open!(@sanitize_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.sanitize!(editor)
      assert {:ok, ^editor} = Editor.embed_file(editor, "clean.txt", "CLEAN")

      bytes = Editor.to_binary!(editor)

      assert [%EmbeddedFile{name: "clean.txt", data: "CLEAN"}] =
               bytes |> Document.from_binary!() |> Document.embedded_files!()

      # The rebuild must not resurrect what the sanitize removed: it merges into
      # the scrubbed catalog, not the source's.
      assert :binary.match(bytes, "note.txt") == :nomatch
      assert :binary.match(bytes, "app.alert") == :nomatch
    end

    test "keeps the scripts a sanitize was told to leave" do
      editor = Editor.open!(@sanitize_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.sanitize!(editor, remove_javascript: false)
      Editor.embed_file!(editor, "clean.txt", "CLEAN")
      bytes = Editor.to_binary!(editor, compress: false)

      assert bytes =~ "app.alert"

      assert [%{name: "clean.txt"}] =
               bytes |> Document.from_binary!() |> Document.embedded_files!()
    end

    test "raises for a name that is empty or not a string" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise FunctionClauseError, fn -> Editor.embed_file(editor, "", "x") end
      assert_raise FunctionClauseError, fn -> Editor.embed_file(editor, untyped(:name), "x") end
      assert_raise ArgumentError, fn -> Editor.embed_file(editor, <<0xFF>>, "x") end
    end

    test "raises for an invalid option value" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert_raise ArgumentError, ~r/:relationship/, fn ->
        Editor.embed_file(editor, "a.txt", "x", relationship: :attachment)
      end

      assert_raise ArgumentError, ~r/:description/, fn ->
        Editor.embed_file(editor, "a.txt", "x", description: 1)
      end
    end

    test "returns {:error, :closed} for a closed editor" do
      editor = Editor.open!(@valid_pdf)
      :ok = Editor.close(editor)

      assert {:error, %Error{reason: :closed}} = Editor.embed_file(editor, "a.txt", "x")
    end
  end

  describe "embedded_files/1" do
    test "reports an attachment before it is written" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:ok, []} = Editor.embedded_files(editor)

      Editor.embed_file!(editor, "pending.txt", "body", description: "Note", relationship: :data)

      assert [
               %EmbeddedFile{
                 name: "pending.txt",
                 data: "body",
                 description: "Note",
                 relationship: :data,
                 size: nil,
                 checksum: nil,
                 creation_date: nil,
                 modification_date: nil
               }
             ] = Editor.embedded_files!(editor)

      Editor.to_binary!(editor)

      assert [%EmbeddedFile{size: nil, checksum: nil, creation_date: nil, modification_date: nil}] =
               Editor.embedded_files!(editor)
    end

    test "reports a pending attachment where a write will place it" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor
      |> Editor.embed_file!("z.txt", "last")
      |> Editor.embed_file!("a.txt", "first")

      assert ["a.txt", "z.txt"] = editor |> Editor.embedded_files!() |> Enum.map(& &1.name)
      assert ["a.txt", "z.txt"] = editor |> attached() |> Enum.map(& &1.name)
    end

    # The stored key of `résumé.txt` is UTF-16, which sorts after any ASCII name.
    test "places a pending attachment among the source's as a write does" do
      editor = Editor.open!(@attachments_pdf)
      on_exit(fn -> Editor.close(editor) end)

      editor
      |> Editor.embed_file!("z.txt", "last")
      |> Editor.embed_file!("notes.txt", "replaced")

      listed = editor |> Editor.embedded_files!() |> Enum.map(&{&1.name, &1.data})

      assert ["data.csv", "notes.txt", "z.txt", "résumé.txt"] = Enum.map(listed, &elem(&1, 0))
      assert listed == editor |> attached() |> Enum.map(&{&1.name, &1.data})
    end

    # Spelled byte by byte, `þÿNN` is the UTF-16 key of `乎`.
    test "refuses a pending attachment whose stored name another one holds" do
      for {first, second} <- [{"乎", "þÿNN"}, {"þÿNN", "乎"}] do
        editor = Editor.open!(@valid_pdf)
        on_exit(fn -> Editor.close(editor) end)
        Editor.embed_file!(editor, first, "first")

        assert {:error, %Error{reason: :unsupported}} =
                 Editor.embed_file(editor, second, "second")

        Editor.embed_file!(editor, first, "again")
        assert [%{name: ^first, data: "again"}] = attached(editor)
      end
    end

    test "reports what the edited document already carried" do
      editor = Editor.open!(@attachments_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert ["data.csv", "notes.txt", "résumé.txt"] =
               editor |> Editor.embedded_files!() |> Enum.map(& &1.name)
    end

    test "refuses a name tree whose /Kids loops back" do
      editor = Editor.open!(@attachments_cyclic_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:error, %Error{reason: :invalid_pdf}} = Editor.embedded_files(editor)
    end

    test "returns {:error, :closed} for a closed editor" do
      editor = Editor.open!(@attachments_pdf)
      :ok = Editor.close(editor)

      assert {:error, %Error{reason: :closed}} = Editor.embedded_files(editor)
    end
  end

  describe "metadata/1" do
    test "reads the source's /Info before any edit" do
      editor = Editor.open!(@metadata_pdf)
      on_exit(fn -> Editor.close(editor) end)
      doc = Document.open!(@metadata_pdf)
      on_exit(fn -> Document.close(doc) end)

      assert {:ok, %Document.Metadata{trapped: "True"} = metadata} = Editor.metadata(editor)
      assert metadata == Document.metadata!(doc)
    end

    test "reflects a pending setter and keeps the source's /Trapped" do
      editor = Editor.open!(@metadata_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.set_title!(editor, "Pending")

      assert %Document.Metadata{title: "Pending", author: "Jane Doe", trapped: "True"} =
               Editor.metadata!(editor)
    end

    test "returns {:error, :closed} for a closed editor" do
      editor = Editor.open!(@metadata_pdf)
      :ok = Editor.close(editor)

      assert {:error, %Error{reason: :closed}} = Editor.metadata(editor)
      assert_raise Error, fn -> Editor.metadata!(editor) end
    end
  end

  describe "the text setters" do
    for field <- ~w(title author subject keywords creator producer)a do
      @field field

      test "set_#{field}/2 returns the same editor and marks it modified" do
        editor = Editor.open!(@valid_pdf)
        on_exit(fn -> Editor.close(editor) end)

        refute Editor.modified?(editor)
        assert {:ok, ^editor} = set_info(editor, @field, "value")
        assert Editor.modified?(editor)
        assert Map.fetch!(Editor.metadata!(editor), @field) == "value"
      end

      test "set_#{field}!/2 writes non-ASCII text that reads back unchanged" do
        editor = Editor.open!(@valid_pdf)
        on_exit(fn -> Editor.close(editor) end)

        bytes = editor |> set_info!(@field, "Título 🙂") |> Editor.to_binary!()

        assert bytes =~ "FEFF005400ED"
        assert Map.fetch!(saved_metadata(bytes), @field) == "Título 🙂"
      end

      test "set_#{field}/2 raises ArgumentError naming the key for a non-string" do
        editor = Editor.open!(@valid_pdf)
        on_exit(fn -> Editor.close(editor) end)

        assert_raise ArgumentError, ~r/:#{@field}/, fn -> set_info(editor, @field, 42) end
        assert_raise ArgumentError, ~r/:#{@field}/, fn -> set_info(editor, @field, <<0xFF>>) end
      end

      test "set_#{field}!/2 raises for a closed editor" do
        editor = Editor.open!(@valid_pdf)
        :ok = Editor.close(editor)

        assert {:error, %Error{reason: :closed}} = set_info(editor, @field, "value")
        assert_raise Error, fn -> set_info!(editor, @field, "value") end
      end
    end

    test "nil removes an entry the source had and the rest survive" do
      editor = Editor.open!(@metadata_pdf)
      on_exit(fn -> Editor.close(editor) end)

      metadata = editor |> Editor.set_author!(nil) |> Editor.to_binary!() |> saved_metadata()

      assert %Document.Metadata{
               title: "Test Title",
               author: nil,
               subject: "Testing",
               keywords: "alpha, beta",
               creator: "pdf_elixide test",
               producer: "pdf_elixide",
               creation_date: "D:20240115120000Z"
             } = metadata
    end

    test "a whitespace-only value reads back as nil on both handles" do
      editor = Editor.open!(@metadata_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.set_subject!(editor, "   ")

      assert Editor.metadata!(editor).subject == nil
      assert (editor |> Editor.to_binary!() |> saved_metadata()).subject == nil
    end
  end

  describe "set_creation_date/2 and set_modification_date/2" do
    test "formats a UTC DateTime as a PDF date, dropping fractional seconds" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      assert {:ok, ^editor} = Editor.set_creation_date(editor, ~U[2024-01-15 12:00:00.123Z])
      Editor.set_modification_date!(editor, ~U[2024-02-29 23:59:59Z])

      assert %Document.Metadata{
               creation_date: "D:20240115120000Z",
               modification_date: "D:20240229235959Z"
             } = editor |> Editor.to_binary!() |> saved_metadata()
    end

    test "writes a non-zero offset as +HH'mm'" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      # No time zone database is available, so build the offsets by hand.
      utc = ~U[2024-01-15 12:00:00Z]
      east = %{utc | utc_offset: 19_800, time_zone: "Asia/Kolkata", zone_abbr: "IST"}
      west = %{utc | utc_offset: -18_000, time_zone: "America/New_York", zone_abbr: "EST"}

      editor |> Editor.set_creation_date!(east) |> Editor.set_modification_date!(west)

      assert %Document.Metadata{
               creation_date: "D:20240115120000+05'30'",
               modification_date: "D:20240115120000-05'00'"
             } = Editor.metadata!(editor)
    end

    test "writes a sub-minute offset in UTC, keeping the instant" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      utc = ~U[2024-01-15 12:00:00Z]
      # Amsterdam local mean time, +00:19:32, which no PDF offset can spell.
      lmt = %{utc | utc_offset: 1_172, time_zone: "Europe/Amsterdam", zone_abbr: "LMT"}

      Editor.set_creation_date!(editor, lmt)

      assert Editor.metadata!(editor).creation_date == "D:20240115114028Z"
    end

    test "passes a well-formed PDF date string through unchanged" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.set_creation_date!(editor, "D:20240115120000+02'00'")
      Editor.set_modification_date!(editor, "D:2024")

      assert %Document.Metadata{
               creation_date: "D:20240115120000+02'00'",
               modification_date: "D:2024"
             } = editor |> Editor.to_binary!() |> saved_metadata()
    end

    test "raises ArgumentError naming the key for anything else" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      for bad <- [
            "2024-01-15",
            "D:20240231000000Z",
            "D:20240115120000Zжж",
            "D:20240115120000Zgarbage",
            "D:20240115120000+03'00'x",
            42,
            ~D[2024-01-15]
          ] do
        assert_raise ArgumentError, ~r/:creation_date/, fn ->
          Editor.set_creation_date(editor, bad)
        end

        assert_raise ArgumentError, ~r/:modification_date/, fn ->
          Editor.set_modification_date!(editor, bad)
        end
      end

      refute Editor.modified?(editor)
    end

    test "raises for a year a PDF date cannot spell, showing the DateTime given" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      far = %{~U[9999-01-01 00:00:00Z] | year: 10_000}
      lmt = %{~U[0000-01-01 00:00:00Z] | utc_offset: 1_172, time_zone: "Europe/Amsterdam"}

      for date <- [far, ~U[-0001-12-31 12:00:00Z], lmt] do
        error = assert_raise ArgumentError, fn -> Editor.set_creation_date(editor, date) end

        assert Exception.message(error) ==
                 "invalid :creation_date, expected a year from 0 to 9999: #{inspect(date)}"
      end

      refute Editor.modified?(editor)
    end

    test "raises for a DateTime in another calendar, naming it" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      other = %{~U[2024-01-15 12:00:00Z] | calendar: Calendar.Julian}

      assert_raise ArgumentError,
                   "invalid :modification_date, a DateTime must use Calendar.ISO, not " <>
                     "Calendar.Julian; convert it with DateTime.convert/2",
                   fn -> Editor.set_modification_date!(editor, other) end

      refute Editor.modified?(editor)
    end

    test "nil removes the entry" do
      editor = Editor.open!(@metadata_pdf)
      on_exit(fn -> Editor.close(editor) end)

      Editor.set_creation_date!(editor, nil)

      assert Editor.metadata!(editor).creation_date == nil
      assert (editor |> Editor.to_binary!() |> saved_metadata()).creation_date == nil
    end
  end

  describe "document information on a full write" do
    test "carries the source's entries across an untouched rewrite" do
      editor = Editor.open!(@metadata_pdf)
      on_exit(fn -> Editor.close(editor) end)
      doc = Document.open!(@metadata_pdf)
      on_exit(fn -> Document.close(doc) end)

      bytes = Editor.to_binary!(editor)

      refute Editor.modified?(editor)
      assert saved_metadata(bytes) == Document.metadata!(doc)
    end

    test "re-encodes every text-string encoding the source used" do
      editor = Editor.open!(@metadata_encodings_pdf)
      on_exit(fn -> Editor.close(editor) end)
      doc = Document.open!(@metadata_encodings_pdf)
      on_exit(fn -> Document.close(doc) end)

      assert %Document.Metadata{title: "Título 🙂", trapped: "Unknown"} =
               source = Document.metadata!(doc)

      assert editor |> Editor.to_binary!() |> saved_metadata() == source
    end

    test "writes no /Info for a document that had none" do
      editor = Editor.open!(@valid_pdf)
      on_exit(fn -> Editor.close(editor) end)

      bytes = Editor.to_binary!(editor)

      refute bytes =~ "/Info"
      refute Editor.modified?(editor)
    end

    test "a second write carries the same entries" do
      editor = Editor.open!(@metadata_pdf)
      on_exit(fn -> Editor.close(editor) end)

      first = editor |> Editor.set_title!("Twice") |> Editor.to_binary!() |> saved_metadata()

      assert first.title == "Twice"
      assert editor |> Editor.to_binary!() |> saved_metadata() == first
    end

    @tag :tmp_dir
    test "an untouched incremental save carries the entries too", %{tmp_dir: tmp_dir} do
      editor = Editor.open!(@metadata_pdf)
      on_exit(fn -> Editor.close(editor) end)
      path = Path.join(tmp_dir, "incremental_untouched_info.pdf")

      Editor.save!(editor, path, incremental: true)

      doc = Document.open!(path)
      on_exit(fn -> Document.close(doc) end)

      assert %Document.Metadata{title: "Test Title", author: "Jane Doe", trapped: "True"} =
               Document.metadata!(doc)
    end

    @tag :tmp_dir
    test "an incremental save after a full write repeats the dictionary", %{tmp_dir: tmp_dir} do
      editor = Editor.open!(@metadata_pdf)
      on_exit(fn -> Editor.close(editor) end)
      path = Path.join(tmp_dir, "repeated_info.pdf")

      Editor.to_binary!(editor)
      Editor.save!(editor, path, incremental: true)

      doc = Document.open!(path)
      on_exit(fn -> Document.close(doc) end)

      assert %Document.Metadata{title: "Test Title", trapped: "True"} = Document.metadata!(doc)
    end
  end

  defp set_info(editor, field, value), do: apply(Editor, :"set_#{field}", [editor, value])
  defp set_info!(editor, field, value), do: apply(Editor, :"set_#{field}!", [editor, value])

  defp saved_metadata(bytes) do
    doc = Document.from_binary!(bytes)
    metadata = Document.metadata!(doc)
    Document.close(doc)

    metadata
  end
end
