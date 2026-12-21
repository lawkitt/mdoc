# Names: what a document stores

A saved review keeps positions and references
([#1527](https://github.com/lawkitt/mdoc/issues/1527), Decision 33). The
table and the door are in [names.md](names.md); what a reply stores is in
[names-replies.md](names-replies.md).

## The saved review

The types are in `crates/mdoc-pii/src/saved.rs`.

- A saved review holds no alias and no wording as text: `"PERSON_1"` and
  `"Boris"` appear in its document's record only inside `markdown`.
- A pending mention's and an exclusion's wording is the text at its range;
  an applied occurrence's alias is the text at its range, and its wording
  is `name.wording` in the table.
- A date of birth's cue keeps a kind and a position, never its label's
  text (Decision 97): `Before(at)` is the label `text` reads before `at`,
  `After(at)` the one it reads after. A save places each label at the
  first of the review's own range starts (`Before`) or ends (`After`)
  where `text` reads it, so `save` takes the text it is saved with. A
  label read at none of them saves the wording's cues as `None`: every
  mention counts, never fewer than before.
- Whose a wording is, and who chose that, is the table's to say
  ([names-wordings.md](names-wordings.md)); the review keeps no
  choice of its own.
- A find of a name forgotten since, a mark by hand too, is saved as a find of
  no name, with its category; only a Keep goes with its name (#1996). What an
  open makes of it is in [names-wordings.md](names-wordings.md).
- A wording no name was picked for keeps its category, which neither the
  table nor the text holds for it; a category is no alias and no wording.
- `restore` checks that every range and cue position lies on character
  boundaries, that each list is in source order, that applied ranges do
  not overlap and each holds a `valid_replacement`, and that every id is a
  name of the table.
- `UnknownName` and `Mismatch` open no review, and no save replaces a
  review that did not open, because it is the only record of what the
  document's aliases stand for.
- `render` gives, for each applied occurrence whose text is not the alias
  of the name it shows as, the edit that makes it so. A forgotten name
  shows as itself, so its occurrences keep its own alias.
- At open, and after every action on its owner's table, the host applies
  `render`'s edits as one edit outside Undo. A document opened so, or one
  the open named a find of, is saved, so no open names it twice; a look at
  a closed document names nobody.
- A closed document's text therefore takes a rename, a merge, an Unmerge
  or a Forget of a merged name at its next open. Until then it keeps the
  old alias, which still restores: an occurrence restores by its
  reference, and the alias stays its name's.
- An occurrence restores to what its wording stands for now in its own
  name, whatever that name is merged into (Decision 4); a forgotten name's
  shows its alias.
- `Vault::text_for_ai` and `text_for_ai_in` send the stored text with
  `render`'s edits applied against the table read under the same lock;
  the connector's receipt carries that table's revision
  ([names-commit.md](names-commit.md)).
- So text that leaves a closed document carries the aliases its names
  show as now, and its stored text stays as it is (Decision 54).
- An `owners` pair is read while its first name is no Person or
  Organization and its second is one, as `set_owner` asks today; a merged
  owner reads as the name it shows as.

## What a document may send written out

- Readiness, `check_selection` and a review's proposals of known names
  read every wording of the owner's table, through `RestoreMap` built
  from `Names::names()`. A document that holds one is
  `NamesNotReplaced`, with three exceptions.
- Not a name is the document's own mark: a wording inside one of its
  Not a name exclusions is not counted, also when another document
  replaces it, as today (`not_names_of`). It is the only wording of its
  table a document sends written out whatever other documents do.
- An Unfiled document's Keep lets its text leave as written, whatever a
  reply names (#1429). In a Project a Keep is `NamesNotReplaced`.
- A Keep or Not a name excuses only matches wholly inside it, never
  `Northwind Medical` around a kept `Northwind`; a character reference
  in the text excuses none.
- A wording counts as written and in capitals (`ANNA PETROVA`), and so
  does a lone word of a person's wording of two or more words (`Anna`,
  `ANNA`). A lone word inside one of the document's replaced occurrences
  is that alias's; nowhere else does an alias hide one by its spelling:
  `Anna` left in the text is Anna Petrova's first name though another
  name's custom alias is `Anna` (#1958, correction 11 of #1955).
- `left_off` lists the wordings whose mark here Undo took back, until the
  document names one again, as references (Decision 55). The review keeps
  it outside its undo history: the host hands `Review::marks()`, read
  before an Undo, to `Review::took_back` after it; a mark again, a Redo's
  included, drops it. A mark is a replaced occurrence's wording or a hand
  mark still in place (#1451); a proposal a scan or the table seeded is
  none. It excuses only at readiness and on the way out: the session
  still proposes a left-off wording, as an Undo of a Replace gives it
  back, and `Review::left_off()` is what the host does not seed again at
  a reopen. The Vault stores it as sent: an alias typed over is no Undo,
  so the wording counts.
- A `left_off` wording is not counted only while no other
  document of the owner hides a name of its group (replaces it, or
  assigns it) and no reply of the owner, from any member, names one.
  That is read at `readiness` and every outbound read, under the lock,
  from the manifest rescanned against the stored records,
  `DocumentSummary.hidden` and `ReplySummary.names` ([names-actions.md](names-actions.md)), never
  a handle's copy; it is never stored. A document or reply of the owner
  that does not open for now excuses nothing.
- Saves write the manifest debounced; the read rescans under
  the lock (Decision 77).
- So once another document replaces that wording, or a reply restores
  it, this one is `NamesNotReplaced` until it replaces the wording or
  marks it Not a name: Copy for AI, Share and the connector send no
  wording another document hides.
- A proposal pending in another document hides nothing.
- This narrowed `left_off` is Decision 55: without it an Undo would
  leave its document not Ready until the name is forgotten.
- Reviewed means scanned: only a scan of all the text stores `scanned`
  (a phone that finds no names stores `names_checked_by_hand`). An
  applied alias alone, such as a mark by hand, is neither: Copy for AI,
  Share and the connector refuse its document (#1821).

## References

- A mention keeps its own name's id and its wording's, in a group too: the
  document shows the group by asking the table, so an Unmerge gives each
  mention its own name back.
- A merge and an Unmerge move no wording: each name keeps its own.
- A mention the user gives to another name gives that name the mention's
  own words first, then refers to them there; refused, for a forgotten
  name at either end, nothing changes (#1971).
- Fix the words keeps each corrected mention its own name's, and each of
  those names gets the new words (#1982, #1987). Where only mdoc told that
  name apart (no pin, mark by hand, merge or Rename, and the old wording
  attached), the mention goes where a new find of the new words goes.
- Narrower words stand for the old wording in those names, so every
  document's reference to it reads them.
- A wording Fix the words set aside is proposed again when a document opens
  on a phone, but not over a mention the review has.
