# Names: transactions, ordering, unused names, Unfiled and Undo

Every name action is one Vault transaction, and a document's Undo issues
its opposite ([#1527](https://github.com/lawkitt/mdoc/issues/1527),
Decisions 34, 35, 36 and 39). The table and the door are in
[names.md](names.md).

## Transactions

- Every action takes `.lock`, checks its owner
  ([names-commit.md](names-commit.md)), reads the stored table, applies
  itself, writes it with `revision + 1` and releases (Decision 35).
- An action that is refused or changes nothing writes nothing.
- Before it releases, written or not, the handle's table in memory
  becomes the stored one it read: a name an action answers with is one
  the handle's reads know.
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
  when its app or window becomes active and before it opens a document,
  then renders; the share extension reads `names_table` afresh for each
  reply.
- A move, `admit_new` and the converter's commit put the table they
  wrote in the handle's `VaultNames` before they release the lock
  ([names-move-undo.md](names-move-undo.md)).
- On `NameError::Gone` the host reloads the document where it is now,
  and the handle drops the `VaultNames` of an owner that is gone.
- A phone session holds the same `VaultNames` as the app's other open
  documents of that owner; its save's follow-and-retry loop goes.
- A dismissed hint is a pair of ids, `Project.dismissed_hints:
  Vec<(NameId, NameId)>`, not of wordings: a Forget then leaves no
  wording of the name in its Project's record, with nothing to scrub.
  A phone's save adds them, as today; an Unfiled document's stay in its
  open review and go into a new Project with `MoveTo::NewProject`.

## Ordering

- A door action runs when it is issued, under `.lock`, and is no job on
  the desktop window's writer (Decision 50). Under the lock it checks its owner as
  stored, and through `names_of` the acting document's place in it,
  which is what the writer's head would check (ADR 0130 rule 3).
- A writer job that reads names (a move, a Project's delete, an export,
  a save of a document or a reply) reads the stored tables under the
  lock when it reaches the head: every action that returned before then
  is in what it reads. No job folds or writes names first, so rule 2's
  "names fold into the Project first" has nothing left to do, and
  `fold_members` and `write_now` go.
- The desktop's queued Project write goes (Decision 35):
  `write_project`, `ProjectsState.unwritten` and `keep_fields`. The
  window holds no Project field that waits to be written.
- What is left of a Project's record (its name, colour, pin, lists,
  skipped categories and dismissed hints) changes by one
  `Vault::update_project` job on the writer per change. It sets that
  field of the stored record and nothing else, and the window shows it
  after commit (rule 4). A job whose Project is gone is dropped.
- The tests, beside ADR 0130's interleaving test, whose random steps
  gain the door's actions:
  - a mark made while a move of its document waits: the move brings the
    name;
  - a mark, a rename and a Forget from a tab whose document has moved to
    another Project, or was filed, and has not reloaded: `Gone`, and no
    table changes;
  - a Forget from a member's tab after its Project's delete ran: `Gone`;
  - a Project's rename queued behind a move into it: both land.
- [ADR 0130](../adr/0130-one-ordering-rule-for-vault-operations.md)
  rule 1 lets only writer jobs write the Vault; the PR that builds the
  door amends it (Decision 50).

## Unused names

- A name is *unused* when no document of its owner refers to it
  (Decision 34): `names_in_use` is the union of `DocumentSummary.names`,
  the ids each saved review's wordings, applied occurrences and
  assignments refer to, kept in the manifest (format 3) as its other
  summaries are; the host adds its open reviews' ids. An exclusion, a
  `left_off` reference and an `owners` pair use no name.
- A reply's tokens do not count: Decision 34 says "no document uses".
- The Project page's Add a name is `name_wordings` with a guessed
  category: unused until a document names it, and proposed meanwhile.
- A name unused, a mark undone and a document deleted or moved away change
  no table.

## Unfiled

- An Unfiled document's table is `Owner::Document(id)`: the same door,
  actions, Undo and names list (Decision 36).
- It belongs to that document for good: filing the document keeps it,
  and deleting the document removes it (Decision 66).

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

## Undo

```rust
// crates/mdoc-pii/src/names.rs
pub enum NameStep {
    Rename { name: NameId, from: String, to: String },
    Category { name: NameId, from: Vec<(NameId, Category)>, to: Category },
    Merge { name: NameId, into: NameId },
    Unmerge { name: NameId, from: NameId },
}
```

- A name action leaves its `NameStep` in the acting document's history
  (Decision 39).
- `Names::undo` issues the opposite: `rename` to `from`, each name of
  `from` back to its category, `unmerge(name)`, `merge(name, from)`;
  `redo` issues the action again. A `Category` step's `from` is every
  name the action changed (Decision 72).
- Each checks and acts under one lock. `undo` acts only while the table
  is as the step left it: the alias is `to`; `name`'s group is the names
  of `from`, each of category `to`;
  `name` is linked to `into`; `name` has no link. `redo` acts only while
  it is as the step found it. Otherwise `Changed`, and nothing is
  written: an Undo never takes back another document's later rename or
  merge.
- The text a name action changes is made by `render`, in the acting
  document too, and is never replayed from history.
- Undo and Redo bring back a snapshot of the text (`review/history.rs`;
  the desktop editor's history), which may show an alias its name no
  longer has: the host applies `render` after every one, outside Undo as
  at open.
- An opposite the table refuses, `Changed` included, is skipped with a
  notice, and the step goes.
- A rename undone leaves the alias with its name, spent (Decision 27).
- Naming a wording, `add_wording` and `new_name` leave no `NameStep`: Undo
  takes back the document's references, and the name stays.
- New alias for some occurrences is `new_name` and those references
  pointed at it; its Undo points them back.
- Forget asks first, leaves no step and has no opposite.
- A `NameStep` whose name was forgotten since is skipped, and Undo leaves
  an occurrence of a name forgotten since where it is: it points none
  back to a name that still restores (Decision 52).
- A move ends the `NameStep`s before it: their ids are the table's the
  document left. The move's own Undo stays (Decision 53).
- While the document's window is open, until a move, the review keeps,
  per occurrence whose mark Undo took back, the name it had. A new mark
  of that occurrence takes that name back, even where `name_wordings`
  would answer `Several` (Decision 71). Nothing of it is saved.
