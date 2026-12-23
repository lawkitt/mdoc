# Names

One table of names per Project and one door to it
([ADR 0134](../adr/0134-names-belong-to-the-project.md);
[#1527](https://github.com/lawkitt/mdoc/issues/1527), Decisions 24 to 77;
45 to 77 settle what the earlier ones left open).
This file has the table and the door. The rest of the spec:

- [names-actions.md](names-actions.md): transactions, ordering, unused
  names, Unfiled and Undo;
- [names-saved.md](names-saved.md): what a document stores;
- [names-replies.md](names-replies.md): what a reply stores;
- [names-moves.md](names-moves.md): a move, `admit` and the move's Undo;
- [names-commit.md](names-commit.md): its commit, reads of one moment
  and a review begun before the Vault;
- [names-wordings.md](names-wordings.md): whose a wording is;
- [names-edges.md](names-edges.md): where a wording and an alias end in
  the letters around them.

A *name* is [CONTEXT.md](../../CONTEXT.md)'s Identity.

## The table

The types are `NamesTable`, `Name` and `Wording` in
`crates/mdoc-pii/src/names/table.rs`, and `Owner` in
`crates/mdoc-vault/src/names.rs`.

- A table is a record of its own, sealed at `names/<owner id>.enc`,
  outside the manifest, so a name action does
  not bump the revision an open Unfiled document saves against
  (Decision 45). Deleting its Project or Document removes it.
- A missing names record is an empty table; one that does not open is
  `VaultError::Damaged`, never empty.
- Only the door and `admit` ([names-moves.md](names-moves.md)) change a
  table.
- A name is never removed, and its id never changes.
- An alias, current or earlier, belongs to one name of its table for good
  (Decision 27).
- A wording has an id of its own, the same in every table its name goes
  to, and is never removed but by a Forget.
- A wording holds its text or, once corrected, the wording of its name it
  stands for now. Every place that refers to it reads that one.
- A place that refers to a wording its name lacks reads the name's own
  fullest wording, never another name's; with none, its alias.
- *Forgotten* is stored, beside an empty list of wordings. A name that is
  live with no wording holds an alias and a link only.
- An alias is never stored as a wording.
- A name *shows as* the name at the end of its `merged_into` links, and
  its occurrences show that name's alias. A forgotten name shows as
  itself whatever its link: nothing of it is sent or restored under a
  live name's alias.
- A *reserved* alias is one only mdoc gives: a generated alias, or a
  Personal document's ([ADR 0129](../adr/0129-personal-documents-restore-only-aliases.md)),
  any word, `_P` and a number (`SURNAME_P1`); alone or inside a longer
  alias, in any spelling a reply reads as one (`person-7`,
  `ACME-ORG_3`). A reply could not tell it from one mdoc gave.
- No name takes a generated alias its document's text holds, in any of
  those spellings, or shows for a find of no name. The door skips them
  (`avoid`, set by the review), and so does `admit` (`Incoming::avoid`).

## Numbers

`Numbers` in `crates/mdoc-pii/src/names/numbers.rs` counts; `device.enc`
(`crates/mdoc-vault/src/device.rs`) keeps what a device gave (decision 6 of
[#1955](https://github.com/lawkitt/mdoc/issues/1955)).

- A generated alias is `<TOKEN>_<n>`. Each category has one counter for the
  whole Vault, so no two names of a Vault get one alias, and a move, a filing
  or a Project's delete renumbers none. A new Project's first person may be
  `PERSON_47`.
- No number is given twice. Each device has a block of its own.
- `device.enc` holds the device's id and its counters. It is read and written
  under `.lock`, before what uses a number. A scan keeps the numbers
  it may need in one write and hands back the rest; a crash leaves a gap.
- A `device.enc` that is missing or does not open is made again with the
  next number, under a new device id, its counters above every alias a table
  or exit record names.
- Two names still meet under one alias where a table is not the Vault's: a
  custom alias two tables gave, and a letter begun before the Vault
  ([names-commit.md](names-commit.md), Before the Vault). There the one that
  comes takes a new number ([names-moves.md](names-moves.md), Admitting).

## The door

The trait `Names` and its types are in `crates/mdoc-pii/src/names.rs`.
`Vault::names` answers the names list, which acts for no document;
`Vault::names_of` answers a review, each action also checking that its
document is still the owner's ([names-commit.md](names-commit.md)).

- A review keeps no list of names: every alias, category, wording and link
  it shows is read through the door.
- The door refuses a merge of two names of different categories, and so
  does a review (Decision 48); Same as for one mention stays allowed.
- Two names that show apart and hold one wording are a duplicate
  (Decision 25): the names list marks each, and only the user merges them.
- `name_wordings` makes no name for a wording that two names showing apart
  hold (`Several`, Decision 46), unless the user chose one of them for it
  ([names-wordings.md](names-wordings.md)): the mention stays a proposal
  under no name until the user picks one or New alias.
- An occurrence whose mark Undo took back is not asked: its name comes
  back ([names-actions.md](names-actions.md), Undo; Decision 71).
- The review, not the table, decides that a wording is a form of a known
  name.
- `rename` takes back an earlier alias of the name's own, never one of
  another name's, nor a reserved one the name never held (decision 6 of
  #1955).
- A group's live names share one category, so `set_category` changes the
  whole group and its Undo carries the whole group back (Decisions 47, 72).
- `forget` removes every wording of `name` and of each name whose links
  pass through it (Decision 16) and marks them forgotten; ids, aliases and
  links stay. A name merged into another and forgotten alone then shows its
  own alias, not the group's.
- A name only proposed when it is forgotten stays proposed
  ([names-wordings.md](names-wordings.md#a-find-still-to-decide)).
- Every action takes the name given, linked or not. The names list's row
  is a group and acts on the name it shows as: its Rename, category,
  Merge and Forget pass that name, its Unmerge one linked name
  (Decision 48).
- Not a name, Keep, an occurrence's assignment and a name's owner are the
  document's marks, by id, and change no table. Not a name leaves the
  table alone: marking the wording again finds the same name, and in
  other documents it stays that name's (Decision 49).
