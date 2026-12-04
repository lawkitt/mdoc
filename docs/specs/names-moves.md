# Names: a move

A move admits a document's names into the table it joins with one
function ([#1527](https://github.com/lawkitt/mdoc/issues/1527),
Decision 37). The table and the door are in [names.md](names.md), the
saved formats in [names-saved.md](names-saved.md), the commit in
[names-commit.md](names-commit.md); the converter, which uses the same
function, in [names-converter.md](names-converter.md).

## The function

```rust
// crates/mdoc-pii/src/names.rs
pub struct Translation {
    pub names: HashMap<NameId, NameId>,
    pub wordings: HashMap<NameRef, NameRef>,
    pub apart: bool,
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
    pub wordings: Vec<(WordingNo, String)>, // none: forgotten at the source
    pub slots: u32,                         // its wording numbers there
    pub merged_into: Option<NameId>,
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

- `Incoming::of` brings every name the saved review refers to, every name
  the document's own replies' tokens name, and each name on their merge
  links at the source.
- A name comes with the wordings the review refers to. The name a reply
  token's name shows as comes with its group's primary wording too, so
  the reply restores as it did (Decision 4). Any other the review gives
  no wording comes with its own longest. A move and its move back then
  add nothing to the table the document left.
- `translated` maps every reference and gives each applied occurrence the
  alias its name shows where it goes, a forgotten name's included, moving
  the positions after it. It clears `left_off`, whose wordings do not
  come.
- `admit` reads and writes no file, and decides everything before it
  changes `to`.
- `standing` is the one classification of an incoming id (Decision 28):
  `Live`, a name of that id with a wording; `Forgotten`, one with none;
  `Unknown`, no such id.
- With `back`, an incoming name is first read under the id, and its
  wordings under the numbers, that `back` gives, when that id stands in
  `to` as the name does at the source: `Forgotten` for a forgotten name,
  `Live` for any other. Otherwise it is admitted as it comes.
- A name forgotten at the source arrives forgotten (Decision 22): as the
  forgotten name of its id when `to` has one, a reference to a slot that
  one lacks taking number 0; else as a new name with `slots` erased
  slots, under its id when `Unknown` and a fresh id when that id is
  `Live`.
- **Open:** Decision 22 gives it a new id "if that id is taken there";
  taken by a forgotten name, this reuses that one (#1589, gap 14).
- Any other name whose id is `Live` is that name, which takes each
  wording brought that it lacks, appended.
- **Open:** Decision 21 says a move never changes the wordings of a name
  held there; without the appended one the document's reference would
  read nothing.
- Every other is a new name with the wordings it brings, numbered in
  their order: under its id when `Unknown`, a fresh id when `Forgotten`
  (Decision 28). Two incoming names never become one, and no wording is
  added to a name of another id.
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
  - several: each new name is linked to its own match, else unlinked,
    and `apart` is set.
- **Open:** Decision 3 gives a match the holder's alias, Decision 25
  joins no two names by itself. Here the match arrives linked, a name of
  its own that Unmerge parts, and a group counts as one holder; today's
  `plan_join` gives it the holder's id and skips a wording two hold
  (#1589, gap 2).
- A new name keeps its alias when no name of `to` holds or held it and it
  is not a generated alias at or below `given`; otherwise it takes a new
  generated one and `custom` is false. It brings no earlier alias.
- **Open:** Decision 7 renumbers a moved name; this keeps an alias `to`
  never held or gave, as Decision 22 does for a forgotten one and much as
  `plan_join` does today (#1589, gap 3).
- **Open:** a new name that arrives linked shows another's alias and
  still takes its own, shown after an Unmerge. Decision 6 accepts gaps in
  numbering; the alternative gives it none until then (#1589, gap 17).
- `admit` changes no alias, category, link or existing wording of a name
  `to` held, and links no two of them.
- `given` rises over every alias it adds.
- The `Translation` maps every incoming id and every incoming
  `(id, number)`, each to one of its own.

## The move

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
- Any other move back is an ordinary move.
- Deleting a Project with Move to Unfiled moves each document with this
  function, then removes the Project and its table.
- A Keep whose wording a name where the document went holds is asked
  again at its next open (Decision 17), read through the door.
