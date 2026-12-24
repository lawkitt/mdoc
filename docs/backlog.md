# Backlog

Ideas, not plans: one line each, at most 30 words, at most 50 lines; a new
one goes at the end of its list. A grill or the maintainer turns a line into
an `item` issue and deletes it ([Roadmap upkeep](development.md#roadmap-upkeep)).

## Ideas

- **Detection:** phone numbers found by rules, before the name finder is installed and on phones below its floor.
- **Detection:** public real documents as fixtures, each with a licence check, which loosens the CC0-only rule.
- **Detection:** outside document sets with manifests and a verifying fetch, scored in the eval harnesses, with a per-country ID table ([#916](https://github.com/lawkitt/mdoc/issues/916)).
- **Detection:** hint that a Latin and a Cyrillic spelling ("Ivanov", "Иванов") may be one identity.
- **Detection:** the next language, picked by demand and priced as a model, patterns, spelling and qualification.
- **Restore:** suggest a Russian name's inflected form, one click to accept, after measuring how often replies need it.
- **OCR:** Apple Vision and Windows OCR as the no-download default where they beat PP-OCR, and as a second opinion on its lines.
- **OCR:** recover page structure on clean scans, in the forks.
- **Import:** QR contents from images in PDF and Word files; for scans, re-measure `rxing` on 20 real codes first.
- **Import:** e-mail threads (`.eml`, `.msg`) with their attachments as documents of one Project.
- **Import:** replace a whole spreadsheet column with one alias per distinct value.
- **Import:** a PDF text box whose text is only drawn is read or counted, so nothing is left out silently.
- **Import:** damaged, locked and all-scanned files' cards offer the right next step (2026-10-31 survey, U18).
- **Import:** secure keyboard entry while desktop's password field has focus.
- **Comments:** opt-in comments in Copy for AI, pseudonymized with the same mapping ([#927](https://github.com/lawkitt/mdoc/issues/927)).
- **Vault:** a move keeps a document Ready when it was Ready before the move and the move proposed nothing new ([#1292](https://github.com/lawkitt/mdoc/issues/1292)).
- **Vault:** pin a Project; its record's field and the pinned-first order exist on every platform.
- **Desktop:** Fix the words, which replaces a found name's wording everywhere and keeps its identity.
- **Desktop:** the phone's reveal rule, in which only the span under the caret shows its Markdown markers.
- **Desktop:** system-wide hotkeys for Replace Known Names in Clipboard, Restore Clipboard and the shelf, and Open at login.
- **Desktop:** a localized UI, Russian first; decide first who words the strings that cross FFI.
- **Desktop:** the spell checker skips names, mentions and aliases, so "Маришей" gets no underline.
- **Desktop:** Word export of a restored reply, a delivered document or any export, with no original file involved; `wordcraft-validate` checks the output.
- **Desktop:** drag a document row out of the Windows companion ([#1260](https://github.com/lawkitt/mdoc/issues/1260)).
- **Connector:** a call that waits for review, once every host allows more than a minute per tool call.
- **Personal:** type values into another app's form, fill PDF forms, watermark copies, expiry reminders ([#1165](https://github.com/lawkitt/mdoc/issues/1165), Later).
- **Integrations:** a browser companion that restores replies inside the AI chat page.
- **Integrations:** a Word add-in that talks to the local app.
- **Product:** firm-managed settings that lock categories, require review or set the model, with an audit log.
- **Product:** what a paid tier would hold, or whether mdoc stays free.
- **Product:** Linux builds, priced with packaging, keyring, runtimes and CI.
- **Mobile:** peek at the originals, and a view of the text as the AI sees it.
- **Mobile:** Start offers to restore a reply whose aliases match, through the system paste button.
- **Mobile:** a plain cover in the app switcher and an opt-in Face ID or biometric lock.
- **Mobile:** text shared from any app becomes a document; Android's selection menu too.
- **Mobile:** remove documents after 30 or 90 days, keeping Projects so replies still restore.
- **Mobile:** iPad as a work surface: drop files in, drag text to an AI app and back, two windows.
- **Mobile:** the Original opens at the caret's page, and found names are boxed on scans if OCR keeps word boxes.
- **Mobile:** one line above Copy for AI lists the names kept as they are.
- **Mobile:** drag a selection out, following the copy menu's three states ([#1209](https://github.com/lawkitt/mdoc/issues/1209)).
- **Android:** rendered Markdown as on iOS ([#569](https://github.com/lawkitt/mdoc/issues/569)), then editing by ADR 0109's rules, with `scan_edits` at Done.
- **Android:** iOS's review bar and UI system with Material conventions, and US spelling.
- **Tooling:** release runs reuse `main`'s CI, a cheaper release profile, and `smoke-update` against a draft release.
- **Tooling:** GUI checks by agents: shared helpers, a throwaway keychain, covered windows that keep rendering.
- **iOS:** the Original's selection menu offers one marked Copy, without Share, Look Up or Translate ([#1557](https://github.com/lawkitt/mdoc/issues/1557)).
- **Android:** select and copy in the Original, which needs a text layer `PdfRenderer` lacks ([#1557](https://github.com/lawkitt/mdoc/issues/1557)).
- **Restore:** a copy for AI never gives someone else an alias an earlier copy of a moved document carried, so later replies to it stay resolvable ([#1809](https://github.com/lawkitt/mdoc/issues/1809)).
- **Restore:** a Who is naming an alias no name holds reserves it for that name, as an earlier alias, so no one else takes it later ([#1826](https://github.com/lawkitt/mdoc/issues/1826)).

## Deferred

Each waits for what it names.

- An accessibility pass beyond labels: when a user asks or a buyer needs it, Windows caption buttons included ([its scope](https://github.com/lawkitt/mdoc/blob/fec97fe4/ROADMAP.md#later)).
- The vision layer and what stands on it (warnings, stand-ins, a redacted original): when a rerun passes [#911](https://github.com/lawkitt/mdoc/issues/911)'s bars.
- Device transfer across networks (`iroh`): after the local transfer, and only through a relay mdoc runs or pays for.
- Pseudonymized DOCX and PDF export, and restoring into DOCX: grilled and deferred on 2026-10-31 ([record](https://github.com/lawkitt/mdoc/blob/0aaf8f706e754d8b4c9ad905305b7bac194218a1/docs/design/docx-export-grill-2026-10-31.md)); pdfcraft's `redact`, with its refusals, is the reference ([#1557](https://github.com/lawkitt/mdoc/issues/1557)).
- An audit journal, a compliance report of replacements and a re-identification hint: with firm-managed settings.
- A Vault passphrase on top of the OS keyring, and sharing a key: need their own design.
- A cross-Project dictionary, forgetting originals on purpose and stronger anonymization claims: need their own design.
- Numerical targets for outgoing EN and RU legal text: agreed from baselines on a larger holdout.
- Bulk conversion beyond lazy multi-file opening: needs its own design.
- Online formatting or OCR repair: needs provider, credentials, trust and review decisions.
- Extra recognizers, full PII engines and source or page references: when a concrete workflow qualifies.
- Dynamic XFA forms: when three real legal XFA PDFs are found in public sources.
- An all-users `.msi`: when an admin or buyer asks.
- A fresh probe round scored once, then a structure check on unlabelled bank and tax values and petrovich's name rules: when recognition work resumes ([#1470](https://github.com/lawkitt/mdoc/issues/1470)).
- The address-label spike and the GLiNER2 fine-tune spike: after the fresh probe round's score ([#1470](https://github.com/lawkitt/mdoc/issues/1470)).
- An "Also check" review tier, ORG as a leaking category and an ADR replacing 0092: after the two recognition spikes report ([#1470](https://github.com/lawkitt/mdoc/issues/1470)).
- wordcraft's layout in place of docxide-pdf for the Original: when docxide stalls, tracked-change DOCX should show, or `wordcraft-cli render` beats it on the preview fixtures ([#1557](https://github.com/lawkitt/mdoc/issues/1557)).
- A known name right beside Japanese, Chinese, Korean, Thai or Arabic letters: when mdoc takes up a language in those scripts ([#2082](https://github.com/lawkitt/mdoc/issues/2082)).
