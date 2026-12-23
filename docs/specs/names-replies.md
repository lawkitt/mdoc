# Names: what a reply stores

A reply keeps its tokens and their names' ids, and restores from its
owner's table ([#1527](https://github.com/lawkitt/mdoc/issues/1527),
Decisions 4 and 33). The table and the door are in [names.md](names.md),
the saved review in [names-saved.md](names-saved.md).

## The record

The types are `Reply` and `NameToken` in `crates/mdoc-vault/src/records.rs`.
The text is kept as received, never restored.

## Reading its tokens

- At a save each alias-shaped token (`replies::read`, over every alias of
  the owner's table T, current, earlier and forgotten names', and every
  alias a record carried) reads by its votes; no tab hands a save its own
  reading. Table, votes and reply are read and written under one lock
  ([names-commit.md](names-commit.md)).
- Votes (#1955 decision 9): the exit records of T's owner's file, then of
  each document T holds now, each once (`Vault::reply_votes`). A record
  that carried the token's alias casts one vote: its name, when it was
  made under T's owner or by the document the reply is from; another
  document's record made under another owner votes no one where T gives
  the alias to another group (#1818).
- The token names the votes' name when all are one group in T, and no
  name a vote's alias was one with stands apart, in another group,
  forgotten, or not held in T: the group's shown
  name if it is among them and live, else the oldest vote's, live in T.
  No record, a vote for no one, or votes apart: no one (decision 10),
  and the user may name it (below). A hyphen join (`CLIENT` and
  `CLIENT-led` carried for two people) is no one too.
- A looser spelling of a generated alias (`date-1` for `DATE_1`) is that
  alias.
- An alias starts and ends where no Latin letter, digit of any script or `_`
  stands beside it; a combining mark before it is read by its letter, and a
  hyphen ends it. So `PERSON_1は` and `замPERSON_1` hold `PERSON_1`; `BUYERS`,
  `BUYERÉ` and `PERSON_1２` hold none (#2082). One mdoc numbered also starts
  after a digit (`第3PERSON_1`) and ends before the next (`ORG_1PERSON_1`) or
  before a raised digit, a note's mark:
  `PERSON_1²` is not `PERSON_12`. Known gap: an AI that writes that mark plain
  names whoever is `PERSON_12`. A loose spelling stands apart
  from every script's letters, but for a Cyrillic ending: "Date 1月5日" is no
  `DATE_1`. Every reader of aliases uses this rule (`mdoc_pii::restore`).
- A token names its own name, never the name it shows as: links are
  followed when it restores. A record keeps the other live names its
  alias's name was one with (`with`): text sent while X was merged into Y
  reads as no one once X or Y stands apart again, and Who is decides.
  This reverses Decision 56 of #1527 (the maintainer, on #1961). It
  applies to a reply read after the split, a paste or an edit's new
  tokens; a reply saved while they were merged keeps the name it showed
  (decision 9.5; the maintainer, on #2014).
- A connected app's delivery reads only the connector records (`request`
  set) of the documents it names.
- A draft in the reply box when its document moves is saved first, where
  it was pasted; it is never read again for another owner.

## What was handed out

The types are `ExitRecord` and `HandedAlias` in
`crates/mdoc-vault/src/records.rs`, kept in `records/<project id>.enc` and
`docs/<id>/records.enc`.

- `Vault::exit(Exit)` is every exit that records (#1955 decision 7; the
  shelf's clipboard with a Project's names, Export Project, and the
  connector's list and Ask's labels don't, #2065): under `.lock` it
  refuses a blocking exit as `text_for_ai` does, or records the aliases
  the text carried. A refusal records nothing. `Exit::Copy` is Copy for
  AI, Share and the shelf; `Exit::Connector` a connected app's read, label
  and headings too; `Exit::Clipboard` the clipboard replace (Q3);
  `Exit::AsIs` a hand copy, Copy text or Export text, read as it is
  taken, never refused. Before its first save a document keeps its
  records, each made where it then was.
- A record holds each alias the document's review shows in the text, with
  its name's id. Any other alias there, in any spelling, is the document's
  own word: held as no one's, so a reply reads it as no one; not held where
  an exit recorded before it left named the person who has it now. It
  holds no text, wording, title or time; one already kept is not added. One
  commit writes it to its owner's file (the document's own while
  Unfiled), its document's and its Project's.
- Only a delete removes one: a document's its file, a Project's its own,
  handing each on to its document's Project; with Move to Unfiled, the
  documents' copies still name it.
- A record is a use: Undo hands back no name an exit carried
  ([names-saved.md](names-saved.md)).
- A move writes no record: its document's records go with it.
- `Vault::reply_places`: the owners records were made under that carried
  most of a reply's aliases, as read there. None if a deleted Project or
  a since-filed document ties, or the one misses a record of an alias it
  reads, custom too. One place is still a guess, which a delete or a role word
  can make wrong: the user confirms it (iOS #2032), else picks (#1781).

## Restoring

- A group's *primary wording* is the fullest of the own words
  ([names-wordings.md](names-wordings.md)) of the name it shows as, else of
  the names merged into it, else the fullest other one. Fullest: most
  characters as read; on a tie one with no line-end hyphen, then one already
  NFC, then the oldest. Computed, never stored (Decision 58), by one function
  for replies, questions and lists.
- A token restores to the primary wording of the group its name shows in,
  read through `view::wording` unless a URL or an e-mail address, as
  today; a token of a forgotten or unknown name stays as written.
- A reply restores from its owner's table as it is at that moment: a
  Project's, or its Document's Project's, or that Document's own. After
  a move that is the destination's, with its links
  ([names-moves.md](names-moves.md#admitting)).
- The reply box, the Reply view, the Reply page, the Restore extension and
  `deliver_reply` read tokens and restore the same way, from the door,
  `reply_names` or `names_table`, a reply and its table as of one moment
  ([names-commit.md](names-commit.md)); none keeps a binding to rebind.

## Changing a reply

- The reply box's later edits keep the reply:
  `Vault::update_shared_reply(id, from, title, markdown, change)` keeps the id, so
  a promoted Document still points at it, the app, creation time and
  owner, and writes `title`, `markdown` and `tokens` under one lock.
  `NotFound` once the reply is deleted. A reply a Project owns stays there: once its
  document has left that Project, the box's next edit saves a new reply.
- A binding belongs to its place in the text (decision 9.5):
  `ReplyChange::Edit` keeps the binding of each token in the unchanged
  start and end, and a new token reads by its votes; `Replaced`, a paste
  over the whole reply, keeps none. The box says which.
- Nothing else changes a reply's `markdown` or its tokens' ids, a move
  included.
- Promote to Document restores the reply as above, but only where the
  document's names could take it out again (`RestoreMap::finds`). Where the
  name would be a part of a longer word, as in `PERSON_1у` for Петров, the
  alias stays, since no review or exit would see the name, and the document
  starts with a record of whose it is.
- Promoted into Unfiled,
  the new document's table starts with the names the reply's tokens
  restore, admitted with `admit` ([names-moves.md](names-moves.md)).

## Naming an alias in one reply

#1785, #1774 Q7. A token that restores no one can be given a name in its
reply alone.

- `Vault::reply_choices(reply, alias)` offers each live group of the
  reply's owner table once, under the wording it restores as, in the
  table's order; only its category's names for a generated alias.
  Never a forgotten name, a name merged into another, or another
  table's name.
- `Vault::assign_reply_alias(reply, alias, name)` writes `name` on that
  reply's tokens of `alias` (any spelling of a generated alias) that
  restore no one, under the write lock. It is then a binding like any
  other: an edit that leaves the token alone keeps it, a move leaves it,
  Forget undoes it. Nothing else changes.
- It refuses, writing nothing, a name `reply_choices` does not offer, and
  an alias that restores someone wherever the reply has it.
- Desktop: a click on a red token on the Reply page or in a box's Reply
  view opens the menu, a box's only after its draft is saved, as a writer
  job, as a new reply when its own was deleted; the choice names it by id. iOS: the Reply pane's
  Who is button. Leave unresolved stores nothing.
- Desktop: a deleted reply empties a box whose document is not where it
  belonged, or moves after, and a Project delete each member's
  box not holding its document's own reply unedited (#1892): its aliases
  could name others.
