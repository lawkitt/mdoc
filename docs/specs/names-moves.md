# Names: a move and its Undo

A move is one commit that admits a document's names into the table it
joins, and its Undo is a move back that carries the move's translation
([#1527](https://github.com/lawkitt/mdoc/issues/1527), Decisions 7, 37
and 38). The table and the door are in [names.md](names.md), the commit
in [names-commit.md](names-commit.md).

The types: `MoveTo`, `Moved` and `Vault::move_document` in
`crates/mdoc-vault/src/vault/moves.rs`; `Standing`, `Incoming` and
`admit` in `crates/mdoc-vault/src/names/admit.rs`; `Translation` and
`SavedReview::translated` in `crates/mdoc-pii/src/names.rs`.

## The move

- `move_document`, under `.lock`: reads the document, its own replies and
  both tables as stored; `Incoming::of`; `admit` into the destination, an
  empty table for a new Project and for an Unfiled document's first
  entry; `translated` over the review and text; each reply's token names
  through `Translation::names`; one commit.
- The moved document is not Ready (Decision 7), even with its text
  unchanged: `ready_fingerprint`, `names_checked_by_hand` and
  `counts` are cleared, and `scanned` when its review awaits discovery.
- It moves stored records only: the host saves an open tab before and
  reloads it after.
- A reply that cannot be read for now refuses the move; nothing is
  written.
- The move changes no table but the destination's: names it brought and
  left stay, unused (Decisions 34 and 37).
- An Unfiled document's table belongs to it for good (Decision 66).
  Leaving Unfiled keeps it, as any source does; entering
  Unfiled admits into it, empty the first time. Wordings left there are
  not reached by a Project's later Forget, as at any source.
- `MoveTo::NewProject`'s closure sets the new Project's skipped
  categories and the hints its document dismissed, whose ids hold there.
- Deleting a Project with Move to Unfiled moves each document, then
  removes the Project and its table.
- Filed into a Project, its Keeps are proposals again (#1429); its
  replacements and Not a name stay.

## What comes

- `Incoming::of` brings the names the saved review's wordings, applied
  occurrences and assignments refer to, the names the document's own
  replies' tokens name, and each name on their merge links at the source.
- Its handoffs' names come as reply tokens' do, unless forgotten
  (#1776); each handed-out alias reads the name it came as, or none.
- A wording with no mention, pending or replaced, nor mark is no use; it
  stays unless its name comes anyway. With `back`, so is an undetected
  wording of a name `back` does not map (#1781), whose pending mentions
  come as unnamed finds; forgotten since, they go; erased since, the next
  open scans again (#1820).
- An exclusion, a `left_off` reference and an `owners` pair bring no
  name: a Keep or a Not a name would carry a name the document never
  used.
- A name comes with the wordings its references give, and no other.
  The primary wording of the group a reply token's name shows in
  comes too, with the name that holds it, so the reply restores as it
  did where the destination links that name no differently (Decision 4).
- An occurrence of an erased slot (#1717) goes as its name's fullest
  wording, which comes (#1992).
- With `back`, a token's name that `back` maps brings no such wording:
  it returns to its own id, and restores as the source links it there.
- With `back`, `admit` also passes over a name that only a merge link
  brings and `back` does not map: one the destination's links alone
  reached, which the source never held. Its link's other end arrives as
  the source links it.
- Any other, a name on a merge link or one only an assignment refers to,
  comes with no wording: an alias and a link, which arrives, when new,
  as a name with no slot. No wording crosses that the document and its
  replies do not use, and a move and its move back add no wording to the
  table the document left.
- A forgotten name comes with `forgotten` set, its `slots`, and no link
  or wording (Decision 104).
- `translated` maps every reference and gives each applied occurrence the
  alias its name shows where it goes, a forgotten name's included, moving
  the positions after it. It sets an exclusion's `name` to `None` when
  that name did not come, drops an `owners` pair unless both its names
  came, and clears `left_off`.

## Admitting

- `admit` reads and writes no file, and decides all before it changes
  `to`.
- `standing` is the one classification of an incoming id (Decision 28):
  `Live`, a name of that id that is not forgotten; `Forgotten`, one that
  is; `Unknown`, no such id.
- With `back`, an incoming name is first read under the id, and its
  wordings under the numbers, that `back` gives, when that id stands in
  `to` as the name does at the source: `Forgotten` for a forgotten name,
  `Live` for any other. Otherwise it is admitted as it comes.
- A name forgotten at the source arrives forgotten (Decision 22) and
  linked to nothing. Where its id is `Forgotten` in `to`, it is that
  name, which takes erased slots up to `slots` so every number brought
  keeps one of its own, when that name shows the alias it has in the
  text, or `to` gave that alias to another name (Decision 60).
  Otherwise it is a new name with `slots` erased slots, under its id
  when `Unknown`, else a fresh id, its alias by the rule below.
- Any other name whose id is `Live` is that name, which appends each
  wording brought that it lacks, and keeps its link in `to`
  (Decision 61).
- The destination's links win (Decisions 21, 62): a name `Live` there shows
  as it does there. Its occurrences take that group's alias and still
  restore their own wordings; a reply's token of it restores that
  group's primary wording, which may be another name's than before the
  move.
- Every other is a new name with the wordings it brings, numbered in
  their order, or with no slot: under its id when `Unknown`, a fresh id
  when `Forgotten` (Decision 28). Two incoming names never become one,
  and no wording is added to a name of another id.
- A new name's *match* (Decisions 3, 63) is the name M of `to` as it
  stood before the call when some name there, not forgotten and of its
  category, holds a wording it brings; every such holder shows as M; and
  no incoming name that shows apart from it at the source brings one of
  those wordings. Its *holder*: M when a holder, else the earliest.
- For each group of incoming names that show as one name at the source,
  a single name included (Decision 21), by what the `Live` names its
  members are, and the names they match, show as in `to`:
  - none: its new names keep their links to each other;
  - one: each new name is linked to its holder, else to that name, and
    shows that name's alias;
  - several: each new name is linked to its holder, else unlinked.
- No new name is linked into a group of another category (Decision 73):
  it arrives unlinked and keeps its category, and `name_wordings`
  answers a wording it shares with that group with the holder of the
  category asked, never `Several`.
- A new name, under a fresh id too (Decision 60), keeps its alias when
  no name of `to` holds or held it; otherwise it takes a new generated
  one and `custom` is false. It brings no earlier alias
  (Decision 64).
- A new name that arrives linked shows another's alias and still takes
  its own, shown after an Unmerge (Decision 65).
- `admit` changes no alias, category, link or existing wording of a name
  `to` held, links no two of them, and links no forgotten name to
  anything.
- `given` rises over every alias it adds.
- The `Translation` maps every incoming id and every incoming
  `(id, number)`, each to one of its own, an erased slot to an erased
  one, so it inverts.

## Undo

- Undo of a move is `MoveTo::Back` with that move's `from` and `back`
  (its translation, inverted), which the host keeps with its Undo. It is
  never refused for what changed since; a Project deleted since is
  `NotFound`.
- It carries the translation: an ordinary move back cannot return a name
  whose id the move changed (Decision 67).
- Back in a Project, or in an Unfiled document's table, which still
  holds the names (Decisions 36, 37, 66), `back` returns every name to
  the id and numbers it had there, and its occurrences to the same
  aliases.
- A name forgotten in either table since the move does not stand as
  `back` expects, so it is admitted as it comes: forgotten where the
  document is, it arrives forgotten; forgotten where it returns, under a
  fresh id. No wording comes back.
- A link the destination gave a name stays there; back at the source it
  shows as the source links it.
- Any other move back is an ordinary move.
