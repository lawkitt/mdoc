# Names: a move and its commit

A move admits a document's names into the table it joins with one
function and commits all or nothing
([#1527](https://github.com/lawkitt/mdoc/issues/1527), Decisions 37 and
38). The table and the door are in [names.md](names.md), the saved
formats in [names-saved.md](names-saved.md); the converter, which uses
the same function, in [names-converter.md](names-converter.md).

## The function

```rust
// crates/mdoc-pii/src/names.rs
pub struct Translation {
    pub names: HashMap<NameId, NameId>,
    pub wordings: HashMap<NameRef, NameRef>,
    pub apart: bool,
}
impl SavedReview {
    /// `alias`: the alias a name shows where the document goes.
    pub fn translated(self, text: &str, by: &Translation,
        alias: &dyn Fn(&str) -> Option<String>) -> (SavedReview, String);
}

// crates/mdoc-vault/src/names/admit.rs
pub enum Standing { Live, Forgotten, Unknown }
impl NamesTable { pub fn standing(&self, id: &str) -> Standing; }

pub struct Incoming { pub names: Vec<IncomingName> } // in the source's order
pub struct IncomingName {
    pub id: NameId,
    pub alias: String,
    pub custom: bool,
    pub category: Category,
    pub wordings: Vec<(WordingNo, String)>, // none: forgotten at the source
    pub slots: u32,                         // its wording numbers there
    pub merged_into: Option<NameId>,
}
impl Incoming {
    pub fn of(from: &NamesTable, review: Option<&SavedReview>,
        replies: &[NameId]) -> Self;
}
pub fn admit(incoming: &Incoming, to: &mut NamesTable,
    new_id: &mut dyn FnMut() -> NameId) -> Translation;
```

- `Incoming::of` brings every name the saved review refers to, every name
  the document's own replies' tokens name, and each name on their merge
  links at the source.
- A name comes with the wordings the review refers to, and with its own
  longest wording when the review refers to none of its wordings: a move
  and its move back then add nothing to the table the document left.
- `translated` maps every reference and gives each applied occurrence the
  alias its name shows where it goes, a forgotten name's included, moving
  the positions after it.
- `admit` reads and writes no file, and decides everything before it
  changes `to`.
- `standing` is the one classification of an incoming id (Decision 28):
  `Live`, a name of that id with a wording; `Forgotten`, one with none;
  `Unknown`, no such id.
- A name forgotten at the source arrives forgotten (Decision 22): as the
  forgotten name of its id when `to` has one, else as a new name with
  `slots` erased slots, under its id when `Unknown` and a fresh id when
  that id is `Live`.
- Any other incoming name takes as its target, in this order:
  1. `Live`: the name of its id;
  2. the one name of `to` as it stood before the call, not forgotten and
     of its category, holding a wording of it, when every such wording is
     held by exactly one name there, by no other incoming name, and all
     point to that name (Decision 3);
  3. a new name, under its id when `Unknown` and a fresh id when
     `Forgotten`, with the wordings it brings, numbered in their order.
- A new name keeps its alias when no name of `to` holds or held it and it
  is not a generated alias at or below `given`; otherwise it takes a new
  generated one and `custom` is false. It brings no earlier alias.
- A target that `to` held takes each wording of the incoming name that it
  lacks, appended.
- **Open:** Decision 21 says a move never changes the wordings of a name
  held there, Decision 3 that the name takes its alias; appending leaves
  every wording it had as it was.
- For each group of incoming names that show as one name at the source
  (Decision 21), by the names its targets held in `to` show as:
  - none: its new names keep their links to each other;
  - one: each of its new names is linked to that name;
  - several: its new names arrive unlinked, and `apart` is set.
- `admit` changes no alias, category, link or existing wording of a name
  `to` held, and links no two of them.
- `given` rises over every alias it adds.
- The `Translation` maps every incoming id and every incoming
  `(id, number)`.

## The move

```rust
// crates/mdoc-vault/src/vault/moves.rs
pub enum MoveTo<'a> {
    Project(&'a str),
    NewProject(NewProject, Box<dyn FnOnce(&mut Project) + 'a>),
    Unfiled,
}
pub struct Moved {
    pub document: Document,
    pub project: Option<Project>,
    pub from: Owner,
    pub apart: bool,
    pub renumbered: usize, // names whose alias changed
}
impl Vault {
    pub fn move_document(&self, document: &str, to: MoveTo<'_>)
        -> Result<Moved, VaultError>;
}
```

- `move_document`, under `.lock`: reads the document, its own replies and
  both tables as stored; `Incoming::of`; `admit` into the destination, an
  empty table for Unfiled and a new Project; `translated` over the review
  and text; each reply's token names through `Translation::names`; one
  commit.
- It moves stored records only: the host saves an open tab of the
  document before and reloads it after.
- A reply that cannot be read for now refuses the move, and nothing is
  written.
- The move changes no table but the destination's: names it brought and
  names it left stay, unused (Decisions 34 and 37).
- Leaving Unfiled removes the document's own table in the same commit;
  entering Unfiled starts from an empty one.
- **Open:** Decision 37 says the source still holds the names. A table
  kept beside a document in a Project would keep a wording that Project
  forgets (Decision 33), so an Undo back to Unfiled keeps the aliases the
  Project gave.
- Undo of a move is `move_document` back to `Moved::from` and is never
  refused. Back in a Project every name is `Live` under its id and its
  occurrences take the same aliases; one that Project forgot meanwhile
  arrives under a fresh id.
- Deleting a Project with Move to Unfiled moves each document with this
  function, then removes the Project and its table.
- A Keep whose wording a name where the document went holds is asked
  again at its next open (Decision 17), read through the door.

## The commit

```rust
// crates/mdoc-vault/src/vault/commit.rs
enum Entry {
    Put { kind: ObjectKind, id: String, plain: Vec<u8> },
    Remove { kind: ObjectKind, id: String },
}
impl Vault {
    fn commit(&self, lock: &WriteLock<'_>, entries: Vec<Entry>)
        -> Result<(), VaultError>;
}
```

- The Vault replaces one sealed file at a time, so a commit of several is
  a journal: `commit.enc` at the Vault's root, sealed under a new
  `ObjectKind::Commit`, holding every entry.
- In order: every record is built in memory; `commit.enc` is written
  through a synced temp file and a rename, which is the commit point;
  each entry is applied as an ordinary sealed write or removal;
  `commit.enc` is removed.
- `commit.enc` is whole or absent; its temp file is swept as the others
  are.
- Applying an entry twice gives the same files.
- A handle that opens the Vault or takes `.lock`, and a read of a Project,
  Document, Reply or table that finds `commit.enc`, takes `.lock`,
  applies it whole and removes it before going on.
- **Open:** that includes `ReplyHandle`, which today writes nothing but
  new replies (#1091 Decision 20); left out, the Restore extension would
  read half a move.
- A move's entries: the Document, each reply whose tokens changed, the
  destination's table, a new Project's record, and the removal of the
  table of the Unfiled it left.
- **Open:** Decision 38 names both Projects; the source's table does not
  change, so it is not written.
- A commit that would seal over the Vault's file limit is
  `VaultError::TooLarge`, and nothing is written.
- `WriteStep` reports `ObjectKind::Commit` and each applied entry: the
  crash test of [#1590](https://github.com/lawkitt/mdoc/issues/1590)
  stops at each and finds, after reopening, the whole move or none of it.
