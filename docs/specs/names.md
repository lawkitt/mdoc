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
- [names-commit.md](names-commit.md): its commit, reads of one moment,
  and a review begun before the Vault.

A *name* is [CONTEXT.md](../../CONTEXT.md)'s Identity.

## The table

The types are `NamesTable`, `Name` and `Wording` in
`crates/mdoc-pii/src/names/table.rs`, and `Owner` in
`crates/mdoc-vault/src/names.rs`.

- A table is a record of its own, sealed at `names/<owner id>.enc` under
  a new `ObjectKind::Names`, outside the manifest, so a name action does
  not bump the revision an open Unfiled document saves against
  (Decision 45). Deleting its Project or Document removes it.
  `Project.mapping` and `Document.mapping` go.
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
- A group's *primary wording*, which a reply restores, is in
  [names-replies.md](names-replies.md).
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
- `n` is the first number above the last given whose alias no name of the
  table holds or held and the text does not hold. No number is given twice.
- A device gives numbers of its own block of `BLOCK`, a million of each
  category. A Vault has one device today, whose block is the first.
- `device.enc` holds the device's id and its counters. It is read and written
  under `.lock`, before what uses a number. A scan keeps the numbers
  it may need in one write and hands back the rest; a crash leaves a gap.
- A `device.enc` that is missing or does not open is made again with the
  next number, under a new device id, its counters above every alias a table
  or an exit record holds.
- Two names still meet under one alias where a table is not the Vault's: a
  custom alias two tables gave, and a letter begun before the Vault
  ([names-commit.md](names-commit.md), Before the Vault). There the one that
  comes takes a new number ([names-moves.md](names-moves.md), Admitting).

## The door

The trait `Names` and its types are in `crates/mdoc-pii/src/names.rs`.
`Vault::names` answers the names list, which acts for no document;
`Vault::names_of` answers a review, each action also checking that its
document is still the owner's ([names-commit.md](names-commit.md)).

- `Vault::reply_names` and `ReplyHandle::names_table` are in
  [names-commit.md](names-commit.md).
- `mdoc-pii` owns the door's types and trait; `mdoc-vault` owns the table,
  `VaultNames` and `admit`; the reference model and the names list's
  stand-in implement `Names`.
- A review holds an `Arc<dyn Names>` and no list of names: every alias,
  category, wording and link it shows is read through it, and its indexes
  are built from it. Its identity is a handle on one name of the door.
- A review refuses a merge of two categories too (Decision 48); Same as
  for one mention stays allowed.
- `name` answers for a forgotten name too, with no wording; `alias_holder`
  answers for earlier aliases; `next_alias` previews and gives nothing.
- With its block spent, `next_alias` is `None` and giving a number is
  `NoAlias`.
- `name_wordings`, one ask each, in order, in one transaction:
  - no name of that category that is not forgotten holds the wording as
    text: a new name with a generated alias;
  - one name the user chose the wording for
    ([names-wordings.md](names-wordings.md)): that one;
  - the holders show as one name: the group's root when it holds the
    wording, else the group's earliest holder (Decisions 24, 46);
  - otherwise, two holders that are apart, `Several` (Decision 46), and
    no name is made for that ask: the mention stays a proposal under no
    name until the user picks one or New alias. The other asks of the
    call are named as usual.
- An occurrence whose mark Undo took back is not asked: its name comes
  back ([names-actions.md](names-actions.md), Undo; Decision 71).
- The review, not the table, decides that a wording is a form of a known
  name, and says so with `add_wording`: it gives the id the name holds it
  under, else adds it.
- `new_name` always makes one name, in one transaction, holding
  `wordings`: New alias for some occurrences, a homonym.
  With `alias` it takes that alias as `rename` would, refused the same
  way, and no generated one is spent: today's split under a custom alias
  (`Mapping::Scoped`). With no wording it is `NoWording`.
- `rename`: `InvalidAlias` unless `valid_replacement`; `GeneratedAlias`
  for a reserved alias that the name never held (decision 6 of #1955).
  The name's own alias changes nothing; its own earlier alias is taken
  back; another name's alias, current or earlier, is `AliasHeld`
  (Decision 27). The old alias joins `earlier`. Undo and Redo put back
  the step's alias, reserved or not. An alias taken back that parses as generated is not
  `custom`, but Undo and Redo restore the step's (Decision 86).
- `set_category` is an action, with its opposite (Decision 47). It
  changes the name `name` shows as and every name whose links pass
  through that one, as Forget does (Decision 16), so a group's live names
  share one category; its opposite carries the whole group back
  (Decision 72).
- Members already forgotten stay (Decision 83).
- Each changed name with a generated alias takes its current or latest
  earlier generated alias of that category (the one it showed last;
  Decisions 87, 88), else a new one; a custom alias stays.
- `merge`: `Merged` unless `name` shows as itself, `SameGroup` when `into`
  shows as `name`, `Forgotten` for either, and `OtherCategory` when the
  two differ in category: the user changes its category first
  (Decision 48). It sets the link and nothing else (Decision 15).
- `unmerge` clears the link of `name`; names merged into it stay with it.
- `forget` removes every wording of `name` and of each name whose links
  pass through it (Decision 16) and marks them forgotten; ids, aliases and
  links stay. A name merged into another and forgotten alone then shows its
  own alias, not the group's.
- Every other action on a forgotten name is `Forgotten`: none adds a
  wording, renames it or moves its link.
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
- `undo` and `redo` of a `NameStep` are in
  [names-actions.md](names-actions.md).
- Two names that show apart and hold one wording are a duplicate
  (Decision 25): computed from `names()`.
