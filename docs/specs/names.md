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
- [names-moves.md](names-moves.md): `admit`, the function of a move;
- [names-move-undo.md](names-move-undo.md): the move and its Undo, and
  a review begun before the Vault;
- [names-commit.md](names-commit.md): its commit, and reads of one
  moment;
- [names-converter.md](names-converter.md): the one-time converter;
- [names-deleted.md](names-deleted.md): what is deleted;
- [names-build.md](names-build.md): the invariants and the items.

A *name* is [CONTEXT.md](../../CONTEXT.md)'s Identity.

## The table

```rust
// crates/mdoc-vault/src/names.rs, replacing mapping.rs
pub enum Owner { Project(String), Document(String) } // Document: Unfiled

#[derive(Clone, Serialize, Deserialize)]
pub struct NamesTable {
    pub revision: u64,               // +1 per transaction
    pub names: Vec<Name>,            // in creation order
    pub given: Vec<(Category, u64)>, // highest number given
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Name {
    pub id: NameId,
    pub alias: String,
    pub custom: bool,
    pub earlier: Vec<String>,
    pub category: Category,
    pub wordings: Vec<Option<String>>, // index: WordingNo; None: erased
    pub merged_into: Option<NameId>,
    pub changed: u64, // revision of its last alias, category or link
}
```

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
- A wording's number is its index. Wordings are appended only; an erased
  slot is never refilled.
- A name is *forgotten* when it has slots and every one is erased:
  computed, never stored. A name with no slot is not: it holds an alias
  and a link only.
- A name *shows as* the name at the end of its `merged_into` links, and
  its occurrences show that name's alias. A forgotten name shows as
  itself whatever its link: nothing of it is sent or restored under a
  live name's alias.
- A group's *primary wording*, which a reply restores, is in
  [names-replies.md](names-replies.md).
- A generated alias is `<TOKEN>_<n>`, `n` the first number above `given`
  whose alias no name holds or held; `given` rises with it and with every
  custom alias of that shape.

## The door

```rust
// crates/mdoc-pii/src/names.rs, replacing numbering.rs
pub type NameId = String; // 32 lowercase hex digits
pub type WordingNo = u32;
#[derive(Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NameRef { pub name: NameId, pub wording: WordingNo }

pub struct NameView {
    pub id: NameId,
    pub alias: String,
    pub custom: bool,
    pub earlier: Vec<String>,
    pub category: Category,
    pub wordings: Vec<(WordingNo, Arc<str>)>, // not erased
    pub forgotten: bool,
    pub merged_into: Option<NameId>,
}
pub enum Named { One(NameRef), Several(Vec<NameId>) }
pub enum NameError {
    Unknown(NameId),
    Forgotten(NameId),
    AliasHeld { alias: String, by: NameId },
    InvalidAlias,
    Merged(NameId),
    SameGroup,
    NotMerged,
    NoWording,
    NoAlias(Category),
    OtherCategory, // merge: change its category first
    Changed,       // undo, redo: the table is not as the step left it
    Gone,          // the owner, or the acting document's place in it
    Store(String), // the write failed; nothing changed
}

pub trait Names: Send + Sync {
    fn revision(&self) -> u64;
    fn name(&self, id: &str) -> Option<NameView>;
    fn shown(&self, id: &str) -> Option<NameView>;
    fn names(&self) -> Vec<NameView>;
    fn alias_holder(&self, alias: &str) -> Option<NameId>;
    fn next_alias(&self, category: Category) -> Option<String>;

    fn name_wordings(&self, asked: &[(Category, &str)])
        -> Result<Vec<Named>, NameError>;
    fn add_wording(&self, name: &str, wording: &str)
        -> Result<NameRef, NameError>;
    fn new_name(&self, category: Category, wordings: &[&str],
        alias: Option<&str>) -> Result<Vec<NameRef>, NameError>;
    fn rename(&self, name: &str, alias: &str)
        -> Result<NameStep, NameError>;
    fn set_category(&self, name: &str, category: Category)
        -> Result<NameStep, NameError>;
    fn merge(&self, name: &str, into: &str)
        -> Result<NameStep, NameError>;
    fn unmerge(&self, name: &str) -> Result<NameStep, NameError>;
    fn forget(&self, name: &str) -> Result<(), NameError>;
    fn undo(&self, step: &mut NameStep) -> Result<(), NameError>;
    fn redo(&self, step: &mut NameStep) -> Result<(), NameError>;
}
```

```rust
// crates/mdoc-vault
impl Names for VaultNames {}
impl Vault {
    /// For the names list, which acts for no document.
    pub fn names(&self, owner: &Owner)
        -> Result<Arc<VaultNames>, VaultError>;
    /// For a review: `owner`'s table, each action also checking that
    /// `document` is still `owner`'s (names-commit.md).
    pub fn names_of(&self, document: &str, owner: &Owner)
        -> Result<Arc<dyn Names>, VaultError>;
    pub fn names_in_use(&self, owner: &Owner)
        -> Result<HashSet<NameId>, VaultError>;
}
impl VaultNames {
    pub fn table(&self) -> Arc<NamesTable>;
    pub fn reload(&self) -> Result<bool, VaultError>;
}
```

- `Vault::reply_names` and `ReplyHandle::names_table`, which read a table
  with what it is read for, are in [names-commit.md](names-commit.md).
- `mdoc-pii` owns the door's types and trait; `mdoc-vault` owns the table,
  `VaultNames` and `admit`; the reference model and the names list's
  stand-in implement `Names`.
- A review holds an `Arc<dyn Names>` and no list of names: every alias,
  category, wording and link it shows is read through it, and its indexes
  are built from it.
- `name` answers for a forgotten name too, with no wording; `alias_holder`
  answers for earlier aliases; `next_alias` previews and gives nothing.
- Generated numbers stop at `MAX_ALIAS_NUMBER`, read or given; then
  `next_alias` is `None`, giving one `NoAlias`.
- `name_wordings`, one ask each, in order, in one transaction:
  - no name of that category that is not forgotten holds the wording as
    text: a new name with a generated alias, the wording its number 0;
  - the holders show as one name: the group's root when it holds the
    wording, else the group's earliest holder, and its number
    (Decisions 24, 46);
  - otherwise, two holders that are apart, `Several` (Decision 46), and
    no name is made for that ask: the mention stays a proposal under no
    name until the user picks one or New alias. The other asks of the
    call are named as usual.
- An occurrence whose mark Undo took back is not asked: its name comes
  back ([names-actions.md](names-actions.md), Undo; Decision 71).
- The review, not the table, decides that a wording is a form of a known
  name, and says so with `add_wording`: it gives the number the name holds
  it under, else appends.
- `new_name` always makes one name, in one transaction, holding
  `wordings` as numbers 0 on: New alias for some occurrences, a homonym.
  With `alias` it takes that alias as `rename` would, refused the same
  way, and no generated one is spent: today's split under a custom alias
  (`Mapping::Scoped`). With no wording it is `NoWording`.
- `rename`: `InvalidAlias` unless `valid_replacement`; the name's own alias
  changes nothing; its own earlier alias is taken back; another name's
  alias, current or earlier, is `AliasHeld` (Decision 27). The old alias
  joins `earlier`. `custom` is false only for an alias taken back that
  parses as generated.
- `set_category` is an action, with its opposite (Decision 47). It
  changes the name `name` shows as and every name whose links pass
  through that one, as Forget does (Decision 16), so a group's live names
  share one category; its opposite carries the whole group back
  (Decision 72), tested on a linked name.
- Members already forgotten stay (Decision 83).
- Each changed name with a generated alias takes its current or latest
  earlier generated alias of that category (the one it showed last;
  Decisions 87, 88), else a new one; a custom alias stays.
- `merge`: `Merged` unless `name` shows as itself, `SameGroup` when `into`
  shows as `name`, `Forgotten` for either, and `OtherCategory` when the
  two differ in category: the user changes its category first
  (Decision 48). It sets the link and nothing else (Decision 15).
- `unmerge` clears the link of `name`; names merged into it stay with it.
- `forget` erases every wording of `name` and of each name whose links
  pass through it (Decision 16), and gives one with no slot an erased
  one; ids, aliases and links stay. A name merged into another and
  forgotten alone then shows its own alias, not the group's.
- Every other action on a forgotten name is `Forgotten`: none adds a
  wording, renames it or moves its link.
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
