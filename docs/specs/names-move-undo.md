# Names: the move and its Undo

A move is one commit, and its Undo is a move back that carries the
move's translation ([#1527](https://github.com/lawkitt/mdoc/issues/1527),
Decisions 7, 37 and 38). `admit` and `translated` are in
[names-moves.md](names-moves.md), the commit in
[names-commit.md](names-commit.md), the table in [names.md](names.md).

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
  empty table for Unfiled and a new Project; `translated` over the review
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
- Leaving Unfiled removes the document's own table in the same commit;
  entering Unfiled starts from an empty one.
- `MoveTo::NewProject`'s closure sets the new Project's skipped
  categories and the hints its document dismissed, as
  `move_document_to_new_project_with` does today; the hints' ids hold,
  because every name enters an empty table under its own id.
- **Open:** Decision 37 says the source still holds the names. A table
  kept beside a document in a Project would keep a wording that Project
  forgets (Decision 33), so an Undo back to Unfiled keeps the aliases the
  Project gave.
- Deleting a Project with Move to Unfiled moves each document with this
  function, then removes the Project and its table.
- A Keep whose wording a name where the document went holds is asked
  again at its next open (Decision 17), read through the door.

## What the handle knows after it

- Before the move releases `.lock`, the handle's `VaultNames` of the
  destination takes the table the commit wrote, and that of an Unfiled
  owner the move removed is dropped: the reload of the moved document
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
- **Open:** Decision 37 calls Undo a move back. An ordinary one cannot
  return a name whose id the move changed (#1589, gap 6), so Undo carries
  the move's translation.
- Back in a Project, `back` returns every name to the id and numbers it
  had there, and its occurrences to the same aliases. A name forgotten
  since the move does not stand as `back` expects, so it is admitted as
  it comes: forgotten where the document is, it arrives forgotten;
  forgotten where it returns, under a fresh id. No wording comes back.
- Back to Unfiled, the table the move removed is gone, so the names
  enter an empty table under the ids and aliases they have now.
- A link the destination gave a name stays there; back at the source the
  name shows as the source links it.
- Any other move back is an ordinary move.
