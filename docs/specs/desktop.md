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
- Markdown's symbols never show; only math shows its source. A click on a link
  shows its address; ⌘-click opens it.
- mdoc's find index is its own; never copy Zed (GPL) source into the MIT
  crates.
- Spelling gives the same result on every platform.

## Shell

- The sidebar's Vault tree is the only document navigation. No tab bar
  or separate open state. Recently viewed documents retain undo and scroll.
  `⌃Tab` switches by recency.
- Projects start collapsed and remember expansion. Unfiled shows the
  latest 7 and Show all.
- Project pages separate Documents, Replies and Names.
- Copy for AI copies once. Ask AI always requires choosing an app.
- Every header and ⋯ action also appears in the palette and menu bar.
- Only temporary Library and Outline cover text, without dimming or reflow.
  Selection, outside press, Escape or pinning ends the overlay.
- The sidebar remembers width and expanded or compact choice. It folds to
  the rail, then hides for reading space. Focus hides both panels.
- Navigation preserves AI access. Deliveries outlast sharing.
- Unfiled lists the newest import first and a Project its documents by title,
  so a row never moves while its document is edited.
- A document, a Project and a reply each have one menu, the same from its
  ⋯ and its row's right-click (#1431): an icon on every row, the
  destructive row last and red. Text actions list only for the shown
  document; another offers Open. The row stays marked while it is open.
- Only Unfiled documents delete, and Delete always asks first; a
  Project's document shows it dimmed, with Move it to Unfiled first.
- Drop documents on Projects or Unfiled to move them. Drop files to
  import into Unfiled or onto a specific Project. Holding files over
  Projects reveals destinations and requires a Project row.
- The 8 most recently viewed documents stay live; a ninth evicts the oldest
  once saved. Close (`⌘W`) shows Home and keeps the
  window and the view.
- Settings is a page (#1430); Esc and Back restore focus.
- The Original's one bar holds page, zoom and find; the rest is in ⋯.
- Views compare only on purpose; without room, a line says how to get it
  until a view is chosen.
  The Original alone has no panel.
- For AI leads with its state.
- Interface text size scales the app's text, not the document's.

## Documents

- Open, drop, paste and New each make an Unfiled document, or one in the
  Project they were started from; a New or paste becomes one at its first
  keystroke, and an empty New is dropped when left.
- A repeated import asks once per open, with Open Existing as the default;
  the same bytes twice in one open import once.
- Export text starts in the folder of the last file imported or exported
  in this run, else Documents, never the working directory.
- Any Vault document can start a Project.
- Toasts float bottom centre for 4s (6s with Undo). Identical plain results
  merge per source.
- Document and Project move menus list every Project and Unfiled
  (current location checked and disabled), then New Project. For Unfiled,
  Ask offers the shared Project first, then a new one.
- New Project asks for a name, trimmed and numbered when taken, as on the
  phones, and opens the empty Project's page once it is written.
- An empty Project's delete asks Delete or Cancel; a non-empty one adds Move
  to Unfiled and Delete Documents.
- The Project page opens on `Documents`; Replies list newest first.
- `Names` shows the list beside the details of the name chosen in it. A
  narrow window folds the sidebar first, then shows one of them at a time.
  The list has no actions; joined names are one line of it.
- The Names search finds a name by its words, all its spellings and its
  aliases, also those of names joined with it. Exact matches come first,
  and a second line says what was found where the first doesn't show it.
- The details count places as the documents were last saved. Their sentences
  are read when a name is chosen, never logged and never kept.
- `Documents` shows cards or a list, one choice for every Project, saved
  with the session. Both show title, type, status and day. The status says
  "Reviewed", not "Ready": whether a document may leave is checked when it
  leaves. Move to Unfiled is in a member's menu. Text previews wait for
  their opt-in (#1879).
- Inspector tabs are Review, Replies and Notes. Notes autosave on pause
  and close. AI never receives them.

## Replies

- Replies lists saved answers by their first words. With applied aliases,
  Paste AI Reply comes first. Document warnings link to Review.
- Paste AI Reply saves "Reply to <document title>" and opens its page,
  which links to the document and says when nothing was copied.
- Clicking a name, or arrows and Return, changes only that reply.
- The Reply page is read-only and rebuilt each time it shows,
  so a move, merge or forget shows at once. Replies are not renamed.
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
  query word must match. Title prefixes rank first, then word starts, any
  title match, a match through the Project's name.
  Then commands; one the query starts goes first.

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
  quit.

## Review

- Keep “Check for anything missed before sharing.” beside Replace.
  No surface claims the text is safe to share.
- Review numbers places in document order. In For AI, place excerpts,
  their tips and spoken labels mask unreplaced names and never restore
  originals.
- Review’s name headers and possible-match row (seen and spoken), the
  name card and the on-page alias hover tip (“Original: …”) show
  originals only on this computer.
- Category colour carries no state. A dotted line needs review, blue
  means replaced (alias instead in For AI), none means kept. Tips give state.
- The 336 pt card scrolls into view, sparing its cell. Wording, position,
  category and state precede scope and alias. Keep or Review again and
  Replace stay visible. Only Replace is filled. Esc returns to text or list.
- Keeping several places asks first. The alias menu lists New alias,
  the current name ticked, fullest category names, then Other categories.
- Left and Right switch inspector tabs. Down enters active Review.

## Platform

- The shelf's native patches live in `vendor/gpui-platform-macos`, each listed
  in its `MDOC-PATCH.md`. The app crate's only Objective-C calls are the
  companion window's (`apps/desktop/src/ai/companion/`), through `objc2`, because GPUI has
  no call for a window's sharing type.
- GPUI upkeep: `just gpui-upstream` reports the locked and candidate
  families, upstream changes and the patches to re-port or retire. Read it
  weekly; upgrade monthly or for a fix, in its own PR.

## Focus and theme

- Every control is reachable and activated by keyboard alone on both
  platforms, without a screen reader or Full Keyboard Access. ⌘J goes
  to the Review list. ⇧F10 (⌃↩, Menu) opens the right-click menu at the caret.
- Text reaches 4.5:1 and essential non-text 3:1 on every ground it is drawn
  on, in both themes; a new colour joins `style::contrast_tests`.
- Animation honours Reduce Motion and refreshes at most 30 fps.
