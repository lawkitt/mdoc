# Product media

## README

The fictional [services agreement](Services%20Agreement.md) expands the
opening sentence of the [detection corpus](../../tests/fixtures/pseudonymization/corpus.json)
example `en-contract` into a commercial lease review. The [wide](../images/round-trip.svg)
and [narrow](../images/round-trip-mobile.svg) illustrations show the appointment
and a sample answer to “Who represents whom?”

The [light](../images/names-light.png) and [dark](../images/names-dark.png)
views preview the 0.5.0 desktop design on macOS at
[e9320398](https://github.com/lawkitt/mdoc/commit/e9320398d882ae8367620eed20a01c95cb1d6a70).
A temporary headless scene supplied the proposed replacements. The screenshots
illustrate review and make no claim about detection accuracy.

To recreate the view, open the agreement at 1200 × 824 points with **Outline**
on the left and **Names** on the right. Mark each occurrence of the three people,
two organizations, two addresses, two phone numbers and two email addresses.
Leave the dates and fee as written. Capture the top of the document in both
themes before replacing the 11 entries in 27 places.

### Comparing the original and the AI copy

The 0.5.0 preview uses the shorter fictional agreement in the macOS
[`before-after` scene](https://github.com/lawkitt/mdoc/blob/17a3745d039b604904c80fd15989353da8363123/apps/desktop/src/workspace/headless_renders/review.rs#L283-L297).
It shares the opening sentence with the walkthrough. The scene uses five
distinct aliases in six places, leaving the fee and deadline visible. The document
and the note to the AI stay in English as the interface language changes.

| Interface | Light | Dark |
| --- | --- | --- |
| Русский | [Russian](../images/compare-ru-light.webp) | [Russian](../images/compare-ru-dark.webp) |
| 日本語 | [Japanese](../images/compare-ja-light.webp) | [Japanese](../images/compare-ja-dark.webp) |

For each theme, the headless preview selected `ru` and `ja` in turn and
captured the comparison at 2200 × 1520 pixels. Each lossless WebP keeps
the top 960 pixels from x = 482 to the right edge, excluding the sidebar
and empty space below the text.

## Earlier gallery and films

The [films](https://lawkitt.com/mdoc/#demo-title) and these captures show
mdoc 0.1.0-beta.11. See the [original media plan](https://github.com/lawkitt/mdoc/blob/f368e436cd2d3e70789d51879b9f54f379900e1e/docs/design/readme-media-v2.md).

| Capture | Light | Dark |
| --- | --- | --- |
| From a letter to a restored reply (20 s loop) | [Light](../images/hero-light.webp) | [Dark](../images/hero-dark.webp) |
| Scanned opinion beside recognized Markdown | [Light](../images/ocr-light.png) | [Dark](../images/ocr-dark.png) |
| Review of a letter before claim | [Light](../images/review-light.png) | [Dark](../images/review-dark.png) |
| Original and pseudonymized text | [Light](../images/compare-light.png) | [Dark](../images/compare-dark.png) |
| Restored reply | [Light](../images/restore-light.png) | [Dark](../images/restore-dark.png) |

### Inputs

- **Letter before claim** — a fictional pre-action letter (people, companies,
  addresses, a phone number, emails, an IBAN). Its address in Southampton is a
  deliberate detector miss, added by hand during review. Sources and the
  alias-only AI reply live in lawkitt/web `videos/mdoc/fixture/`.
- *Brown v. Board of Education*, 347 U.S. 483 (1954), first page of the public
  domain slip opinion, for the OCR capture.
- [Settlement agreement.md](Settlement%20agreement.md) and its
  [.docx](Settlement%20agreement.docx) (`python3 make-demo-docx.py`, needs
  `python-docx`) — a fictional UK settlement with hard cases ("Ms Bennett",
  "Maya", "Mia", a second Bennett). It illustrates a shared-surname issue in 0.1.0-beta.11.
- [Соглашение об урегулировании.md](Соглашение%20об%20урегулировании.md) and
  its [.docx](Соглашение%20об%20урегулировании.docx)
  (`python3 make-demo-docx.py "Соглашение об урегулировании.md"`) — its Russian
  counterpart with patronymics, inflected surnames ("Павловой", "Павлову М. С.")
  and a husband sharing the surname. Both demos are the inputs of the captured
  AI replies in [tests/fixtures/restore](../../tests/fixtures/restore/README.md)
  ([ADR 0056](https://github.com/lawkitt/mdoc/blob/0aaf8f706e754d8b4c9ad905305b7bac194218a1/docs/adr/0056-captured-ai-reply-fixtures.md)).

All people, companies, addresses and numbers are invented; phone numbers are in
Ofcom's drama range and emails use `.example` domains.

### Reproduce

From a lawkitt/web checkout, with this release installed in `/Applications`:

```sh
videos/mdoc/capture/all.sh
```

It runs mdoc in an isolated profile (your own session and Vault are untouched),
drives the window, and writes stills, clips and films. The gallery files are the
`review`, `restore`, `compare` and `court-ocr` stills resized to 2000 px, and the
`detect,popup,apply,chat,restore` cut encoded as WebP (1280 px, 12 fps,
`img2webp -lossy -q 72`). After a UI change, update control positions in
`videos/mdoc/capture/ui.env` (see that repository's `videos/mdoc/README.md`).

### Capture checklist

1. Use the current release build, not a development build.
2. Window 1440 × 900 for every capture, focused (traffic lights visible),
   sidebar open with only the demo tabs.
3. Capture each view in light and dark (the session sets mdoc's theme).
4. No notice badge, no update card, no spelling marks, no floating control over
   text; pointer outside the window. The unsaved-changes dot appears only once a
   document has really been edited (after OCR or Apply).
5. Do not retouch or composite UI or document text.
6. For the restore capture, use a short reply written with the aliases (for
   example a summary of the letter and next steps), pasted with
   **Paste AI Response**.

Detection can miss identifiers. These captures are demonstrations, not
detector-quality benchmarks.
