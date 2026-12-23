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
- `restore` opens no review that does not fit its text or names what the
  table lacks, and no save replaces a review that did not open, because it is the only record of what the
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
  Organization and its second is one, as `set_owner` asks; a merged
  owner reads as the name it shows as.

## What a document may send written out

- Readiness, `check_selection` and a review's proposals of known names
  read every wording of the owner's table, through `RestoreMap` built
  from `Names::names()`. A document that holds one is
  `NamesNotReplaced`, with three exceptions.
- Not a name is the document's own mark: a wording inside one of its
  Not a name exclusions is not counted, also when another document
  replaces it. Only such a wording of its
  table leaves written out whatever other documents do.
- An Unfiled document's Keep lets its text leave as written, whatever a
  reply names (#1429). In a Project a Keep is `NamesNotReplaced`.
- A wording counts as an AI reads it (#2024): with markup, a character
  reference, a line break or another space inside, and in a footnote label
  (#1912), but never across two blocks; so does the review.
- A Keep or Not a name excuses only matches wholly inside it, never
  `Northwind Medical` around a kept `Northwind`, nor what it passes over
  (link targets, comments, footnote labels). One off its own words isn't
  saved; one off whole words excuses nothing.
- A wording counts as written and in capitals (`ANNA PETROVA`), and so
  does a lone word of a person's wording of two or more words (`Anna`,
  `ANNA`). A lone word inside one of the document's replaced occurrences
  is that alias's; nowhere else does an alias hide one by its spelling:
  `Anna` left in the text is Anna Petrova's first name though another
  name's custom alias is `Anna` (#1958, correction 11 of #1955).
- A known wording replaced only in part counts: "12 Harbour Street,
  ADDRESS_1", where only "Leeds" of "12 Harbour Street, Leeds" was
  replaced, sends the rest of the address. A title or a lowercase word
  left beside a person's alias is no name ("Mr PERSON_1"; #2001).
- What may leave written out is an explicit choice (decision 11 of
  #1955): every other known wording blocks every exit that checks, Copy
  for AI, Share, the clipboard replace and the connector.
- What the check counts as a whole wording, in capitals too, the review
  proposes, so a refusal always has a mention to act on, by Replace or Not
  a name (reader O on #2014). Inside a replaced occurrence it proposes
  nothing, whatever the alias spells (#2016): the refusal asks for another
  alias (`WrittenOut::AsAlias`). A
  bare category token ("BANK") is neither
  counted nor proposed. A lone word counts and is not proposed: as a find
  it would be a name of its own.
- Where the review shows nothing to act on, the refusal names the step
  that clears what the check counts first (`Vault::written_out`, #1961).
  A wording replaced only in part: on the iPhone, Fix the words of the
  alias inside it; on the desktop, Review again on that alias, then
  replace all of it. A whole wording a review opened now would propose:
  on the desktop, close and reopen the document; on the iPhone, Review
  opens it again. Where no alias can stand (`**Dee of 12 Harbour
  Street**, Leeds`, a word in a footnote label), it says why and what to
  change; a lone word, to mark it by hand. One around the document's Not a
  name or Keep has no step (#2017).
- An Undo of a Replace leaves the mark: the occurrence is a proposal
  again. An Undo of a hand mark hands back the name the mark made: its
  wording is held taken back, nobody's, so the word is as it was, known
  nowhere, and a reply's alias of it restores no one. Redo, or the same
  wording marked again in its category, brings the name back under its
  own id and alias (Q5 on #1961).
- The hand-back spares a name something else uses when the Undo runs:
  another document of its owner that refers to it, saved or only open, a
  reply of the owner whose tokens bound it, an exit record that carried
  its alias, its own document's too ([names-replies.md](names-replies.md)),
  a Same as or a merge. Its
  wording stays its own, and the occurrence is a proposal again. The
  check and the Undo are one transaction ([names-commit.md](names-commit.md)).
- A save that names a mention by a wording an Undo handed back gives the
  wording back to its name first.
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
