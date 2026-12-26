# Change Log

All notable changes to this project will be documented in this file.
See [Conventional Commits](https://conventionalcommits.org) for commit guidelines.

<!-- changelog -->

## [v0.28.0](https://github.com/r8/pdf_elixide/compare/v0.27.1...v0.28.0) (2026-12-26)
### Breaking Changes:

* report launch, named, script and form links with their own shapes by [@r8](https://github.com/r8) [(#1)](https://github.com/r8/pdf_elixide/pull/1)

* keep signatures valid by default when saving signed documents by [@r8](https://github.com/r8) [(#1)](https://github.com/r8/pdf_elixide/pull/1)

* return an encrypted error when reading text from a locked document by [@r8](https://github.com/r8) [(#1)](https://github.com/r8/pdf_elixide/pull/1)

* keep each page's own size when rasterizing by [@r8](https://github.com/r8) [(#1)](https://github.com/r8/pdf_elixide/pull/1)

* replace an attachment when a new one has the same name by [@r8](https://github.com/r8) [(#1)](https://github.com/r8/pdf_elixide/pull/1)

* remove marked text on save instead of painting over it by [@r8](https://github.com/r8) [(#1)](https://github.com/r8/pdf_elixide/pull/1)

* upgrade pdf_oxide to 0.3.82 and remove obsolete workarounds by [@r8](https://github.com/r8) [(#1)](https://github.com/r8/pdf_elixide/pull/1)

* remove email and citation options from span merging by [@r8](https://github.com/r8) [(#1)](https://github.com/r8/pdf_elixide/pull/1)



### Features:

* merge documents with links, form fields and layers by [@r8](https://github.com/r8) [(#1)](https://github.com/r8/pdf_elixide/pull/1)

### Bug Fixes:

* restore earlier form values when a batch is refused by [@r8](https://github.com/r8) [(#1)](https://github.com/r8/pdf_elixide/pull/1)

* refuse redactions and sanitizing that would leave content readable by [@r8](https://github.com/r8) [(#1)](https://github.com/r8/pdf_elixide/pull/1)

## [v0.27.1](https://github.com/r8/pdf_elixide/compare/v0.27.0...v0.27.1) (2026-12-14)




### Bug Fixes:

* redraw saved form values and report flattening losses by [@r8](https://github.com/r8)

## [v0.27.0](https://github.com/r8/pdf_elixide/compare/v0.26.0...v0.27.0) (2026-12-13)




### Features:

* report each form widget's page and rectangle by [@r8](https://github.com/r8)

## [v0.26.0](https://github.com/r8/pdf_elixide/compare/v0.25.0...v0.26.0) (2026-11-09)




### Features:

* expose declared signature algorithms by [@r8](https://github.com/r8)

### Bug Fixes:

* accept only maps and lists for multiple form values by [@r8](https://github.com/r8)

* report unreadable pages from font extraction by [@r8](https://github.com/r8)

* improve error reporting for dates and rectangles by [@r8](https://github.com/r8)

* raise for an incremental request to Editor.to_binary by [@r8](https://github.com/r8)

* secure rasterization temp files by [@r8](https://github.com/r8)

* widen the default barcode quiet zone to meet EAN-13 minimum by [@r8](https://github.com/r8)

* validate rule placement, reject empty page searches and guard ink options by [@r8](https://github.com/r8)

* bound Roman page labels and prevent decimal label overflow by [@r8](https://github.com/r8)

* reject a signature with mismatched certificate by [@r8](https://github.com/r8)

* handle Unicode breaks, no-break spaces and soft hyphens in text by [@r8](https://github.com/r8)

* tolerate deeper PDF nesting by [@r8](https://github.com/r8)

* refuse incremental saves from non-UTF-8 source paths by [@r8](https://github.com/r8)

* keep the original file when a save fails by [@r8](https://github.com/r8)

* report a signature as invalid when unsigned data sits beside its value by [@r8](https://github.com/r8)

## [v0.25.0](https://github.com/r8/pdf_elixide/compare/v0.24.0...v0.25.0) (2026-11-04)




### Features:

* classify pages for text extraction and OCR by [@r8](https://github.com/r8)

### Bug Fixes:

* validate the field hierarchy before flattening the page by [@r8](https://github.com/r8)

* remove the deprecated word and line segmentation options by [@r8](https://github.com/r8)

* standardize date field names and setters by [@r8](https://github.com/r8)

* reword table column count and image rotation and drop the constant annotation type by [@r8](https://github.com/r8)

## [v0.24.0](https://github.com/r8/pdf_elixide/compare/v0.23.0...v0.24.0) (2026-10-28)




### Features:

* add footnotes to the document builder by [@r8](https://github.com/r8)

* add multi-column text to the document builder by [@r8](https://github.com/r8)

* add JavaScript support for document, page, link, and form field actions by [@r8](https://github.com/r8)

* add code blocks to the document builder by [@r8](https://github.com/r8)

* add bookmarks, contents, page labels, headers and footers to the document builder by [@r8](https://github.com/r8)

* add vector barcodes and QR codes to the document builder by [@r8](https://github.com/r8)

* add form fields to the document builder by [@r8](https://github.com/r8)

* add links, anchors and watermarks to the document builder by [@r8](https://github.com/r8)

* add flowing and positioned images to document builder by [@r8](https://github.com/r8)

* add tables to the builder by [@r8](https://github.com/r8)

* wrap builder text within a box by [@r8](https://github.com/r8)

* ask search for no result limit with nil rather than 0 by [@r8](https://github.com/r8)

* name the failing page when whole-document extraction stops on it by [@r8](https://github.com/r8)

* draw lines, rectangles, circles, arcs and paths with the document builder by [@r8](https://github.com/r8)

* add positioned text to the document builder by [@r8](https://github.com/r8)

* add headings, lists, spacing, and horizontal rules to the document builder by [@r8](https://github.com/r8)

* support embedded font families and styled text runs in the document builder by [@r8](https://github.com/r8)

* lay out flowing paragraphs into new PDFs with a document builder by [@r8](https://github.com/r8)

### Bug Fixes:

* spell numbered list styles like page label styles by [@r8](https://github.com/r8)

* reject consistently form field names that are not valid UTF-8 by [@r8](https://github.com/r8)

* refuse invalid builder output options before laying out the document. by [@r8](https://github.com/r8)

* consistently escape invisible characters in field text errors by [@r8](https://github.com/r8)

* refuse page boxes whose corners cannot be saved readably by [@r8](https://github.com/r8)

* reject text that is not UTF-8 where the builder and document creation receive it by [@r8](https://github.com/r8)

* name the field and value when a single form write is given an invalid value by [@r8](https://github.com/r8)

* stop embedding an AGPL colour profile in PDF/A conversions and add third-party licence notices by [@r8](https://github.com/r8)

## [v0.23.0](https://github.com/r8/pdf_elixide/compare/v0.22.0...v0.23.0) (2026-10-16)




### Features:

* report a redaction-mark query's failure as a value instead of raising by [@r8](https://github.com/r8)

### Bug Fixes:

* raise on a broken native library by [@r8](https://github.com/r8)

* fail whole-document text extraction on an unreadable page by default by [@r8](https://github.com/r8)

* refuse text and Markdown options that have no effect by [@r8](https://github.com/r8)

* report closed editors for empty form batches by [@r8](https://github.com/r8)

* contain native panics in handle-free operations by [@r8](https://github.com/r8)

## [v0.22.0](https://github.com/r8/pdf_elixide/compare/v0.21.0...v0.22.0) (2026-10-05)




### Features:

* create a PDF from JPEG and PNG images by [@r8](https://github.com/r8)

* read certificates from PEM and PKCS#12 files by [@r8](https://github.com/r8)

### Bug Fixes:

* decode CCITT images in raw data by [@r8](https://github.com/r8)

## [v0.21.0](https://github.com/r8/pdf_elixide/compare/v0.20.0...v0.21.0) (2026-09-27)




### Features:

* create PDFs from Markdown, HTML or plain text by [@r8](https://github.com/r8)

* find a document's running headers and footers by [@r8](https://github.com/r8)

* convert edited documents to PDF/A by [@r8](https://github.com/r8)

* validate documents against PDF/A, PDF/UA and PDF/X by [@r8](https://github.com/r8)

* add splitting editor pages at bookmark boundaries by [@r8](https://github.com/r8)

* add PDF page extraction, splitting, and merging by [@r8](https://github.com/r8)

* add Office export and import by [@r8](https://github.com/r8)

## [v0.20.0](https://github.com/r8/pdf_elixide/compare/v0.19.0...v0.20.0) (2026-09-22)




### Features:

* add page visible box getter by [@r8](https://github.com/r8)

* report a rotated run's physical rect by [@r8](https://github.com/r8)

* support editing password-protected PDFs by [@r8](https://github.com/r8)

* drop annotate_skipped_pages so a scanned page reports as a warning by [@r8](https://github.com/r8)

* upgrade pdf_oxide to 0.3.78 by [@r8](https://github.com/r8)

### Bug Fixes:

* name :max_output_pixels when the caller's own budget is over the limit by [@r8](https://github.com/r8)

* let encryption own the refusal when an incremental save is encrypted by [@r8](https://github.com/r8)

* resolve the catalog /Metadata entry by [@r8](https://github.com/r8)

* correct render sizing by [@r8](https://github.com/r8)

* preserve process-wide warnings so document reads cannot claim them by [@r8](https://github.com/r8)

## [v0.19.0](https://github.com/r8/pdf_elixide/compare/v0.18.0...v0.19.0) (2026-09-19)




### Features:

* expose matched spans by [@r8](https://github.com/r8)

* support table region modes and unify reading-order options by [@r8](https://github.com/r8)

* apply put_values under one lock by [@r8](https://github.com/r8)

* extract button's on-state names by [@r8](https://github.com/r8)

* add PDF text redaction and document sanitization by [@r8](https://github.com/r8)

### Bug Fixes:

* return page count errors from Document.pages/1 by [@r8](https://github.com/r8)

* clamp non-finite glyph metrics at the NIF boundary by [@r8](https://github.com/r8)

* drop unused Error.details field by [@r8](https://github.com/r8)

* reject non-quadrant rotation deltas by [@r8](https://github.com/r8)

* refuse an incremental save that would drop a pending edit by [@r8](https://github.com/r8)

## [v0.18.0](https://github.com/r8/pdf_elixide/compare/v0.17.0...v0.18.0) (2026-09-13)




### Features:

* add page rendering, ink separations and whole-document rasterizing by [@r8](https://github.com/r8)

* add structured warnings split by scope by [@r8](https://github.com/r8)

* add document metadata editing by [@r8](https://github.com/r8)

* add page-box editing by [@r8](https://github.com/r8)

### Bug Fixes:

* refuse text and span options the filtered routes would silently drop by [@r8](https://github.com/r8)

* apply word boundaries to all regex alternatives by [@r8](https://github.com/r8)

## [v0.17.0](https://github.com/r8/pdf_elixide/compare/v0.16.0...v0.17.0) (2026-09-06)




### Features:

* add region erasing by [@r8](https://github.com/r8)

* add structured page extraction with typed regions by [@r8](https://github.com/r8)

* add PDF encryption on save by [@r8](https://github.com/r8)

* add PDF file attachment support by [@r8](https://github.com/r8)

* add AcroForm data export as FDF or XFDF by [@r8](https://github.com/r8)

## [v0.16.0](https://github.com/r8/pdf_elixide/compare/v0.15.1...v0.16.0) (2026-08-31)




### Features:

* add page rotation by [@r8](https://github.com/r8)

* add page deletion and reordering by [@r8](https://github.com/r8)

* add page label ranges extraction by [@r8](https://github.com/r8)

* enable JPEG 2000 extraction for JPXDecode images by [@r8](https://github.com/r8)

* add a form field's tooltip, box, default, limits and options by [@r8](https://github.com/r8)

* add plain text conversion with to_plain_text for Document and Page by [@r8](https://github.com/r8)

### Bug Fixes:

* drop the unused :linearize save option by [@r8](https://github.com/r8)

## [v0.15.1](https://github.com/r8/pdf_elixide/compare/v0.15.0...v0.15.1) (2026-08-25)




### Bug Fixes:

* forward captured log records without the flushing process's metadata by [@r8](https://github.com/r8)

* prevent diagnostics flush from replacing a call's result by [@r8](https://github.com/r8)

## [v0.15.0](https://github.com/r8/pdf_elixide/compare/v0.14.0...v0.15.0) (2026-08-24)




### Features:

* add signature certificate parsing by [@r8](https://github.com/r8)

* verify adbe.pkcs7.sha1 signatures by [@r8](https://github.com/r8)

* validate timestamps structurally, include signed data in token scope by [@r8](https://github.com/r8)

* improve signatures with B-LTA, parsed signing times, and signer certs by [@r8](https://github.com/r8)

* identify signed and unsigned signature fields by [@r8](https://github.com/r8)

* report PAdES levels, timestamps, and security store data by [@r8](https://github.com/r8)

* verify PDF signatures and expose signer certificates by [@r8](https://github.com/r8)

* capture upstream log output so a silently degraded page says why by [@r8](https://github.com/r8)

### Bug Fixes:

* escape document-controlled font names in inspect output by [@r8](https://github.com/r8)

## [v0.14.0](https://github.com/r8/pdf_elixide/compare/v0.13.0...v0.14.0) (2026-08-20)




### Features:

* add digital signature reading by [@r8](https://github.com/r8)

* add form and annotation flattening by [@r8](https://github.com/r8)

## [v0.13.0](https://github.com/r8/pdf_elixide/compare/v0.12.0...v0.13.0) (2026-08-10)




### Features:

* classify form fields from their flags by [@r8](https://github.com/r8)

* return the editor from every form write so filling a form is one pipeline by [@r8](https://github.com/r8)

* represent form fields as per-kind structs by [@r8](https://github.com/r8)

* add Form.field/2 and value/2 and key form fields by full name by [@r8](https://github.com/r8)

## [v0.12.0](https://github.com/r8/pdf_elixide/compare/v0.11.1...v0.12.0) (2026-08-05)




### Features:

* add Editor version, page count and modified getters by [@r8](https://github.com/r8)

* add text search by [@r8](https://github.com/r8)

## [v0.11.1](https://github.com/r8/pdf_elixide/compare/v0.11.0...v0.11.1) (2026-08-01)




### Bug Fixes:

* accept any path the OS does, so a byte filename no longer raises by [@r8](https://github.com/r8)

## [v0.11.0](https://github.com/r8/pdf_elixide/compare/v0.10.0...v0.11.0) (2026-07-30)




### Features:

* add rects and lines extractors by [@r8](https://github.com/r8)

* add layers and inks extractors by [@r8](https://github.com/r8)

* add page text layer detection by [@r8](https://github.com/r8)

* add page media box extraction by [@r8](https://github.com/r8)

* add page rotation extraction by [@r8](https://github.com/r8)

## [v0.10.0](https://github.com/r8/pdf_elixide/compare/v0.9.0...v0.10.0) (2026-07-28)




### Features:

* read documents through a shared lock so one handle serves concurrent reads by [@r8](https://github.com/r8)

### Bug Fixes:

* report the index and count when page/2 rejects an out-of-range page by [@r8](https://github.com/r8)

* unify bad option error handling by [@r8](https://github.com/r8)

* decode the open-option password as bytes so a non-UTF-8 password works by [@r8](https://github.com/r8)

* cap outline conversion depth so a hostile bookmark tree can't abort the VM by [@r8](https://github.com/r8)

## [v0.9.0](https://github.com/r8/pdf_elixide/compare/v0.8.0...v0.9.0) (2026-07-26)




### Features:

* add strict has_structure_tree/1 and has_xfa/1 so a swallowed error is reachable by [@r8](https://github.com/r8)

* add on_page_error to fail whole-document text on an unextractable page by [@r8](https://github.com/r8)

### Bug Fixes:

* return the version and page count from the open NIF so no handle can leak by [@r8](https://github.com/r8)

* match NIF success payloads loosely so a shape change can't raise CaseClauseError by [@r8](https://github.com/r8)

* read a single page label through a range-checked NIF by [@r8](https://github.com/r8)

* decode tables from a borrow instead of cloning for the resource by [@r8](https://github.com/r8)

* return JPEG-stored image bytes without cloning the stored blob by [@r8](https://github.com/r8)

* return an error instead of panicking when a binary allocation fails by [@r8](https://github.com/r8)

* decode Info strings as PDFDocEncoding, uniformly across all fields by [@r8](https://github.com/r8)

* cache page_count on the Document struct at open by [@r8](https://github.com/r8)

* schedule lock-taking document NIFs on dirty CPU schedulers by [@r8](https://github.com/r8)

## [v0.8.0](https://github.com/r8/pdf_elixide/compare/v0.7.0...v0.8.0) (2026-07-25)




### Features:

* add options to the extractors by [@r8](https://github.com/r8)

* upgrade pdf_oxide to 0.3.75 by [@r8](https://github.com/r8)

* add to_markdown, to_html, and to_text for Table by [@r8](https://github.com/r8)

* add HTML conversion with to_html for Document and Page by [@r8](https://github.com/r8)

* add Markdown conversion with to_markdown for Document and Page by [@r8](https://github.com/r8)

* add cell, row, and Enumerable accessors to Table by [@r8](https://github.com/r8)

* add close/1 and closed?/1 functions for resource management by [@r8](https://github.com/r8)

* introduce color structs for CMYK, Gray, RGB, and Unknown by [@r8](https://github.com/r8)

* add annotations extraction by [@r8](https://github.com/r8)

* add metadata, permissions, and page labels extraction by [@r8](https://github.com/r8)

* add fonts extraction by [@r8](https://github.com/r8)

* add outline extraction by [@r8](https://github.com/r8)

* add XFA detection with Document.has_xfa?/1 by [@r8](https://github.com/r8)

### Bug Fixes:

* re-raise non-ErlangError exceptions from Wrap.call/1 by [@r8](https://github.com/r8)

* sort extracted fonts by resource name for deterministic order by [@r8](https://github.com/r8)

## [v0.7.0](https://github.com/r8/pdf_elixide/compare/v0.6.0...v0.7.0) (2026-07-23)




### Features:

* add image extraction by [@r8](https://github.com/r8)

* add path extraction by [@r8](https://github.com/r8)

* add structured PdfElixide.Error with matchable reason atoms by [@r8](https://github.com/r8)

### Bug Fixes:

* force NIF build when PDF_ELIXIDE_BUILD is set by [@r8](https://github.com/r8)

## [v0.6.0](https://github.com/r8/pdf_elixide/compare/v0.5.0...v0.6.0) (2026-07-20)




### Features:

* add table extraction by [@r8](https://github.com/r8)

* add span extraction by [@r8](https://github.com/r8)

* add char extraction by [@r8](https://github.com/r8)

## [v0.5.0](https://github.com/r8/pdf_elixide/compare/v0.4.0...v0.5.0) (2026-07-14)




### Features:

* add text line extraction with nested words by [@r8](https://github.com/r8)

* add word extraction with bounding boxes by [@r8](https://github.com/r8)

* add Document.text/1 for whole-document text extraction by [@r8](https://github.com/r8)

* add text getter to Page by [@r8](https://github.com/r8)

* implement Enumerable protocol for Document by [@r8](https://github.com/r8)

* add width and height getters to Page by [@r8](https://github.com/r8)

* add Page module by [@r8](https://github.com/r8)

## [v0.4.0](https://github.com/r8/pdf_elixide/compare/v0.3.1...v0.4.0) (2026-05-25)




### Features:

* add `has_structure_tree?` check to Document by [@r8](https://github.com/r8)

* add password authentication for opening encrypted PDFs by [@r8](https://github.com/r8)

* add PDF encryption handling and authentication functions by [@r8](https://github.com/r8)

## [v0.3.1](https://github.com/r8/pdf_elixide/compare/v0.3.0...v0.3.1) (2026-05-20)




### Bug Fixes:

* relax elixir requirements by [@r8](https://github.com/r8)

* tune rustler dependencies by [@r8](https://github.com/r8)

## [v0.3.0](https://github.com/r8/pdf_elixide/compare/v0.2.0...v0.3.0) (2026-05-20)




### Features:

* implement save to file with options by [@r8](https://github.com/r8)

* implement setting form field by [@r8](https://github.com/r8)

* add editor module by [@r8](https://github.com/r8)

## [v0.2.0](https://github.com/r8/pdf_elixide/compare/v0.1.0...v0.2.0) (2026-05-19)




### Features:

* implement form fields extraction by [@r8](https://github.com/r8)

## [v0.1.0](https://github.com/r8/pdf_elixide/compare/v0.1.0...v0.1.0) (2026-05-18)




### Features:

* implement extract_text method by [@r8](https://github.com/r8)

* implement version method by [@r8](https://github.com/r8)

* implement page_count method by [@r8](https://github.com/r8)

* implement PDF loading by [@r8](https://github.com/r8)

### Bug Fixes:

* move git hooks configuration to dev config by [@r8](https://github.com/r8)
