# Names

One table of names per Project and one door to it
([ADR 0134](../adr/0134-names-belong-to-the-project.md);
[#1527](https://github.com/lawkitt/mdoc/issues/1527), Decisions 24 to 44).
This file has the table and the door. The rest of the spec:

- [names-actions.md](names-actions.md): transactions, unused names,
  Unfiled and Undo;
- [names-saved.md](names-saved.md): what a document and a reply store;
- [names-moves.md](names-moves.md): a move;
- [names-commit.md](names-commit.md): its commit, and reads of one
  moment;
- [names-converter.md](names-converter.md): the one-time converter;
- [names-build.md](names-build.md): what is deleted, the invariants and
  the items.

A *name* is [CONTEXT.md](../../CONTEXT.md)'s Identity. A line starting
**Open:** is this spec's reading of a point the Decisions leave open.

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
}
```

- A table is sealed at `names/<owner id>.enc` under a new
  `ObjectKind::Names`, outside the manifest; deleting its Project or
  Unfiled Document removes it. `Project.mapping` and `Document.mapping` go.
- **Open:** Decision 35 says "on the stored Project". A record of its own
  keeps a name action from bumping the revision an open Unfiled document
  saves against.
- A missing names record is an empty table; one that does not open is
  `VaultError::Damaged`, never empty.
- Only the door and `admit` ([names-moves.md](names-moves.md)) change a
  table.
- A name is never removed, and its id never changes.
- An alias, current or earlier, belongs to one name of its table for good
  (Decision 27).
- A wording's number is its index. Wordings are appended only; an erased
  slot is never refilled.
- A name is *forgotten* when it has no wording left: computed, never
  stored.
- A name *shows as* the name at the end of its `merged_into` links: its
  occurrences show that name's alias.
- A group's *primary wording* is the fullest wording of the name it shows
  as: most characters as read (`view::unwrapped(view::wording(w))`, in
  NFC); on a tie one with no line-end hyphen, then one already NFC, then
  the lowest number. When that name has none, the same over the names
  merged into it. Computed.
- **Open:** Decision 4 says a reply restores one wording per name, not
  which. Today the review takes the fullest of the whole group, a merge
  target's pinned on a tie, and the Vault the shown name's first; this is
  one rule with no stored copy.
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
    Gone,          // the owner was deleted, or its document filed
    Store(String), // the write failed; nothing changed
}

pub trait Names: Send + Sync {
    fn revision(&self) -> u64;
    fn name(&self, id: &str) -> Option<NameView>;
    fn shown(&self, id: &str) -> Option<NameView>;
    fn names(&self) -> Vec<NameView>;
    fn alias_holder(&self, alias: &str) -> Option<NameId>;
    fn next_alias(&self, category: Category) -> String;

    fn name_wordings(&self, asked: &[(Category, &str)])
        -> Result<Vec<Named>, NameError>;
    fn add_wording(&self, name: &str, wording: &str)
        -> Result<NameRef, NameError>;
    fn new_name(&self, category: Category, wordings: &[&str],
        alias: Option<&str>) -> Result<Vec<NameRef>, NameError>;
    fn rename(&self, name: &str, alias: &str) -> Result<(), NameError>;
    fn set_category(&self, name: &str, category: Category)
        -> Result<(), NameError>;
    fn merge(&self, name: &str, into: &str) -> Result<(), NameError>;
    fn unmerge(&self, name: &str) -> Result<(), NameError>;
    fn forget(&self, name: &str) -> Result<(), NameError>;
}
```

```rust
// crates/mdoc-vault
impl Names for VaultNames {}
impl Vault {
    pub fn names(&self, owner: &Owner)
        -> Result<Arc<VaultNames>, VaultError>;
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
- `name_wordings`, one ask each, in order, in one transaction:
  - no name of that category that is not forgotten holds the wording as
    text: a new name with a generated alias, the wording its number 0;
  - the holders show as one name: the earliest holder and its number
    (Decision 24);
  - otherwise `Several`, and nothing is written: the mention stays a
    proposal under no name until the user picks one or New alias.
- **Open:** Decisions 3 and 25 keep such a wording apart, Decision 24
  promises every asker one pair; `Several` names nothing, because a new
  name per asker would add a holder each time. Which holder of one group
  answers is not decided either: the earliest here (#1589, gap 13).
- The review, not the table, decides that a wording is a form of a known
  name, and says so with `add_wording`: it gives the number the name holds
  it under, else appends.
- `new_name` always makes one name, in one transaction, holding
  `wordings` as numbers 0 on: New alias for some occurrences, a homonym.
  With `alias` it takes that alias as `rename` would, refused the same
  way, and no generated one is spent: today's split under a custom alias
  (`Mapping::Scoped`).
- `rename`: `InvalidAlias` unless `valid_replacement`; the name's own alias
  changes nothing; its own earlier alias is taken back; another name's
  alias, current or earlier, is `AliasHeld` (Decision 27). The old alias
  joins `earlier`. `custom` is false only for an alias taken back that
  parses as generated.
- `set_category`: a name with a generated alias takes its latest earlier
  generated alias of that category, else a new one; a custom alias stays.
- **Open:** Decision 32 does not list a change of category; it is a fact
  of the table, so it is an action.
- `merge`: `Merged` unless `name` shows as itself, `SameGroup` when `into`
  shows as `name`, `Forgotten` for either; it sets the link and nothing
  else (Decision 15). The two may differ in category, as today; each
  keeps its own.
- `unmerge` clears the link of `name`; names merged into it stay with it.
- `forget` erases every wording of `name` and of each name whose links
  pass through it (Decision 16); ids, aliases and links stay.
- Every action takes the name given, linked or not. The names list's row
  is a group: its Rename, category and Forget pass the name the group
  shows as, its Unmerge one linked name.
- **Open:** the Decisions do not say what a row's action targets, nor
  whether a merge may cross categories (#1589, gap 12).
- Not a name, Keep, an occurrence's assignment and a name's owner are the
  document's marks, by id, and change no table.
- **Open:** Decision 6a gives a wording a new name after Not a name;
  Decision 34 keeps the name, so marking it again finds the same one. In
  other documents the wording stays that name's; today it leaves the
  mapping when no other document uses it.
- On the uniffi surface a name is its `NameId`: `IdentityRow.id` and
  `owner`, `Mention.identity`, `LinkHint`, `HistoryStep.identity` and the
  `ReviewAction` targets stop being a review's own `u64`.
- Two names that show apart and hold one wording are a duplicate
  (Decision 25): computed from `names()`.
