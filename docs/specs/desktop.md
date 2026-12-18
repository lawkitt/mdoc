# Desktop

Rules of the macOS and Windows app that the code can't show; headless
renders show the screens. Terms are in
[CONTEXT.md](../../CONTEXT.md).

## Scope

- Imported documents, Markdown, review state, Source Originals, Projects and AI
  Replies live in mdoc's encrypted Vault ([ADR 0125](../adr/0125-unified-encrypted-vault-and-projects.md))
  and autosave, with no save prompt.
- Opening a `.md` imports a copy like any other format; nothing is edited in
  place on disk, and `Export…` writes standard UTF-8 Markdown.
- Replace known names in clipboard creates no document.
- The editor renders standard Markdown only: wiki links, `#tags`,
  `key:: value` properties, block references and embeds show as plain text.
  There are no PDF highlight tools.
- mdoc's find index is its own; never copy Zed (GPL) source into the MIT
  crates.
- Spelling gives the same result on every platform.

## Shell

- The left sidebar is a stable Vault tree (Search, Home, Projects, Unfiled) and
  the only document navigation: no tab bar and no open or closed state,
  because every sidebar failure in the 2026-11 audit came from that split.
- Recently viewed documents keep their undo and scroll; `⌃Tab` switches by
  recency.
- Projects start collapsed and remember their expansion; Unfiled shows its 7
  most recent and Show all.
- The Project page uses three segments (`Documents` · `Replies` · `Names`) so
  identity lists never crowd out working documents.
- The document header holds one primary action at a time; there is no
  stepper.
- Every header and ⋯ action is also in the palette and the menu bar.
- Nothing rests over the text: floating controls hide or move clear of it.
- Expected limitations are not notices.
- Unfiled lists the newest import first and a Project its documents by title,
  so a row never moves while its document is edited.
- A document, a Project and a reply each have one menu, the same from its
  ⋯ and its row's right-click (#1431): an icon on every row, the
  destructive row last and red. Text actions list only for the shown
  document; another offers Open. The row stays marked while it is open.
- Only Unfiled documents delete, and Delete always asks first; a
  Project's document shows it dimmed, with Move it to Unfiled first.
- Dragging a document row onto a Project or Unfiled moves it; files dropped
  on a Project row import into it, anywhere else into Unfiled.
- The 8 most recently viewed documents stay live; a ninth evicts the oldest
  once saved. Close (`⌘W`) shows Home and keeps the
  window and the view.
- Settings is a page (#1430); Esc and Back restore focus.
- Detection sensitivity has three steps.
- A hidden sidebar leaves no rail.
- The Original's one bar holds page, zoom and find; the rest is in ⋯.
- For AI's line leads with its state.
- Interface text size scales the app's text, not the document's.

## Documents

- Open, drop, paste and New each make an Unfiled document, or one in the
  Project they were started from; a New or paste becomes one at its first
  keystroke, and an empty New is dropped when left.
- A repeated import asks once per open, with Open Existing as the default;
  the same bytes twice in one open import once.
- Export text starts in the folder of the last file imported or exported
  in this run, else Documents, never the working directory.
- Move to New Project works for any Vault document. A move clears the review,
  so the moved document scans again, and its toast offers Undo for 10 s.
  The new Project's name is then ready to edit; Esc keeps it.
- A document menu's Move to…, Share's Move to Project… and the Project
  menu open one move menu: every Project (eight show, the rest scroll) and
  Unfiled, where it is now ticked and off, then New Project. Ask on an
  Unfiled document offers the shared Project first, then a new one.
- New Project asks for a name, trimmed and numbered when taken, as on the
  phones, and opens the empty Project's page once it is written.
- An empty Project's delete asks Delete or Cancel; a non-empty one adds Move
  to Unfiled and Delete Documents.
- The Project page opens on `Documents`; Replies list newest first, and the
  Names search is always shown. Segments have no shortcuts.
- `Documents` shows cards or a list, one choice for every Project, saved
  with the session. Both show title, type, status and day. The status says
  "Reviewed", not "Ready": whether a document may leave is checked when it
  leaves. Move to Unfiled is in a member's menu. Text previews wait for
  their opt-in (#1879).
- Notes are an Inspector tab beside Review and Share, saved as typing
  pauses and on close.

## Replies

- A reply pasted into the reply box or by Paste AI Reply is saved once it
  settles, titled "Reply to <document title>". An edit in the box replaces it,
  clearing keeps it, and a reopened document's box is empty.
- The Reply page is read-only and rebuilt from the Vault each time it shows,
  so a move, merge or forget shows at once. Replies are not renamed, and
  Delete reply asks first.
- Promote to Document opens the new document, whose header reads "From AI
  reply" until the reply is deleted.

## Home and search

- Home is the library under Add: Continue, Projects as folder cards (two
  rows, then Show all), Unfiled documents as cards. An empty Vault shows the
  drop zone; a locked one, Unlock.
- A fresh profile opens on two welcome pages (#1437): the Keychain step,
  then the model. The sample Project never needs review; Remove sample
  deletes it whole, for good.
- Continue shows documents needing review and replies saved this week,
  newest first, three rows. Same-titled rows show their format. A document
  needs review until it is saved
  Ready, or while a live view has proposals; one kept from AI never does.
- The palette searches titles and Project names from the manifest; every
  query word must match. Title prefixes rank first, then word starts, then
  any title match, then a match through the Project's name.

## Recovery and the shelf

- Show Recovery Key reads the key on click only and forgets it on Hide,
  another category or closing Settings.
- One recovery-key nudge follows the first Project; Not Now or showing the
  key ends it.
- The shelf lists open documents with applied aliases first, then stored
  ones, newest first, up to 8. A row is ready only after the outbound check,
  and reads "Checking names" while a write is pending.
- An Unfiled document with a Keep shows on the shelf under its share name,
  with no preview: either could show the kept text.

## Updates

- The update check runs at launch and on a user action, never periodically,
  and never blocks startup.
- Nothing downloads until the user clicks Download and install.
- mdoc never restarts unasked; Restart to update goes through the ordinary
  quit and its prompts.

## Review

- The responsibility line "Check for anything missed before sharing."
  stays beside Replace; no surface claims the text is safe to share.
- Category colour never encodes state, and blue means only "replaced".
- A name's line says its state: dotted for needs review, one blue hairline
  for replaced (none in For AI, where the alias shows), none for kept. Its
  tip says only the state.
- The name card (336 pt, no tail) shows the whole wording, the category
  and state, "Place n of N", the scope, and the alias as a button with
  whose name it stands for. Its footer is Keep · Replace, Review again ·
  Keep, or Review again · Replace; Replace is the only filled button and
  carries no count. Keeping in several places asks first. Esc puts the
  caret after the name.
- Category menus show a dot per row in four groups and no alias numbers.
  The alias menu lists New alias, the current name ticked, its category's
  names by their fullest wording, then Other categories.

## Platform

- The shelf's native patches live in `vendor/gpui-platform-macos`, each listed
  in its `MDOC-PATCH.md`. The app crate's only Objective-C calls are the
  companion window's (`apps/desktop/src/ai/companion/`), through `objc2`, because GPUI has
  no call for a window's sharing type.
- GPUI upkeep: `just gpui-upstream` reports the locked and candidate
  families, upstream changes and the patches to re-port or retire. Read it
  weekly; decide an upgrade monthly or for a relevant fix, in its own PR
  through the checks it lists.

## Focus and theme

- Every control is reachable and activated by keyboard alone on both
  platforms, without a screen reader or Full Keyboard Access.
- Text reaches 4.5:1 and essential non-text 3:1 on every ground it is drawn
  on, in both themes; a new colour joins `style::contrast_tests` in the same
  change.
- Animation honours Reduce Motion and refreshes at most 30 fps.
