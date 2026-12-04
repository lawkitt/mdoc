# Names: transactions, unused names, Unfiled and Undo

Every name action is one Vault transaction, and a document's Undo issues
its opposite ([#1527](https://github.com/lawkitt/mdoc/issues/1527),
Decisions 34, 35, 36 and 39). The table and the door are in
[names.md](names.md).

## Transactions

- Every action takes `.lock`, checks its owner
  ([names-commit.md](names-commit.md)), reads the stored table, applies
  itself, writes it with `revision + 1`, replaces the handle's table in
  memory and releases (Decision 35).
- An action that is refused or changes nothing writes nothing.
- Reads answer from the handle's table in memory.
- A handle has one `VaultNames` per owner; every window of a process
  shares it.
- A scan names what it found in one `name_wordings` call.
- A name is in the table before any saved review or reply refers to it,
  so a crash between the two leaves a name unused, never a reference to
  no name.
- On `NameError::Store` the review changes nothing and shows the failure.
- After an action the host calls `Review::render`
  ([names-saved.md](names-saved.md)) in every open document of the owner;
  no document follows another, and nothing is compared at a save.
- A save of a document writes its text and references and no name.
- `reload` reads the stored table when its file changed. A host calls it
  when its app or window becomes active, then renders; the share
  extension reads `names_table` afresh for each reply.
- On `NameError::Gone` the handle drops that `VaultNames`, and the host
  reloads the document.
- A phone session holds the same `VaultNames` as the app's other open
  documents of that owner; its save's follow-and-retry loop goes.
- The desktop's queued Project write keeps the Project's name, colour,
  pin, lists, skipped categories and dismissed hints; no fold runs before
  it, and nothing waits on it to send text.
- A dismissed hint is a pair of ids, `Project.dismissed_hints:
  Vec<(NameId, NameId)>`, not of wordings: a Forget then leaves no
  wording of the name in its Project's record, with nothing to scrub.
  The desktop's Project write and a phone's save add them, as today; an
  Unfiled document's stay in its open review and go into a new Project
  with `MoveTo::NewProject`.
- A door action is no job on the window's writer: the lock orders it,
  and its owner check under the lock is what the writer's head would
  check (ADR 0130 rule 3).
- **Open:** [ADR 0130](../adr/0130-one-ordering-rule-for-vault-operations.md)
  rule 1 lets only writer jobs write the Vault; Decision 35 needs the
  name in the table when the action returns. Accepted, the ADR is
  amended with the PR that builds it; refused, a door action is a writer
  job and a mark waits on the writer.

## Unused names

- A name is *unused* when no document of its owner refers to it
  (Decision 34): `names_in_use` is the union of `DocumentSummary.names`,
  the ids each saved review refers to, kept in the manifest (format 3) as
  its other summaries are; the host adds its open reviews' ids.
- A reply's tokens do not count: Decision 34 says "no document uses".
- The Project page's Add a name is `name_wordings` with a guessed
  category: unused until a document names it, and proposed meanwhile.
- A name unused, a mark undone and a document deleted or moved away change
  no table.

## Unfiled

- An Unfiled document's table is `Owner::Document(id)`: the same door,
  actions, Undo and names list (Decision 36).
- It exists only while its document is Unfiled.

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
- **Open:** the Decisions name no table for a document not in the Vault
  yet. Such a session's names are the Project's from its join on, so
  Decision 24's one pair "before any saves" holds only after it.

## Undo

```rust
// crates/mdoc-pii/src/names.rs
pub enum NameStep {
    Rename { name: NameId, from: String, to: String },
    Category { name: NameId, from: Category, to: Category },
    Merge { name: NameId, into: NameId },
    Unmerge { name: NameId, from: NameId },
}
impl NameStep {
    pub fn undo(&self, names: &dyn Names) -> Result<(), NameError>;
    pub fn redo(&self, names: &dyn Names) -> Result<(), NameError>;
}
```

- A name action leaves its `NameStep` in the acting document's history
  (Decision 39).
- `undo` issues the opposite on the table as it is then: `rename` to
  `from`, `set_category` to `from`, `unmerge(name)`, `merge(name, from)`;
  `redo` issues the action again.
- The text a name action changes is made by `render`, in the acting
  document too, and is never replayed from history.
- Undo and Redo bring back a snapshot of the text (`review/history.rs`;
  the desktop editor's history), which may show an alias its name no
  longer has: the host applies `render` after every one, outside Undo as
  at open.
- An opposite the table refuses is skipped with a notice, and the step
  goes.
- A rename undone leaves the alias with its name, spent (Decision 27).
- Naming a wording, `add_wording` and `new_name` leave no `NameStep`: Undo
  takes back the document's references, and the name stays.
- New alias for some occurrences is `new_name` and those references
  pointed at it; its Undo points them back.
- Forget asks first, leaves no step and has no opposite.
- A `NameStep` whose name was forgotten since is skipped, and Undo leaves
  an occurrence of a name forgotten since where it is: it points none
  back to a name that still restores.
- **Open:** the Decisions do not say what Undo does past a Forget or a
  refused opposite; skipping fails closed (#1589, gap 10).
- A move ends the `NameStep`s before it: their ids are the table's the
  document left. The move's own Undo stays.
- **Open:** the Decisions do not say whether earlier steps cross a move,
  translated (#1589, gap 11).
