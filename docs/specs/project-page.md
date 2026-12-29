# Project page

Rules of the macOS and Windows app's Project page that the code can't show.
What a name is: [Names](names.md). The rest of the app: [Desktop](desktop.md).

- The page opens on `Documents`; Replies list newest first. The header stays
  on every tab.
- Scan settings counts for the next scans only and undoes the last change
  while it is open. The categories are the Project's; the phrases are those
  of Settings and are changed there. An "always" phrase waits while its
  category is off.
- Back and Forward show the page as it was left, with its tab, search,
  chosen name and scroll. This is kept in memory, without the sentences.
- `Documents` shows cards or a list, one choice for every Project, saved
  with the session. Both show title, type, status and day. The status says
  "Reviewed", not "Ready": whether a document may leave is checked when it
  leaves. Move to Unfiled is in a member's menu. Text previews wait for
  their opt-in (#1879).

## Names

- The tab shows the list beside the details of the name chosen in it. A
  narrow window folds the sidebar first, then shows one of them at a time.
  The list has no actions; joined names are one line of it.
- The Names search finds a name by its words, all its spellings and its
  aliases, also those of names joined with it. Exact matches come first,
  and a second line says what was found where the first doesn't show it.
- The details count places as the documents were last saved. Their sentences
  are read when a name is chosen, never logged and never kept.
- A sentence opens its document at that place, found by the place's id: once
  it is gone, mdoc says so and shows no other place with the same words.
