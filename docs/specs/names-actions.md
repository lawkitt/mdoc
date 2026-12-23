# Names: transactions, ordering, unused names, Unfiled and Undo

Every name action is one Vault transaction, and a document's Undo issues
its opposite ([#1527](https://github.com/lawkitt/mdoc/issues/1527),
Decisions 34, 35, 36 and 39). The table and the door are in
[names.md](names.md).

## Transactions

- Every action takes `.lock`, checks its owner
  ([names-commit.md](names-commit.md)), reads the stored table, applies
  itself, writes it with `revision + 1` and releases (Decision 35).
- Before it releases, written or not, the handle's table in memory
  becomes the stored one it read: a name an action answers with is one
  the handle's reads know.
- A handle has one `VaultNames` per owner; a process's windows share
  it.
- A scan names what it found in one `name_wordings` call.
- A name is in the table before any saved review or reply refers to it,
  so a crash between the two leaves a name unused, never a reference to
  no name.
- On `NameError::Store` the review changes nothing and shows the failure.
- No document follows another, and nothing is compared at a save: each open
  one renders from the table ([names-saved.md](names-saved.md)).
- A save of a document writes its text and references and no name.
- `reload` reads the stored table. A host calls it when its app or window
  becomes active and before it opens a document, then renders; and before
  each review action, so that none acts on a name forgotten or merged
  through another handle since. The share extension reads `names_table`
  afresh for each reply.
- On `NameError::Gone` the host reloads the document where it is now,
  and the handle drops the `VaultNames` of an owner that is gone.
- A dismissed hint is a pair of ids, not of wordings: a Forget then leaves
  no wording of the name in its Project's record.
  A phone's save adds them; an Unfiled document's stay in its
  open review and go into a new Project with the move that makes it.

## Ordering

- A door action runs when it is issued, under `.lock`, and is no job on
  the desktop window's writer (Decision 50). Under the lock it checks its owner as
  stored, and through `names_of` the acting document's place in it,
  which is what the writer's head would check (ADR 0130 rule 3).
- A writer job that reads names (a move, a Project's delete, an export,
  a save of a document or a reply) reads the stored tables under the
  lock when it reaches the head: every action that returned before then
  is in what it reads.
- The window holds no Project field that waits to be written.
- What is left of a Project's record (its name, colour, pin, lists,
  skipped categories and dismissed hints) changes by one
  `Vault::update_project` job on the writer per change. It sets that
  field of the stored record and nothing else, and the window shows it
  after commit (rule 4). A job whose Project is gone is dropped.

## Unused names

- A name is *unused* when no document of its owner refers to it
  (Decision 34): `names_in_use` is the union of `DocumentSummary.names`,
  the ids each saved review's wordings, applied occurrences and
  assignments refer to, kept in the manifest (format 3) as its other
  summaries are; the host adds its open reviews' ids. An exclusion, an
  `owners` pair and a wording with no mention use no name.
- A reply's tokens do not count (Decision 34).
- The Project page's Add a name is `name_wordings` with a guessed
  category: unused until a document names it, and proposed meanwhile.
- A name unused, a mark undone and a document deleted or moved away change
  no table.

## Unfiled

- An Unfiled document's table is `Owner::Document(id)`: the same door,
  actions, Undo and names list (Decision 36).
- It belongs to that document for good: filing keeps it,
  and deleting the document removes it (Decision 66).

## Undo

- A name action leaves its `NameStep` in the acting document's history
  (Decision 39), built from the table as stored, never from the window's
  copy: after another tab's rename, `from` is that tab's alias.
- An Undo never takes back another document's later rename or merge, even
  one renamed back since (Decision 52): it acts only while the table is as
  the step left it, a Redo only while it is as the step found it. The
  document's own later steps don't block it (Decisions 84, 89).
- `render` makes the text a name action changes, in the acting document
  too; history never replays it.
- Undo and Redo bring back a snapshot of the text (`review/history.rs`;
  the desktop editor's history), which may show an alias its name no
  longer has: the host renders after each, outside Undo
  (`Review::rendering`, `on_render`).
- An opposite the table refuses, `Changed` and a `Category` Undo's
  `NoAlias` included, is skipped with a notice, and the step goes
  (Decision 85).
- A rename undone leaves the alias with its name, spent (Decision 27).
- A find names its wording with no `NameStep`. A wording New alias, Same as
  or Fix the words brought leaves one: Undo points the references back and
  takes the wording back ([names-wordings.md](names-wordings.md)); the name
  stays.
- Forget asks first, leaves no step and has no opposite.
- Fix the words is a `Correct` per name it narrows, whose Undo puts the old
  text back ([names-saved.md](names-saved.md#references)).
- A `NameStep` whose name was forgotten since is skipped with a notice;
  Undo leaves an occurrence of a name forgotten since where it is
  (Decision 52). Keep, Review again and Not a name refuse one: its alias
  is all a move back can restore it by.
- A move ends the `NameStep`s before it: their ids are the table's the
  document left. The move's own Undo stays (Decision 53).
- While the document's window is open, until a move, the review keeps,
  per occurrence whose mark Undo took back, the name it had. A new mark
  of that occurrence takes that name back, even where `name_wordings`
  would answer `Several` (Decision 71). Nothing of it is saved.
