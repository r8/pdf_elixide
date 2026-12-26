# Encryption

`PdfElixide.Editor.save/3` and `PdfElixide.Editor.to_binary/2` take an
`:encryption` option that writes a password-protected PDF. It is the only way
this library produces encryption; opening a document that is *already* encrypted
is the `:password` option of `PdfElixide.Document.open/2` and
`PdfElixide.Editor.open/2`, which is unrelated and takes different values — see
[Editing a document that is already encrypted](#editing-a-document-that-is-already-encrypted).

```elixir
alias PdfElixide.Editor

editor = Editor.open!("path/to/in.pdf")

try do
  Editor.save!(editor, "path/to/out.pdf",
    encryption: [
      user_password: "open-me",
      owner_password: "change-security-settings",
      permissions: [copy: false, modify: false]
    ]
  )
after
  Editor.close(editor)
end
```

The result opens in any conforming reader with the user password, and
`PdfElixide.Document.permissions/1` reads back exactly the flags that were
written.

Encryption is applied by the writer, so it is a property of the *output*, not of
the editor: the same editor can write an encrypted file and an unencrypted one,
and nothing about the source document is changed.

## Editing a document that is already encrypted

`PdfElixide.Editor.open/2` and `PdfElixide.Editor.from_binary/2` take a
`:password`, so an encrypted document can be edited, re-keyed, or written out
without its encryption. Without one, only the empty password is tried. A
document that needs another password returns `:encrypted`; a wrong password
returns `:wrong_password`.

The password authenticates the *source*. Omitting `:encryption` from a write
removes encryption; supplying new passwords re-keys the output.

```elixir
alias PdfElixide.Editor

editor = Editor.open!("path/to/locked.pdf", password: "open-me")

try do
  Editor.save!(editor, "path/to/decrypted.pdf")

  Editor.save!(editor, "path/to/rekeyed.pdf",
    encryption: [user_password: "new-password", owner_password: "new-owner"]
  )
after
  Editor.close(editor)
end
```

The source password is a *byte string*, like
`PdfElixide.Document.open/2`'s. The `:user_password` and `:owner_password` of
`:encryption` are `t:String.t/0` — see [Passwords](#passwords), which explains
the difference.

Everything else works as on an unencrypted document, redaction, flattening and
[incremental saves](#incremental-saves) included.

## Algorithms

`:algorithm` chooses the cipher. The default, `:aes128`, opens in the widest
range of readers. Use `:aes256` for the strongest protection, and `:rc4_128` only
for a legacy reader that needs it.

| Value | Dictionary | Needs | Notes |
|---|---|---|---|
| `:aes256` | `/V 5 /R 6 /CFM /AESV3` | PDF 2.0 | The strongest. |
| `:aes128` | `/V 4 /R 4 /CFM /AESV2` | PDF 1.6 | The default. |
| `:rc4_128` | `/V 2 /R 3` | PDF 1.4 | RC4 is broken. Legacy readers only. |

`:rc4_40` raises `ArgumentError`: it cannot express the supported permission
combinations.

### The declared version is not raised to match

The output keeps `PdfElixide.Editor.version/1`, with no version override.
Encrypting a PDF 1.4 document with `:aes128` therefore declares PDF 1.4 while
using a feature that requires PDF 1.6, and with `:aes256` one that requires PDF
2.0.

Common readers accept this output, but conformance validators may reject the
mismatch. PDF/A forbids encryption regardless of the version declaration.

This library cannot change the declared version. If a downstream tool requires
it to match, use a source document of the required version or adjust the version
with another tool. `:rc4_128` matches PDF 1.4 and later, but RC4 is
cryptographically broken, so it is not a security-equivalent way to reach that
version.

## Passwords

  * `:user_password` is required to open the document.
  * `:owner_password` grants full access and the right to change the security
    settings.

Both are UTF-8 `t:String.t/0`; `PdfElixide.Document.open/2`'s `:password`
accepts arbitrary bytes. Non-ASCII passwords written here can be used to reopen
the document here, but may not match another tool's PDFDocEncoding
representation of the same characters. **Use ASCII passwords for anything
another tool has to open.**

Only the first 127 bytes of a password are used with `:aes256`, and the first 32
with the other algorithms; a longer one is truncated, with no error.

Both default to `""`, and each empty value means something distinct:

  * An empty `:user_password` produces a document that opens with no prompt but
    still carries the permission flags. This is the ordinary shape for
    "anyone may read it, but not print it".
  * An empty `:owner_password` makes the **user password serve as the owner
    password**. Everyone who can open the document then holds owner rights and
    can lift the restrictions, which is almost never what a caller setting
    permissions intends. Set both.
  * Both empty encrypts the document under the empty password, which protects
    nothing.

## Permissions

`:permissions` takes the flags of `PdfElixide.Document.Permissions`, each
defaulting to `true`. They are written into the `/P` entry of the encryption
dictionary.

Per the PDF specification these flags are **advisory**. A conforming reader is
asked to honor them; nothing enforces them, and a reader that holds the user
password holds everything needed to ignore them. Treat them as a statement of
intent, not as access control. Encryption protects the bytes from someone
without the password; permissions do not protect them from someone with it.

`PdfElixide.Document.permissions/1` answers `{:ok, nil}` for an unencrypted
document, so flags without a password are not expressible — writing them means
encrypting.

### They are independent, with one exception

`:fill_forms` permits form filling even when `:annotate` is `false`;
`:assemble` permits assembly even when `:modify` is `false`. Likewise,
`copy: false, accessibility: true` denies general extraction while permitting
assistive technology to extract content.

High-resolution printing requires both `:print_low_res` and `:print_high_res`
to be `true`. Setting `print_low_res: false` denies printing altogether.

## Incremental saves

`PdfElixide.Editor.save/3`'s `:encryption` cannot be combined with
`incremental: true`, and the pair raises `ArgumentError`. Use a full rewrite,
which is `save/3`'s default, to encrypt the output.

An encrypted *source* can be saved incrementally: the output keeps the source's
encryption and passwords, and the update is encrypted with them.

For other incremental-save restrictions, see
[Saving edits](editing.md#saving-edits).

## What a rewrite changes

Encrypting takes the full-rewrite path, which rebuilds the file rather than
appending to it:

  * The trailer's `/ID` is renewed.
  * Metadata is encrypted along with everything else. There is no option to leave
    an XMP packet readable, even for a source that kept its own that way.
  * The `/Info` dictionary is carried over and its strings are encrypted like
    every other. See [Document information](editing.md#document-information).

Existing digital signatures do not survive a rewrite — encrypted or not — since
a signature covers the exact bytes of the file it was made over.
