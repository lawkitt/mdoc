# Names: a move and its Undo

A move is one commit that admits a document's names into the table it
joins, each under its own id, and its Undo is a move back
([#1527](https://github.com/lawkitt/mdoc/issues/1527), Decisions 7 and 37;
[#1960](https://github.com/lawkitt/mdoc/issues/1960)). The table and the
door are in [names.md](names.md), the commit in
[names-commit.md](names-commit.md).

The code: `crates/mdoc-vault/src/vault/moves.rs` (the Vault's calls),
`crates/mdoc-vault/src/names/moving.rs` (a move as a pure function of the
records it reads) and `crates/mdoc-vault/src/names/admit.rs` (`Incoming`,
`admit`).

## The move

- `move_document`, under `.lock`, reads the document, its own replies and
  exit records and both tables as stored, and writes one commit. The table it
  joins is an empty one for a new Project and for an Unfiled document's
  first entry.
- A name and a wording keep their ids in every table, so no reference, no
  reply and no token is rewritten by a move.
- The moved document is not Ready (Decision 7), even when its text is
  unchanged: `ready_fingerprint`, `names_checked_by_hand` and
  `counts` are cleared, and `scanned` when its review awaits discovery.
- It moves stored records only: the host saves an open tab of the
  document before and reloads it after.
- A reply that cannot be read for now refuses the move, and nothing is
  written.
- The move changes no table but the destination's: names it brought and
  names it left stay, unused (Decisions 34 and 37).
- An Unfiled document's table belongs to it for good (Decision 66):
  leaving Unfiled keeps it, and entering Unfiled admits into it. A
  Project's later Forget does not reach the wordings left there.
- `move_document_to_new_project_with` sets the new Project's skipped
  categories and the hints its document dismissed, whose ids hold there.
- Deleting a Project with Move to Unfiled moves each document so and
  removes the Project and its table, in one commit
  ([names-commit.md](names-commit.md)).
- Filed into a Project, its Keeps are proposals again (#1429); its
  replacements and Not a name stay. Only the move asks a Keep again: an
  open leaves every Keep as it was (#1983).

## The question

- A move, a move back included, asks before it writes when a name the
  document restores where it is, in its text, its replies or a late
  reply, is forgotten where it goes: `Move::Asks`. Until it moves back,
  the document restores that name no more.
- It asks once per name, with the words the document restores for it now,
  else its alias. A name merged into a forgotten one is asked about as
  that one, and as itself too when it is forgotten there and has other
  words (#2013); one merged into a live one, as itself.
- `agreed` holds the ids the user was told of, read under the same lock as
  the move: a name forgotten since asks again.
- A name forgotten where the document is restores nothing there, so it is
  not asked about.

## What comes

- `Incoming::of` brings the names the saved review's wordings, applied
  occurrences and assignments refer to, the names the document's own
  replies' tokens name, and each name on the merge links of one the
  destination does not hold.
- The names its exit records carried come as reply tokens' do, unless
  forgotten (#1776); never a name a carried alias was only one with
  (`with`), which a reply there reads as apart (#1781).
- A wording with no mention, pending or replaced, nor mark is no use: it
  stays behind unless its name comes anyway.
- So do all the wordings, forms too, of someone only the table it leaves
  matched, whom the destination does not hold and the user decided nothing
  about: their pending mentions come as finds of no name (#1781, #1820).
  Of anyone else, all come.
- An exclusion and an `owners` pair bring no
  name: a Keep or a Not a name would carry along a name the document
  never used.
- A name comes with the wordings the review's references stand for now, and
  no other. A reply's name that restores nothing at the destination
  brings its own fullest wording and its group's primary one, with the
  name that holds it (Decision 4).
- Any other, a name on a merge link or one only an assignment refers to,
  comes with no wording: an alias and a link.
- The user's choice about a wording stays behind: the wording comes as
  *given*, its name's still, but decides no find there
  ([names-wordings.md](names-wordings.md)). A move back finds the
  choice as it was.
- A name forgotten at either end comes forgotten, with no link or wording.
  So does one that is one with the name the question gives and holds the
  words it shows; one with other words keeps them
  ([2026-12-20](https://github.com/lawkitt/mdoc/issues/1960#issuecomment-7890284889)).
  A find of one forgotten where it goes comes as a find of no name.
- The saved review's text takes the alias each name shows where it goes, a
  forgotten name's own included.

## Admitting

- `admit` reads and writes no file; refused, it leaves the table as it was.
- A name live at the destination takes each wording brought whose id it
  lacks, and keeps its alias, category and link (Decision 61). A wording it
  holds was perhaps corrected there since, and stays as it is. One whose
  text it holds under another id stands for that one.
- A name forgotten at the destination stays forgotten and takes nothing.
- A name that only arrived forgotten (`came_forgotten`) was never forgotten
  at the destination: a document that brings it live makes it live, with no
  question.
- Any other is a new name under its own id. Two incoming names never become
  one, and no wording is added to a name of another id.
- The destination's links win (Decisions 21, 62): a name live there shows
  as it does there. Its occurrences take that group's alias and still
  restore their own wordings; a reply's token of it restores that
  group's primary wording, which may be another name's than before the
  move.
- A new name's *match* (Decisions 3, 63) is the name M of the destination
  as it stood before when some name there, not forgotten and of its
  category, holds a wording it brings; every such holder shows as M; and
  no incoming name that shows apart from it at the source brings one of
  those wordings. Its *holder*: M when a holder, else the earliest.
- For each group of incoming names that show as one name at the source,
  a single name included (Decision 21), by what the live names its
  members are, and the names they match, show as at the destination:
  - none: its new names keep their links to each other;
  - one: each new name is linked to its holder, else to that name, and
    shows that name's alias;
  - several: each new name is linked to its holder, else unlinked.
- No new name is linked into a group of another category (Decision 73):
  it arrives unlinked and keeps its category, and `name_wordings`
  answers a wording it shares with that group with the holder of the
  category asked, never `Several`.
- A new name keeps its alias when no name of the destination holds or held
  it; otherwise it takes a new generated one and `custom` is false. It
  brings no earlier alias (Decision 64).
- A new name that arrives linked shows another's alias and still takes
  its own, shown after an Unmerge (Decision 65).
- `admit` changes no alias, category, link or existing wording of a name
  live there, links no two of them, and links no forgotten name to
  anything.
- An alias it adds that is of this device's block raises its counter
  ([names.md](names.md#numbers)).

## Undo

- Undo of a move is `Vault::undo_move`: an ordinary move to where the
  document was. It asks as a move asks, and is never refused for what
  changed since; a Project deleted since is `NotFound`.
- It needs nothing kept but the document and the place it left: every name
  has its id in both tables, so its occurrences show the aliases they had
  there, and every reply, the document's and any other's, restores as
  before.
- What was brought stays where it went, unused, as replies saved there may
  name it.
- A link the destination gave a name stays there; back at the source the
  name shows as the source links it.
