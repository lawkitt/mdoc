# Names: the commit and one moment's reads

A move changes several records all or nothing, and no reader puts
together records of two moments
([#1527](https://github.com/lawkitt/mdoc/issues/1527), Decision 38;
[#1590](https://github.com/lawkitt/mdoc/issues/1590)). The move is in
[names-moves.md](names-moves.md), the table in [names.md](names.md). A
review begun before the Vault joins a table in one such transaction.

## The commit

```rust
// crates/mdoc-vault/src/vault/commit.rs
enum Entry {
    Put { kind: ObjectKind, id: String, plain: Vec<u8> },
    Remove { kind: ObjectKind, id: String },
}
/// `commit.enc`: what the commit publishes, and no record.
struct Listed { kind: ObjectKind, id: String, put: bool }
impl Vault {
    fn commit(&self, lock: &WriteLock<'_>, entries: Vec<Entry>)
        -> Result<(), VaultError>;
}
```

The Vault replaces one sealed file at a time, so a commit of several is
staged, then published by one small record. In order:

1. Every record is built in memory, and each `Put` is sealed as the file
   it will be, for its own kind and id. One over the Vault's file limit
   is `VaultError::TooLarge` with that kind and id, as for any write,
   and nothing is written.
2. Each entry's folder takes a new file, a `Put`'s made if missing: one
   that does not is an error, and nothing is published. Each sealed `Put` is then written and synced to
   `commit/<kind>-<id>.enc`, in a folder at the Vault's root that no scan
   lists.
3. `commit.enc` at the root, sealed under a new `ObjectKind::Commit`,
   lists every entry as a `Listed`. It is written through a synced temp
   file and a rename, which is the commit point.
4. Each staged file is renamed over its destination, and each removal is
   done.
5. `commit.enc` is removed.

- No total limits a commit's records: an owner whose records together
  exceed the file limit commits, each record within it.
- A commit lists at most what one sealed record holds, about a million
  entries: a longer listing is `VaultError::TooLarge` for
  `ObjectKind::Commit`, and nothing is written (Decision 103).
- `commit.enc` is whole or absent; its temp file is swept as the others
  are.
- With `commit.enc`, finishing renames each staged file still there over
  its destination, does each removal, and removes `commit.enc`. A staged
  file already gone was published, so finishing twice gives the same
  files.
- Without it, a file in `commit/` belongs to a commit that never
  happened and is swept.
- A handle that opens the Vault or takes `.lock`, and a read of a Project,
  Document, Reply or table that finds `commit.enc`, takes `.lock` and
  finishes it before going on.
- `Vault::refresh` and `ReplyHandle::refresh` take `.lock`, finish a
  `commit.enc` and scan under the lock: a scan beside a commit would
  list half of it. So the Restore extension's `ReplyHandle`, which today
  writes nothing but new replies (#1091 Decision 20), finishes a pending
  commit it finds (Decision 68).
- The commit, and a finish by the handle that finds one, note each entry
  in that handle's summaries and written revisions as an ordinary write
  and removal do, `DocumentSummary.names` included, and its tables as
  [below](#the-handle-after-a-commit): `documents_in`,
  `names_in_use` and the next save's revision check read the commit.
- A `commit.enc` the handle's key does not open is never finished,
  removed or passed over. An open goes on to its key check without it:
  a key that opens nothing is `VaultError::WrongKey`, as today, and
  nothing is written. Under the Vault's own key it is
  `VaultError::Damaged` for `ObjectKind::Commit`, which every read and
  write above answers while it lies there.
- A move's entries: the Document, the destination's table and a new
  Project's record; its exit records stay where they are. The source's table,
  which a move does not change, is not written (Decision 69).
- A Project's delete is one commit too: each Document's move, or the removal
  of it with its replies, original, exit records and table; then its own
  replies, AI activity, exit records, record and table. So is a Document's.
- `WriteStep` reports each staged write, `ObjectKind::Commit`, and each
  rename and removal: a crash at any of them leaves, after reopening, the
  whole move or delete, or none of it.

## The handle after a commit

- Before a move releases `.lock`, the handle's `VaultNames` of the
  destination takes the table the commit wrote: the reload of the moved
  document that follows restores against a table that has its names.
- `admit_new` and a commit finished at recovery do the same for the
  tables they wrote.
- The host then renders the destination's other open documents, as after
  any action on that table.

## One moment

```rust
// crates/mdoc-vault/src/vault: replies.rs, readiness.rs
impl Vault {
    /// A reply and the table it restores from.
    pub fn reply_names(&self, reply: &str)
        -> Result<(Reply, NamesTable), VaultError>;
}
impl ReplyHandle {
    pub fn names_table(&self, owner: &ReplyOwner)
        -> Result<NamesTable, VaultError>;
}
pub struct ReadAt { pub document: u64, pub project: u64, pub names: u64 }
```

- The commit covers a crash, not a reader paused across a whole move:
  one that read a reply before it and the table after would restore a
  name the reply's owner forgot.
- So what is put together is read under one `.lock`, after any
  `commit.enc` is finished: a reply, its owner and that owner's table
  (`reply_names`; `names_table` for a reply not saved yet); a Document
  and its table (`text_for_ai`, `text_for_ai_in`, `known_identities`,
  `readiness`).
- An Undo of a hand mark hands its name back in one transaction with the
  check that nothing else uses it (`Names::hand_back`): under the lock,
  the Vault's door reads the manifest, `DocumentSummary.names` and
  `ReplySummary.names`, and the names other documents' doors on this
  handle bound, saved or not; a document not saved yet counts every
  such use, its own too. A manifest it cannot read counts as a use
  ([names-saved.md](names-saved.md)).
- A reply's save, and its edit, read the table and write the reply under
  one lock.
- Outside an open document a reply is restored from `reply_names`, read
  anew each time. An open document's replies restore through the door,
  and the host reads them again after a move and when `reload` reports a
  change.
- The connector's receipt names the table too: `ReadAt::names` is the
  revision of the table the text was checked against, and
  `Vault::exit(Exit::Connector)` answers `Ok(None)` when it moved, as for the Document's
  and the Project's. A name made in the Project between the check and the
  release bumps neither of those two.

## The owner check

- Every door action, `undo` and `redo` included, checks its owner under
  the lock, as stored: a Project that exists, or a Document that exists
  and is Unfiled. Otherwise `NameError::Gone`, and nothing is written.
- A review acts through `names_of(document, owner)`, with the owner its
  tab read the document under. Each of its actions also checks, under
  that lock, that the stored Document is still `owner`'s: in that
  Project, or that Unfiled Document itself. Otherwise `Gone`.
- So a tab that has not reloaded since another window moved its document
  to another Project, filed it, took it out or deleted it cannot name,
  rename, merge or forget in the table the document left, nor bring a
  removed table back.
- The names list acts for no document and takes `names(owner)`. So does
  the review of a document not stored yet, which nothing can have moved.
- Both read from the owner's one `VaultNames`.

## Versions

- Each name of a table, each document and each AI Reply keeps a version: one
  count per device that changed it, under the id in `device.enc`. A transfer
  tells by it an edit on one device from edits on both
  ([ADR 0127](../adr/0127-cross-device-p2p-vault-transfer.md)).
- The write raises it, over the stored version: no caller does, and a stale
  copy lowers none. A document or reply is raised by each write of it, a name
  only by a write that changes it.
- A version compares copies of one record of one owner: a name's in a table
  it joins starts there.

## Before the Vault

- A phone's `DocumentSession` names what it finds before
  `save_into_vault` or `join_project` gives it a Vault. Until then its
  review holds a `MemoryNames`: the table's rules over a `NamesTable` in
  memory, with no file.
- Once its Vault is open, that table draws the Vault's numbers
  (`Vault::counter`), so its names keep them wherever they are filed. A letter
  begun before that counts from 1: its first save, or a move, may renumber a
  name, and a copy made before reads as its own names in its box only.
- A session that has named nothing takes the `VaultNames` of the Project
  it joins at once (Decision 24).
- Otherwise its first save, or `join_project`, calls `admit_new`: one
  transaction that admits `Incoming::of` its table and review
  ([names-moves.md](names-moves.md)) into the new Unfiled Document's
  table or the Project's, each name and wording under its own id. The
  review then takes that owner's `VaultNames` for its door, and its text
  the aliases they show, before it is written (Decision 51).
- Decision 24's one pair "before any saves" holds from the join on.
