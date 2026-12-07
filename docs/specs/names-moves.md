# Names: admitting a document's names

A move admits a document's names into the table it joins with one
function ([#1527](https://github.com/lawkitt/mdoc/issues/1527),
Decision 37). The table and the door are in [names.md](names.md), the
saved formats in [names-saved.md](names-saved.md) and
[names-replies.md](names-replies.md), the move that calls it and its
Undo in [names-move-undo.md](names-move-undo.md); the converter, which
calls it too, in [names-converter.md](names-converter.md).

```rust
// crates/mdoc-pii/src/names.rs
pub struct Translation {
    pub names: HashMap<NameId, NameId>,
    pub wordings: HashMap<NameRef, NameRef>,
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
    pub forgotten: bool,
    pub wordings: Vec<(WordingNo, String)>, // those that come
    pub slots: u32,                         // its wording numbers there
    pub merged_into: Option<NameId>,        // None when forgotten
}
impl Incoming {
    pub fn of(from: &NamesTable, review: Option<&SavedReview>,
        replies: &[NameId]) -> Self;
}
/// `back`: for Undo of a move, that move's translation, inverted.
pub fn admit(incoming: &Incoming, to: &mut NamesTable,
    back: Option<&Translation>,
    new_id: &mut dyn FnMut() -> NameId) -> Translation;
```

## What comes

- `Incoming::of` brings the names the saved review's wordings, applied
  occurrences and assignments refer to, the names the document's own
  replies' tokens name, and each name on their merge links at the source.
- An exclusion, a `left_off` reference and an `owners` pair bring no
  name: a Keep or a Not a name would carry along a name the document
  never used, with a wording of another document.
- A name comes with the wordings the review's references give, and no
  other. The primary wording of the group a reply token's name shows in
  comes too, with the name that holds it, so the reply restores as it
  did where the destination links that name no differently (Decision 4).
- With `back`, a token's name that `back` maps brings no such wording:
  it returns to its own id, and restores as the source links it there.
  So an Undo of a move adds the source no wording that only the
  destination's links gave the reply (invariant 10).
- With `back`, `admit` also passes over a name that only a merge link
  brings and `back` does not map: one the destination's links alone
  reached, which the source never held. Its link's other end arrives as
  the source links it. The test: a document using X, moved from A into
  a table that links X to Y, then moved back: A's table as it was.
- Any other, a name on a merge link or one only an assignment refers to,
  comes with no wording: an alias and a link, which arrives, when new,
  as a name with no slot. No wording crosses that the document and its
  replies do not use, and a move and its move back add no wording to the
  table the document left.
- A forgotten name comes with `forgotten` set, its `slots` and no link.
  So a move and its move back can grow the erased count of a name
  forgotten where the document left, and a name forgotten in either
  table since the move comes back forgotten under a fresh id
  ([Undo](names-move-undo.md#undo)); no wording crosses (Decision 104).
- `translated` maps every reference and gives each applied occurrence the
  alias its name shows where it goes, a forgotten name's included, moving
  the positions after it. It sets an exclusion's `name` to `None` when
  that name did not come, drops an `owners` pair unless both its names
  came, and clears `left_off`.

## Admitting

- `admit` reads and writes no file, and decides everything before it
  changes `to`.
- `standing` is the one classification of an incoming id (Decision 28):
  `Live`, a name of that id that is not forgotten; `Forgotten`, one that
  is; `Unknown`, no such id.
- With `back`, an incoming name is first read under the id, and its
  wordings under the numbers, that `back` gives, when that id stands in
  `to` as the name does at the source: `Forgotten` for a forgotten name,
  `Live` for any other. Otherwise it is admitted as it comes.
- A name forgotten at the source arrives forgotten (Decision 22) and
  linked to nothing. Where its id is `Forgotten` in `to`, it is that
  name, which takes erased slots up to `slots` so every number brought
  keeps one of its own, when that name shows the alias it has in the
  text, or `to` gave that alias to another name (Decision 60).
  Otherwise it is a new name with `slots` erased slots, under its id
  when `Unknown`, else a fresh id, its alias by the rule below.
- Any other name whose id is `Live` is that name, which takes each
  wording brought that it lacks, appended, and keeps the link it has in
  `to`; nothing it had changes (Decision 61).
- The destination's links win (Decisions 21, 62): a name `Live` there shows
  as it does there. Its occurrences take that group's alias and still
  restore their own wordings; a reply's token of it restores that
  group's primary wording, which may be another name's than before the
  move. The test: a reply of a document moved into a table that has its
  name merged elsewhere.
- Every other is a new name with the wordings it brings, numbered in
  their order, or with no slot: under its id when `Unknown`, a fresh id
  when `Forgotten` (Decision 28). Two incoming names never become one,
  and no wording is added to a name of another id.
- A new name's *match* (Decision 3) is the name M of `to` as it stood
  before the call when some name there, not forgotten and of its
  category, holds a wording it brings; every such holder shows as M; and
  no incoming name that shows apart from it at the source brings one of
  those wordings.
- For each group of incoming names that show as one name at the source,
  a single name included (Decision 21), by what the `Live` names its
  members are, and the names they match, show as in `to`:
  - none: its new names keep their links to each other;
  - one: each of its new names is linked to that name, and shows its
    alias;
  - several: each new name is linked to its own match, else unlinked.
- So a match arrives linked, a name of its own that Unmerge parts, and
  a merged group counts as one holder (Decision 63).
- No new name is linked into a group of another category (Decision 73),
  such as a `Live` root the destination recategorized. It arrives
  unlinked and keeps its category. A wording it shares with that group is
  then held by one name of each category, never `Several`:
  `name_wordings` answers each ask with the holder of the category
  asked, and the names list shows the two as a duplicate (Decision 25),
  which the user resolves by changing a category and merging
  (Decision 75). The test: such an arrival, then that
  wording asked under each category.
- A new name, under a fresh id too (Decision 60), keeps its alias when
  no name of `to` holds or held it; otherwise it takes a new generated
  one and `custom` is false. It brings no earlier alias
  (Decision 64).
- A new name that arrives linked shows another's alias and still takes
  its own, shown after an Unmerge (Decision 65).
- `admit` changes no alias, category, link or existing wording of a name
  `to` held, links no two of them, and links no forgotten name to
  anything.
- `given` rises over every alias it adds.
- The `Translation` maps every incoming id and every incoming
  `(id, number)`, each to one of its own, so it inverts.
