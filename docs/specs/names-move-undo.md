# Names: the move and its Undo

A move is one commit, and its Undo is a move back that carries the
move's translation ([#1527](https://github.com/lawkitt/mdoc/issues/1527),
Decisions 7, 37 and 38). `admit` and `translated` are in
[names-moves.md](names-moves.md), the commit in
[names-commit.md](names-commit.md), the table in [names.md](names.md).
A review begun before the Vault joins a table the same way.

```rust
// crates/mdoc-vault/src/vault/moves.rs
pub enum MoveTo<'a> {
    Project(&'a str),
    NewProject(NewProject, Box<dyn FnOnce(&mut Project) + 'a>),
    Unfiled,
    /// Undo of the move that returned this `from` and `back`.
    Back(&'a Owner, &'a Translation),
}
pub struct Moved {
    pub document: Document,
    pub project: Option<Project>,
    pub from: Owner,
    pub back: Translation, // this move's, inverted
    pub apart: bool,
    pub renumbered: usize, // names applied in its text whose alias changed
}
impl Vault {
    pub fn move_document(&self, document: &str, to: MoveTo<'_>)
        -> Result<Moved, VaultError>;
}
```

## The move

- `move_document`, under `.lock`: reads the document, its own replies and
  both tables as stored; `Incoming::of`; `admit` into the destination, an
  empty table for a new Project and for an Unfiled document's first
  entry; `translated` over the review
  and text; each reply's token names through `Translation::names`; one
  commit.
- The moved document is not Ready (Decision 7), also when its text is the
  same byte for byte: `ready_fingerprint`, `names_checked_by_hand` and
  `counts` are cleared, and `scanned` when its review awaits discovery.
- It moves stored records only: the host saves an open tab of the
  document before and reloads it after.
- A reply that cannot be read for now refuses the move, and nothing is
  written.
- The move changes no table but the destination's: names it brought and
  names it left stay, unused (Decisions 34 and 37).
- An Unfiled document's table belongs to it for good (Decision 66).
  Leaving Unfiled keeps it, as any source keeps its table; entering
  Unfiled admits into it, empty the first time. Wordings left there are
  not reached by a Project's later Forget, as at any source.
- `MoveTo::NewProject`'s closure sets the new Project's skipped
  categories and the hints its document dismissed, as
  `move_document_to_new_project_with` does today; the hints' ids hold,
  because every name enters an empty table under its own id.
- Deleting a Project with Move to Unfiled moves each document with this
  function, then removes the Project and its table.
- A Keep whose wording a name where the document went holds is asked
  again at its next open (Decision 17), read through the door.

## What the handle knows after it

- Before the move releases `.lock`, the handle's `VaultNames` of the
  destination takes the table the commit wrote: the reload of the moved document
  that follows restores against a table that has its names.
- `admit_new`, the converter's commit and a commit finished at recovery
  do the same for the tables they wrote.
- The host then renders the destination's other open documents, as after
  any action on that table.
- Another process learns of it by `reload`, which it calls before it
  opens a document ([names-actions.md](names-actions.md)).
- A tab of the document that another window moved acts through
  `names_of` and gets `Gone` ([names-commit.md](names-commit.md)); it
  reloads the document where it is now.
- The tests: a document with a new name moved into a Project that has a
  tab open, then opened at once; a phone session joining a Project that
  is open elsewhere in the process.

## Undo

- Undo of a move is `MoveTo::Back` with that move's `from` and `back`,
  which the host keeps with its Undo. It is never refused for what
  changed since; a Project deleted since is `NotFound`.
- It carries the move's translation, because an ordinary move back
  cannot return a name whose id the move changed (Decision 67).
- Back in a Project, or in an Unfiled document's table, which still
  holds the names (Decisions 36, 37, 66), `back` returns every name to
  the id and numbers it had there, and its occurrences to the same
  aliases. A name forgotten since the move does not stand as `back`
  expects, so it is admitted as it comes: forgotten where the document
  is, it arrives forgotten; forgotten where it returns, under a fresh
  id. No wording comes back.
- A link the destination gave a name stays there; back at the source the
  name shows as the source links it.
- Any other move back is an ordinary move.

## Before the Vault

```rust
// crates/mdoc-vault/src/names.rs
impl Names for MemoryNames {}
impl MemoryNames {
    pub fn new() -> Arc<Self>;
    pub fn table(&self) -> NamesTable;
}
impl Vault {
    /// A review begun on a `MemoryNames` joins `owner`'s table.
    pub fn admit_new(&self, owner: &Owner, incoming: &Incoming)
        -> Result<Translation, VaultError>;
}
```

- A phone's `DocumentSession` names what it finds before
  `save_into_vault` or `join_project` gives it a Vault. Until then its
  review holds a `MemoryNames`: the table's rules over a `NamesTable` in
  memory, with no file.
- A session that has named nothing takes the `VaultNames` of the Project
  it joins at once (Decision 24).
- Otherwise its first save, or `join_project`, calls `admit_new`: one
  transaction that admits `Incoming::of` its table and review
  ([names-moves.md](names-moves.md)) into the new Unfiled Document's
  table or the Project's. The review is then `translated` and restored
  on that owner's `VaultNames`, before its text is written.
- So a review begun before the Vault names into `MemoryNames` and is
  admitted at its first save or join (Decision 51); Decision 24's one
  pair "before any saves" holds from the join on.
