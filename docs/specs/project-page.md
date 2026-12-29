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
- Names that stand in no document are one group at the end, closed at first.
- The details count places as the documents were last saved. Their sentences
  are read when a name is chosen, never logged and never kept.
- A sentence opens its document at that place, found by the place's id: once
  it is gone, mdoc says so and shows no other place with the same words.

## May be the same

- What mdoc asks about is the rule of [Names](names.md); it never joins two
  names by itself, and shows everybody who fits with nobody chosen in
  advance.
- The question is on the Names page, and in Review in the name's card, before
  Replace and after it. Neither Replace nor Copy waits for an answer: without
  one the name has its own alias.
- `Same person` joins the two in every document they stand in; the fuller name keeps its
  alias. `Separate` takes it back. Where the two still wait for Replace in the
  open document, they are replaced first, and nothing else is.
- An open document counts as it is now, not as it was last saved.
- `Not the same` is kept for the pair in the Project, and the pair is not
  asked about again. Before Replace the pair waits in the open document until
  both names have a number; closing the document first brings the question
  back once.
- `Later` keeps nothing: the question stays in the list.
- Where two people have the name, an answer counts only for the documents it
  stands in, and mdoc says so: the message names the paper. A line of the list
  names the paper where its words are asked about more than once.
- The answers that mean nobody stay in view under the people who fit. Of more
  than eight, a search finds one; `None of them` still means all.
- Half a second after an answer the next question takes none, so that a
  double click or a held key answers one question only.
- `Same as…` compares any two names of one category that mdoc did not ask
  about. It joins nothing before the answer.
