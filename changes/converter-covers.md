- **Text under a redaction or a black box stays out of PDF imports, counted.**
  Words under an unapplied redaction mark, a filled square or a dark
  highlight never reach the Markdown, text set at an angle (a name up the
  margin, a tilted stamp) included, and neither does what OCR reads
  there: the import note counts them with the other hidden passages
  ("2 hidden passages not imported."). Replacement text a PDF gives a word
  is left out with the covered glyphs it stands for, also when they are
  drawn in a scaled Type3 font or written top to bottom. A mark over only part of a word
  takes the characters under it and leaves the rest, so `Account:1234` with
  the digits blacked out imports as `Account`; a thin edge that grazes a
  word leaves it whole. Converter fixes from upstream and the community: a
  PDF form field value saved as Unicode (as Cyrillic ones are) reads as
  text instead of garbled bytes; a tagged table's sparse row keeps its
  cells under the right headers; text in a scaled or rotated font gets its
  true size; and a damaged or oversized PDF stops at the converter's limits
  instead of running out of memory. In Word documents, the base text of a
  phonetic guide is kept (and stays hidden when hidden), and a chart with
  gaps keeps each point with its category
  ([#1563](https://github.com/lawkitt/mdoc/issues/1563),
  [#1564](https://github.com/lawkitt/mdoc/issues/1564),
  [#1850](https://github.com/lawkitt/mdoc/issues/1850),
  [#1874](https://github.com/lawkitt/mdoc/issues/1874),
  [#1877](https://github.com/lawkitt/mdoc/issues/1877)).
