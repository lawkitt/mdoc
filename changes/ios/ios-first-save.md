- **A new document whose first save failed is saved after all.** When a new
  or imported document could not be saved, for example because storage was
  full, mdoc said so once. Later typing and taps didn't try again and said
  nothing, so the work could be lost when the app closed. Now each later
  save tries again, and mdoc says so while it still fails. Deleting such a document also removes what its
  first save had already stored
  (fixes [#2040](https://github.com/lawkitt/mdoc/issues/2040)).
