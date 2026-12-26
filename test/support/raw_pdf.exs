defmodule PdfElixide.RawPdf do
  @moduledoc false

  # Object 1 is the catalog; `trailer` adds entries beside `/Root` and `/Size`.
  def build(objects, trailer \\ "") do
    {body, offsets} =
      objects
      |> Enum.with_index(1)
      |> Enum.reduce({"%PDF-1.7\n", []}, fn {object, id}, {body, offsets} ->
        {body <> "#{id} 0 obj\n#{object}\nendobj\n", [byte_size(body) | offsets]}
      end)

    entries =
      offsets
      |> Enum.reverse()
      |> Enum.map_join(&(String.pad_leading("#{&1}", 10, "0") <> " 00000 n \n"))

    size = length(objects) + 1

    body <>
      "xref\n0 #{size}\n0000000000 65535 f \n" <>
      entries <>
      "trailer\n<< /Size #{size} /Root 1 0 R #{trailer} >>\n" <>
      "startxref\n#{byte_size(body)}\n%%EOF\n"
  end

  # One page showing `content`, with objects 5 onward from `extra`.
  def page(content, catalog, page, extra) do
    build([
      "<< /Type /Catalog /Pages 2 0 R #{catalog} >>",
      "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
      "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 800] /Contents 4 0 R " <>
        "/Resources << /Font << /F1 << /Type /Font /Subtype /Type1 " <>
        "/BaseFont /Helvetica >> >> >> #{page} >>",
      stream(content) | extra
    ])
  end

  def stream(data, entries \\ "") do
    "<< /Length #{byte_size(data)} #{entries} >>\nstream\n#{data}\nendstream"
  end
end
