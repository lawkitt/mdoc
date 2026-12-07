# Names: what a document stores

A saved review keeps positions and references
([#1527](https://github.com/lawkitt/mdoc/issues/1527), Decision 33). The
table and the door are in [names.md](names.md); what a reply stores is in
[names-replies.md](names-replies.md).

## The saved review

```rust
// crates/mdoc-pii/src/saved.rs, format 3
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedReview {
    pub format: u32, // 3
    pub wordings: Vec<SavedWording>,
    pub pending: Vec<SavedMention>,       // in source order
    pub applied: Vec<SavedApplied>,       // in source order
    pub assignments: Vec<SavedAssignment>,
    pub exclusions: Vec<SavedExclusion>,  // Keep, Not a name
    pub left_off: Vec<NameRef>,           // a mark here that Undo took back
    pub owners: Vec<(NameId, NameId)>,    // a name, the name it belongs to
    pub annotation_counters: Vec<(u64, u64)>,
    pub provenance_id: u64,
    pub next_id: u64,
    pub manual_priority: u64,
    pub awaiting_discovery: bool,
}
pub struct SavedWording {
    pub id: u64,
    pub name: Option<NameRef>, // None: `Named::Several`, not picked yet
    pub category: Option<Category>, // set while `name` is None
    pub mentions: Vec<Range<usize>>,
    pub source: Option<u64>,   // the spelling it came from
    pub keep: Option<bool>,
    pub keep_default: bool,
    pub priority: u64,
    pub detected: bool,
    pub recognizer: Option<Recognizer>,
    pub mid_sentence: bool,
    pub cues: Option<Vec<Cue>>, // None: every mention counts
    pub managed: bool,
    pub own: Option<NameRef>,
    pub seed: Option<NameRef>, // a user link: the name it moved from
    pub automatic: bool,
    pub every_mention: bool,
    pub surname: bool,
}
pub enum Cue { Before(usize), After(usize) } // where a label is read
pub struct SavedMention { pub id: u64, pub wording: u64, pub range: Range<usize> }
pub struct SavedApplied { pub id: u64, pub range: Range<usize>, pub name: NameRef }
pub struct SavedAssignment { pub id: u64, pub range: Range<usize>, pub name: NameId }
pub struct SavedExclusion {
    pub id: u64,
    pub range: Range<usize>,
    pub name: Option<NameId>, // the name whose wording it is, if any
    pub silent: bool,         // Not a name
}

impl Review {
    pub fn save(&self, text: &str) -> Result<SavedReview, Unrecorded>;
    pub fn restore(saved: SavedReview, text: &str, names: Arc<dyn Names>,
        history: u64) -> Result<Self, RestoreError>;
    pub fn render(&self, text: &str) -> Vec<(Range<usize>, String)>;
}
pub enum RestoreError { Newer(u32), Unconverted, Mismatch, UnknownName(NameId) }
```

- A saved review holds no alias and no wording as text: `"PERSON_1"` and
  `"Boris"` appear in its document's record only inside `markdown`.
- A pending mention's and an exclusion's wording is the text at its range;
  an applied occurrence's alias is the text at its range, and its wording
  is `name.wording` in the table.
- A date of birth's cue keeps a kind and a position, never its label's
  text (Decision 97): `Before(at)` is the label `text` reads before `at`,
  `After(at)` the one it reads after. A save places each label at the
  first of the review's own range starts (`Before`) or ends (`After`)
  where `text` reads it, so `save` takes the text it is saved with. A
  label read at none of them saves the wording's cues as `None`: every
  mention counts, never fewer than before.
- A user link keeps its `seed`, the name its spelling was moved from
  (Decision 98), so the review reads it as reassigned after a reopen; a
  link propagation made has none.
- A wording no name was picked for keeps its category, which neither the
  table nor the text holds for it; a category is no alias and no wording.
- Format 2's `identities`, `steps`, `normalized`, `occupied_tokens`,
  `reserved_tokens`, the policy's `edited`, `retired`, `primary`,
  `absorbed` and `dropped`, a variant's `original` and `replacement`, and
  its `category` once it has a name are not stored: each is read from
  the table or the text.
- `restore` checks that every range and cue position lies on character
  boundaries, that each list is in source order, that applied ranges do
  not overlap and each holds a `valid_replacement`, and that every id is a
  name of the table.
- `UnknownName` and `Mismatch` open no review, and no save replaces a
  review that did not open, because it is the only record of what the
  document's aliases stand for.
- Format 1 or 2 is `Unconverted`: no version reads it.
- `render` gives, for each applied occurrence whose text is not the alias
  of the name it shows as, the edit that makes it so. A forgotten name
  shows as itself, so its occurrences keep its own alias.
- At open, and after every action on its owner's table, the host applies
  `render`'s edits as one edit outside Undo; a document opened so is saved.
- A closed document's text therefore takes a rename, a merge, an Unmerge
  or a Forget of a merged name at its next open. Until then it keeps the
  old alias, which still restores: an occurrence restores by its
  reference, and the alias stays its name's.
- An occurrence restores to `wordings[wording]` of its own name, whatever
  that name is merged into (Decision 4); an erased one shows its alias.
- `Vault::text_for_ai` and `text_for_ai_in` send the stored text with
  `render`'s edits applied against the table read under the same lock;
  the connector's receipt carries that table's revision
  ([names-commit.md](names-commit.md)).
- So text that leaves a closed document carries the aliases its names
  show as now, and its stored text stays as it is (Decision 54).
- A move rewrites a saved review with `SavedReview::translated`
  ([names-moves.md](names-moves.md)).
- An `owners` pair is read while its first name is no Person or
  Organization and its second is one, as `set_owner` asks today; a merged
  owner reads as the name it shows as.

## What a document may send written out

- Readiness, `check_selection` and a review's proposals of known names
  read every wording of the owner's table, through `RestoreMap` built
  from `Names::names()`. A document that holds one is
  `NamesNotReplaced`, with three exceptions.
- Not a name is the document's own mark: a wording inside one of its
  Not a name exclusions is not counted, also when another document
  replaces it, as today (`not_names_of`). It is the only wording of its
  table a document sends written out whatever other documents do.
- A Keep wording (an exclusion that is not silent, with its name) is
  excused as a `left_off` one is, below: a Keep or a hand mark gives the
  wording a table name at once, so the Project knows it only through this
  document. Two documents that both keep it are both Ready; once another
  replaces it, the keeper is not.
- `left_off` lists the wordings whose mark here Undo took back, until the
  document names one again, as references (Decision 55). The review keeps
  it, outside its undo history: the host reads `Review::marks()` before
  an Undo and hands them to `Review::took_back` after it, and a mark of
  the wording again, a Redo's included, drops it. A mark is a replaced
  occurrence's wording or a wording marked by hand and still proposed
  (#1451, marked by mistake); a proposal a scan or the table seeded is
  none, so it neither leaves a wording off nor ends it. The review does
  not propose a left-off wording again, by group and wording as the Vault
  reads it, so `remaining()` leaves it out; `Review::left_off()` gives
  the host what to leave out of the names it checks an open document
  against. The Vault stores it as
  sent and never works it out: an alias typed over is no Undo, so nothing
  is left off and the wording counts.
- A Keep or `left_off` wording is not counted only while no other
  document of the owner hides a name of its group (replaces it, or
  assigns it) and no reply of this document names one. That is read at `readiness` and at every outbound read, under the
  lock that reads the Document and the table, from the manifest checked
  against the stored records then (a rescan), `DocumentSummary.hidden`
  and `ReplySummary.names` ([names-actions.md](names-actions.md)), never
  a handle's copy; it is never stored. A document or reply of the owner
  that does not open for now excuses nothing.
- So saves write the manifest with the debounced writes, as before: the
  read rescans under the lock instead (Decision 77, as built). The test:
  two handles, the second saving a document that uses a wording the
  first's document left off, then the first's outbound read and
  `record_ai_read`.
- So once another document replaces that wording, or a reply restores
  it, this one is `NamesNotReplaced` until it replaces the wording or
  marks it Not a name: Copy for AI, Share and the connector send no
  wording another document hides.
- The test: a mark undone in one document, the same wording replaced in
  another; the first is not Ready, and nothing of it leaves. Likewise a
  Keep; a proposal pending in another document hides nothing.
- This narrowed `left_off` is Decision 55: without it an Undo would
  leave its document not Ready until the name is forgotten.

## Wording numbers

- A reference `(name, wording)` reads the same text for as long as that
  wording is not forgotten.
- Naming a wording, `add_wording` and `admit` append: no number moves.
- A merge and an Unmerge move no wording: each name keeps its own, so
  `(A, 2)` reads the same before, during and after.
- A Forget erases text in place; the numbers stay taken.
- A wording the user gives to another name is `add_wording` there and the
  document's references pointed at the new pair; the old slot stays with
  its name.
- Adjust Words names the new text (`name_wordings`, or `add_wording` on
  the same name) and points the occurrence at it.
