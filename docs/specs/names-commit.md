# Names: the commit and one moment's reads

A move changes several records all or nothing, and no reader puts
together records of two moments
([#1527](https://github.com/lawkitt/mdoc/issues/1527), Decision 38;
[#1590](https://github.com/lawkitt/mdoc/issues/1590)). The move is in
[names-moves.md](names-moves.md), the table in [names.md](names.md).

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
  crash test of #1590 stops at each and finds, after reopening, the whole
  move or none of it.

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

- The journal covers a crash, not a reader paused across a whole move:
  one that read a reply before it and the table after would restore a
  name the reply's owner forgot.
- So what is put together is read under one `.lock`, after any
  `commit.enc` is applied: a reply, its owner and that owner's table
  (`reply_names`; `names_table` for a reply not saved yet); a Document
  and its table (`text_for_ai`, `text_for_ai_in`, `known_identities`,
  `readiness`).
- A reply's save reads the table and writes the reply under one lock.
- Outside an open document a reply is restored from `reply_names`, read
  anew each time. An open document's replies restore through the door,
  and the host reads them again after a move and when `reload` reports a
  change.
- The connector's receipt names the table too: `ReadAt::names` is the
  revision of the table the text was checked against, and
  `record_ai_read` answers `Ok(None)` when it moved, as for the Document's
  and the Project's. A name made in the Project between the check and the
  release bumps neither of those two.
- A door action checks its owner under the lock, as stored: a Project
  that exists, or a Document that exists and is Unfiled; otherwise
  `NameError::Gone`, and nothing is written. A tab that has not yet
  reloaded after its document was filed cannot bring the removed table
  back.
- The tests: a reader paused between its reads while a move commits; a
  connector read with a name made before its release; a mark from a tab
  whose document has just been filed.
