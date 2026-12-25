# Privacy and network

Your documents never leave your computer. Opening, converting, recognizing and
pseudonymizing all run locally. mdoc keeps what you import until you delete
it: each document, its original file and its replacements, encrypted in the
Vault under a key the macOS Keychain or Windows data protection holds.
Settings › Vault › Show Recovery Key shows that key as a recovery key, with
no Copy button, and mdoc never writes it to a plain file; keep it to open the
Vault on a new computer. A document's notes stay on your computer: Copy for AI
and Share never include them. mdoc goes online only for:

- **Model downloads**, after you approve them: the ONNX Runtime from NuGet,
  Microsoft's package site, the PDF library and the text recognition models from
  GitHub, and the pseudonymization model from Hugging Face. Each file is checked
  against a pinned SHA-256 digest. After that mdoc works offline.
- **The update check** at startup: one anonymous request to the GitHub Releases
  API, carrying no document data. A dot on the Settings button and a banner
  tell you when a newer release exists. Turn the check off in
  **Settings → Updates**.
- **Updates**, only after you click **Download and install** (macOS): the new
  version's disk image from GitHub, checked against the release's `SHA256SUMS`
  and required to carry the mdoc developer's Apple signature. It replaces the
  installed app when you restart or quit mdoc. On Windows mdoc never downloads
  updates; **View release** opens the release page.

mdoc switches off the telemetry of the ONNX Runtime, the Microsoft library it
uses to find names and recognize text.

Text reaches an AI tool only when you paste it there yourself, or when an AI
app reads it through the [AI connector](#ai-connector-preview), and that tool's
own data terms then apply. When a document's text leaves, mdoc keeps a record
in the Vault of the aliases it carried and whom each stood for, never the text,
a title or a time. A reply restores those names and no others: an alias no
record carried names no one. These leave no record, so a reply to them alone
restores no name: **Replace names** in the menu bar shelf with a Project's
names, Export Project, the document's label in a link **Ask** opens, the list
of documents a connected AI app reads, and a copy by hand whose record could
not be saved.

Deleting a document deletes its records. A Project keeps its own copy of those
made in it until you delete the Project; the copies for documents that are in
another Project by then go on to that one.

When mdoc stops on an error it can record (a panic in its own code), it offers
a masked crash report at the next launch and sends it only if you choose to. On Windows, mdoc keeps itself
out of Windows Error Reporting, so a crash files nothing with Microsoft.

> [!WARNING]
> Pseudonymization finds most identifying details, not all of them. Dates,
> amounts and context are not replaced and may still identify the parties.
> Review the whole document before you share it; mdoc does not guarantee that
> the result is anonymous.

## AI connector (preview)

Settings › AI connector › **AI connector (preview)** is off by default. With
it off, nothing listens and no AI app can reach mdoc. With it on, Claude
Desktop or ChatGPT's desktop app can read from mdoc through the `mdoc-mcp`
connector, on your computer. Settings › AI connector adds it to Claude
Desktop, or to ChatGPT, where only Work threads call it and Codex reads the
same setting.

- **One Project at a time.** An AI app reads only the AI project: the one
  Project you share, from the sidebar, a Project page, Ask, or the card mdoc
  shows when an AI app asks. Nothing is shared when mdoc starts, moving
  between documents never changes what is shared, and **Stop sharing** ends
  it.
- **What a connected AI app can read:** the shared Project's documents,
  each by a label (the first heading of its reviewed text, or "Document
  N", never its title), with their size and whether each is Ready; a Ready
  document's text, with aliases in place of the names you replaced; and,
  for a document that isn't Ready, only that it needs review. Each read
  checks the document against its Project's names again: a name it knows,
  in capitals or replaced only in part too, leaves written out only where
  you marked it Not a name, as with every other exit.
- **What it never gets:** original files, the replacement mapping, restored
  replies, notes, documents excluded from AI, other Projects or Unfiled
  documents. A name that detection and your review both missed stays in
  the text and its heading, and can reach the app, as with Copy for AI.
- **Ask** opens the AI app with a prompt naming the document by its label
  and id; nothing is sent until you send it.
- **Replies:** an AI app can deliver its answer as an AI reply of the shared
  Project or as a new document. mdoc restores the names on your computer,
  and nothing restored goes back to the app.
- **AI activity:** each read of a document's text and each delivery is
  recorded in the Vault with the app and the time, on the Project page's AI
  activity list. Listing the documents and their labels is not recorded.
- **Programs running as you can read the same.** The connector listens on a
  socket (macOS) or named pipe (Windows) that only your user account can
  open, with no password. Any program running under your account can
  connect to it and read what a connected AI app can. Stop sharing, or turn
  the preview off, when you aren't using it.
- **Notifications** name only the AI app and the document's label.
- **The companion window** (macOS) floats over other apps and shows the
  latest reply with real names. It asks macOS to keep it out of screenshots
  and screen sharing, which some capture tools ignore, so the reply shows
  only while the pointer is over it.

## iPhone and iPad

The iOS app ([ADR 0085](adr/0085-mobile-apps.md)) collects no data: no
account, no analytics, no tracking. Its App Store privacy label is "Data
Not Collected", and this section is its privacy policy.

- **Network:** only the model downloads you start: text recognition from
  GitHub and the name detector from Hugging Face, each checked against a
  pinned SHA-256 digest. On cellular mdoc asks first. There is no update
  check; the App Store updates the app.
- **On the phone:** mdoc keeps what you import until you delete it:
  documents, their originals and Projects, encrypted in the Vault in mdoc's
  own storage, which iCloud and device backups exclude, as they do models.
  The Vault is unreadable while the phone is locked, and its key never
  leaves this device. A new phone starts empty.
- **Sharing:** text leaves mdoc only when you share or copy it, and then
  with aliases in place of the names you replaced.
- **Shortcuts (preview):** with Settings › AI connector (preview) on,
  Pseudonymize text adds its text as a new document and opens it for
  review; it returns no text, so nothing leaves that you have not
  reviewed. Restore text saves nothing; its output, with the real names,
  goes wherever the shortcut sends it next. With no Project chosen, it
  asks only when the text seems to come from one Project, and restores once
  you confirm it; otherwise it restores nothing. The question, in Shortcuts
  or Siri, shows that Project's name, its number of documents and when it
  was created, never a document's title.
- **Crash reports** stay on the phone and show at the next launch. Beta
  testers may also send crash reports and feedback through Apple's
  TestFlight, under TestFlight's terms; never attach client documents.

## Limitations

- **Copy text** copies the current text, including unsaved edits.
- The pseudonymization detector misses some details, especially in Russian text
  and in hidden parts of a source document; see the
  [qualification results](../tests/fixtures/pseudonymization/README.md).
- A name that mdoc knows, written right beside Japanese, Chinese, Korean,
  Thai or Arabic letters with no space or punctuation between, can go
  unnoticed and leave with the text; check such documents by eye.
- Recognition can misread characters and does not read handwriting; check names
  and figures against the original. See the
  [recognition notes](../tests/fixtures/ocr-qualification/README.md).
- Find, selection and Copy in the Original leave out text under a
  redaction mark or an opaque box and text drawn invisibly, but a cover
  that is not a rectangle, a pattern or a blended paint is not read as one;
  check such a page by eye. Where a mark covers only part of a word, such
  as a number joined to its label, the letters it covers are left out. Invisible OCR text counts
  only where the page shows ink, and is only as right as the app that
  recognized it.
- A line of text whose drawing moves the pen back past itself at its end,
  and that sits beside a cover but not under it, stays findable and
  copyable in the Original even though the Markdown leaves it out.
- On desktop, a copy from the Original is the file's own text, names
  included: mdoc marks it as it marks a restored reply unless the Markdown
  holds the same words clean, as many times as the file does. Its text comes in the order the file draws
  it, a header or footer drawn out of place moved to its edge of the page,
  which can still differ from the order you read the page (columns,
  stamps).
- Images inside Word files are not recognized; only PDFs are.
- Embedded images are not carried into the Markdown, and complex tables may
  need correction.
- Text recognition and pseudonymization run on Apple silicon Macs and Windows
  x64 only. Intel Macs, Windows on ARM and Linux can
  [build mdoc from source](development.md#build-from-source) and read documents
  with built-in text.

What is planned next is in the [roadmap](../ROADMAP.md).
