# Originals

How mdoc shows a source document beside its Markdown: the DOCX rendering,
its comments and hidden text, and PDF annotations, on desktop and phones.
Terms are in [CONTEXT.md](../../CONTEXT.md).

## Comments

- Comments are never scanned or pseudonymized and show as written in every
  view, Pseudonymized included, because nothing carries them out of the
  device: they never enter the Markdown.
- Cards are read-only because mdoc never writes the source file: no reply,
  resolve or delete.
- No "Copy all comments", because it would carry unscanned names out in bulk;
  a card's text copies like the page's text.
- mdoc keeps no comment parser of its own: the forks (AnyDoc, pdf-inspector)
  extract comments and annotations, and every count and card comes from that
  one extraction.
- OCR reads a scanned page without its comment annotations, so their text
  never reaches the Markdown; stamps, ink and form widgets stay, because they
  are part of the page.
- The active passage is underlined as well as tinted, so colour is never the
  only cue.

## Source text

- Find, selection and Copy in the Original read one text layer that holds
  only what a reader can see, judged at its place on the page
  (`crates/gpui-pdf/src/visibility.rs`), because the Markdown leaves covered
  text out and a copy must not bring it back. The same word stays in where
  it shows.
- Annotation covers are judged exactly as the converter judges them
  (pdf-inspector, #1563): by its words (one show operator's characters
  between spaces, an `/ActualText` span as one) and its word box, half a
  word under one box of one mark, a run too narrow to place its words
  judged whole, and its bounds, which fail closed. A run is judged whole
  and again in pieces between the pen gaps a `TJ` offset may split it at,
  and a word either covers is out. A mark's quads cover
  even when its `/Rect` can't be read. A square's `/RD` margins are read
  both ways, the specification's and the converter's. A form field's value
  goes whole when a mark covers its widget. A mark's own appearance text is
  never the page's. The layer holds the same words as the Markdown on the
  converter's own fixtures (`tests/fixtures/visibility`, checked against
  its `expected.json` letter for letter). Paint is judged glyph by glyph, and
  may leave out more where it hides a glyph for certain; text that isn't
  upright on the page is judged by its ink, which the converter keeps.
- Words drawn by separate show operators a space or more apart copy with a
  space between them.
- Existing invisible OCR text counts only over a drawn image that shows ink
  under it, with no stroke drawn over that image there: an invisible glyph
  alone proves nothing. mdoc never recognizes
  text for this layer, so an image-only page has none.
- A page whose annotations can't all be read, or with more paint than is
  judged, keeps its text, as the Markdown does, the marks that can be read
  still applied, and is uncertain: its text stays selectable and copyable,
  and a copy that touches it is always marked (#1831 Q2, Q5).
- mdoc never writes the source file; the display fix-up rewrites a copy in
  memory, and leaves a dark highlight drawn, because it is a cover. The
  file's own flags it keeps for the marks sit under a name drawn at random
  each run, so no file can supply them.
- Paint is judged over the part of a glyph its clip lets show. Text
  blended normally is judged by its colour at any opacity. A Type3 glyph
  whose procedure paints nothing counts as invisible text.
- Selection and Copy (#1561): a drag (scrolling past the edges), Shift-click
  across pages, a double-click word, a triple-click line, and Select All.
  The viewer never writes the clipboard: it hands the host the text, in
  draw order with pages joined by one blank line, and whether a page it
  touches is uncertain. The host puts it there plainly only when nothing is
  uncertain and every place its words stand in the Markdown checks clean
  as a hand copy, with the review settled and no name the tab knows in it;
  otherwise marked. A Copy still waiting for its pages copies what was
  selected when asked, and drops itself if the clipboard was written since
  it was asked (any app write, counted in `app/clipboard.rs`, or the
  system's change count) or another command or a press came first. ⇧⌘C
  (Copy for AI) never takes it.
- Replace with alias (#1562, #1831 Q4): the selection's right-click menu
  offers it only where the wording a mark would take (trimmed as Replace
  trims it) stands in the current Markdown as whole words, spaces read as
  one, and Replace accepts exactly that span; not under before/after, nor
  past 50 places. The Markdown is shown, and one place is marked as Replace
  marks it. Several open a list under the first: each place in its words
  around, then All, scrolling, nothing picked until the user moves to a
  row, Esc closing it and showing again the Original it was asked from in
  a narrow window. The highlighted row is the list's active descendant for
  screen readers. One place marks it alone: whatever the mark would
  newly propose elsewhere, the name's other forms included, stays as
  written in the same undo step, since equal spelling may name different
  people, and what was proposed there before stays as it was. An edit
  closes the list, and a pick made after the text moved its places marks
  nothing. The source file is never written.

## DOCX rendering

- On desktop and iOS, DOCX previews render in memory. The desktop worker
  takes the document on stdin and returns the PDF on stdout. On iOS the
  core renders in process and PDFKit opens the PDF bytes. An unlocked
  password-protected DOCX shows its Original, and a reopened one asks for
  its password there (#1024).
- docxide is bumped at the start of each desktop milestone, with the DOCX
  fidelity check; no fork unless a patch is unavoidable.
- Upstream docxide issues carry synthetic fixtures only, never a user's
  document.
- The currency-sign fallback stays until a test shows the bundled fonts draw
  ₽ and the newer signs.

## Images

- An image's Original is the PDF the import's image builder makes of it
  (`mdoc-import`'s `image_pdf`), the same PDF that OCR reads, so the page
  shown is the page read. It is built and drawn in memory, never written.
- The EXIF orientation turns the page through its content matrix; a JPEG of
  4,500 pixels or less is embedded as it is, without its metadata segments.
- A TIFF shows every page, each at its own resolution (a fax in normal
  mode keeps its shape); Group 3 and Group 4 fax pages are embedded as the
  fax coded them, so the page shown and the page OCR reads are the fax's.
- Metadata (EXIF, GPS, XMP, camera, dates, ICC profiles, comments) never
  reaches the PDF, so it never reaches the Markdown and isn't counted.

## Phones

- Android follows iOS as it reaches the Original pane; TalkBack reaches each
  comment marker right after its line.
- On iOS a locked PDF's Original unlocks in memory with the password that
  imported it, and asks in its pane once the document opens again. Android
  shows no locked PDF's pages, because its renderer takes a password only
  from Android 15.
- A photo's or camera page's Original is the image itself, drawn natively
  and upright. The copy kept is the core's `without_metadata` rewrite
  (JPEG, PNG, WebP, GIF: same pixels, only the orientation left) or, for
  HEIC and what the core doesn't read, the phone's own upright JPEG. The
  phones refuse TIFF for now (#1064).
  On Android, picked photo bytes are sanitized in memory before mdoc
  writes the kept copies. The camera writes its shot to a raw file under
  `no_backup/capture/`, outside `originals/`, which is cleaned into the
  scan's stage and deleted on return; leftovers go when a process starts.
  A scan in progress belongs to the app and is saved with Home's state, so
  a destroyed activity or a stopped process comes back to it; its
  `scanning-` stage is kept for a day at a restart. Cancelling Add deletes
  the staged copies. Staged files wait in `vault-intake/`, beside the
  Vault; a document's first save keeps its original in the Vault and its
  staged files go. On restart only pending imports and scans in progress
  keep their staged files. A `pending.json` that can't be read is moved
  aside (`pending.json.corrupt`) and clears nothing.
- A saved document's original is decrypted from the Vault when its pane
  first shows it: into memory up to 16 MiB (Android draws a PDF from an
  anonymous memory file), else into `vault-original-view/` in the cache,
  wiped when the document closes and at launch (#1091 Decision 24).
- Photos picked together are one document. The core appends one photo at a
  time to an in-memory PDF and applies the 256 MiB import limit to the
  combined image files and the resulting PDF.
