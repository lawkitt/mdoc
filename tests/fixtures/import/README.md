# Import regression corpus

Synthetic test documents, not user files; `<name>.md` beside one is its
expected Markdown. `crates/mdoc-import/src/import.rs` tests them through
mdoc's import; `crates/mdoc-import/src/resume.rs` runs the partly-scanned
and running-header PDFs through the phones' page-at-a-time import.

The corpus checks converter stability, not visual fidelity, and does not
promise exact source layout. Review every output change when updating a
fork; do not regenerate expectations blindly.

## From AnyDoc

Fixtures with no generator and no entry below are copied from MIT-licensed
[AnyDoc](https://github.com/firecrawl/anydoc) at
`76c444fd1df4df5eb824b55fd3ad144347c839a2`, from its
`tests/fixtures/{doc,docx,xls,xlsx,pdf,malformed}`. `LICENSE.anydoc` keeps
the licence and covers every AnyDoc-derived file and builder here. Expected
Markdown is upstream's `tests/snapshots` with Insta metadata removed; the
partly-scanned one is the `--skip` snapshot. Upstream's
`tests/gen_fixtures.py` and `tests/fixture-src` hold their generators and
sources.

PDFs go through the pdf-inspector fork, not AnyDoc, so PDF expectations
follow that fork. Known limit in `text.pdf.md`: the Table label comes out
as inline bold, not a heading; the table's cell text is kept.

- `handmade-nested.docx`: byte-for-byte from upstream PR 17 at
  `35f278e516471cb96841af7e8b0a0b8cdf19649b`; its generator is the
  `handmade-nested.docx` section of upstream `tests/gen_fixtures.py`. A
  single-cell wrapper renders its inner grid; the adjacent multi-cell
  nested table still flattens. The expected output keeps our base's header
  inference.
- `handmade-checkboxes.docx`: a minimal OOXML package made locally, no
  application involved; its source XML is inside the ZIP.
- `handmade-deleted-revisions.rtf`: RTF written by hand for #373, no
  application involved. Tracked deletions (a `\deleted` run, a deleted
  paragraph, an inline `\deleted`…`\deleted0` switch, a table cell's
  deleted text, a link's deleted old target, a deleted list label, and
  cells deleted with `\cldel`, one declared after its text, one with a
  footnote and one with a text box) name a made-up person; the `\revised`
  insertions, the link's new target among them, are accepted. The pinned AnyDoc drops deleted
  revisions, a field instruction's since lawkitt/anydoc#13, a `\cldel`
  cell's and a list label's since #14, and a late `\cldel`'s and a deleted
  cell's footnote since #15, and a text box in a cell since #16, so its
  expected Markdown holds no name.
- `handmade-revisions.doc`: built with `document` and `run` from upstream
  PR 174's `tests/doc_revisions.rs` at
  `96d59988d6e9f0b946d7849c1d64d80b61680502`. Recipe: deleted `Old clause`
  with `[0x00, 0x08, 1]`, inserted `New clause` with `[1, 8, 1]`, an
  ordinary space, `Ordinary strike` with `[0x37, 8, 1]`, and a plain `\r`;
  no piece modifiers.
- `handmade-hidden.{docx,rtf,doc}`: byte-for-byte from the lawkitt/anydoc
  fork at `520ae174d75e85bc8e1edc03678cdefdf5f2a126`
  (`tests/fixtures/{docx,rtf,doc}`), made by `hidden_docx`, `hidden_rtf`
  and `hidden_doc` in its `tests/gen_fixtures.py`; expected Markdown is its
  snapshots without Insta metadata. Every hidden word is `SECRET-*`.
- `hidden.{xlsx,xls,ods}` and `handmade-hidden.xlsb`: byte-for-byte from
  the lawkitt/anydoc fork at `fde0128fc83ff98caca5b37129f650ffbd688f4b`
  (`tests/fixtures/{xlsx,xls,ods,xlsb}`). The first three are LibreOffice
  conversions of its `tests/fixture-src/hidden.fods`; the XLSB, which
  LibreOffice cannot write, is built by `hidden_xlsb` in its
  `tests/gen_fixtures.py`. Each has one hidden sheet, one hidden row and
  one hidden column holding fictional names, every hidden one spelled
  `HIDDEN-*`; expected Markdown is its snapshots without Insta metadata.
- `russian-*.csv` and `western-*.csv`: byte-for-byte from the
  lawkitt/anydoc fork at `a0ee8dbf1c894ef8ede0b64e9cd5a3eb1d204119`
  (`tests/fixtures/csv`), made by `csvs` in its `tests/gen_fixtures.py`:
  the same fictional people in UTF-8, UTF-8 with a BOM, Windows-1251 and
  KOI8-R (Russian), and in UTF-8 and Windows-1252 (Western European). Each
  legacy file imports as its `*-utf8.csv` twin.
- `handmade-comments.*`: byte-for-byte from AnyDoc `5e22f0a2`'s fixtures;
  `text_annotations.pdf` from pdf-inspector `957693f5`'s (both MIT).

Broader symbol and revision edge cases stay in the AnyDoc fork's tests.

## Generated here

Each `gen_*.py` writes its fixture beside itself; its header says what the
pages hold. Run with Python 3 (standard library only):
`python3 tests/fixtures/import/gen_running_header.py`.

| Generator | Fixtures |
| --- | --- |
| `gen_hidden_content.py` | `handmade-hidden-content.docx` |
| `gen_deleted_cell.py` | `handmade-deleted-cell.docx` |
| `gen_running_header.py` | `handmade-running-header.pdf` |
| `gen_scanned_running_header.py` | `handmade-scanned-running-header.pdf` |
| `gen_sparse_page_header.py` | `handmade-sparse-page-header.pdf`, `handmade-scanned-sparse-page-header.pdf` |
| `gen_mixed_size_header.py` | `handmade-mixed-size-header.pdf`, `handmade-scanned-mixed-size-header.pdf` |
| `gen_sparse_page_closest_header.py` | `handmade-sparse-page-closest-header.pdf` |

Native-text output is deterministic. The scans are rasterized by macOS
`sips` with seeded page offsets, so only a different `sips` changes their
bytes, and they can only be regenerated on a Mac. The later generators
import `gen_scanned_running_header.py` (and the closest-header one
`gen_sparse_page_header.py`); rerunning the earlier generators with the
current shared code gives byte-identical fixtures.

`handmade-hidden-content.docx.md` holds no name because the pinned AnyDoc
reads no comment or property parts and skips `w:del` and `w:moveFrom`,
with no option to keep them. `handmade-deleted-cell.docx.md` holds none
either: since lawkitt/anydoc#13 and #14 the pinned AnyDoc leaves a table
cell deleted as a tracked change (`w:cellDel`) empty in its place, and
drops a note only deleted content references (#395), one in a deleted
cell's merged continuation since #15 (#1330).
