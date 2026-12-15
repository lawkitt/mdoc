- **Covered text stays out of the Original's Find.** Text under a redaction
  mark, an opaque box or a dark highlight, and text drawn invisibly, is no
  longer found in the source pane, while the same words where they show
  still are; existing OCR text counts only where the page shows ink (fixes
  #1832).
- **The Original's text matches the Markdown's words around covers.** A
  word half under a redaction or other cover leaves whole, as it leaves the
  Markdown, and the words beside it stay. Words a PDF draws one by one now
  read with spaces between them (#1832).
