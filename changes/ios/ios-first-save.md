- **A new document whose first save failed is saved after all.** When a new
  or imported document could not be saved, for example because storage was
  full, mdoc never tried again and didn't say so, and the work was lost
  when the app closed. Now each later save tries again, and mdoc says so
  while it still fails. Deleting such a document also removes what its
  first save had already stored
  (fixes [#2040](https://github.com/lawkitt/mdoc/issues/2040)).
