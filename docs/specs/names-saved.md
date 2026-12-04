# Names: what a document and a reply store

A saved review keeps positions and references; a reply keeps its tokens
and their names' ids ([#1527](https://github.com/lawkitt/mdoc/issues/1527),
Decision 33). The table and the door are in [names.md](names.md).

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
    pub left_off: Vec<NameRef>,           // named here, then taken back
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
    pub mentions: Vec<Range<usize>>,
    pub source: Option<u64>,   // the spelling it came from
    pub keep: Option<bool>,
    pub keep_default: bool,
    pub priority: u64,
    pub detected: bool,
    pub recognizer: Option<Recognizer>,
    pub mid_sentence: bool,
    pub cues: Option<Vec<Cue>>,
    pub managed: bool,
    pub own: Option<NameRef>,
    pub automatic: bool,
    pub every_mention: bool,
    pub surname: bool,
}
pub struct SavedMention { pub id: u64, pub wording: u64, pub range: Range<usize> }
pub struct SavedApplied { pub id: u64, pub range: Range<usize>, pub name: NameRef }
pub struct SavedAssignment { pub id: u64, pub range: Range<usize>, pub name: NameId }
pub struct SavedExclusion {
    pub id: u64,
    pub range: Range<usize>,
    pub name: Option<NameId>,
    pub silent: bool, // Not a name
}

impl Review {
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
- Format 2's `identities`, `steps`, `normalized`, `occupied_tokens`,
  `reserved_tokens`, the policy's `edited`, `retired`, `primary`,
  `absorbed` and `dropped`, and a variant's `original`, `replacement` and
  `category` are not stored: each is read from the table or the text.
- Its fields are public plain data, so the converter builds one.
- `restore` checks that every range lies on character boundaries, that
  each list is in source order, that applied ranges do not overlap and
  each holds a `valid_replacement`, and that every id is a name of the
  table.
- `UnknownName` and `Mismatch` open no review, and no save replaces a
  review that did not open, because it is the only record of what the
  document's aliases stand for.
- Format 1 or 2 is `Unconverted`: only the converter reads it.
- `render` gives, for each applied occurrence whose text is not the alias
  of the name it shows as, the edit that makes it so; a forgotten name
  still has its alias.
- At open, and after every action on its owner's table, the host applies
  `render`'s edits as one edit outside Undo; a document opened so is saved.
- A closed document's text therefore takes a rename, a merge or an
  Unmerge at its next open. Until then it keeps the old alias, which
  still restores: an occurrence restores by its reference, and the alias
  stays its name's.
- An occurrence restores to `wordings[wording]` of its own name, whatever
  that name is merged into (Decision 4); an erased one shows its alias.
- `Vault::text_for_ai` and `text_for_ai_in` send the stored text with
  `render`'s edits applied against the table read under the same lock;
  the connector's receipt carries that table's revision
  ([names-commit.md](names-commit.md)).
- **Open:** the Decisions leave a closed document's text as stored until
  its next open. Sent so after an Unmerge, an occurrence would carry the
  other name's alias, and a reply to it would restore the wrong person.
- A move rewrites a saved review with `SavedReview::translated`
  ([names-moves.md](names-moves.md)).
- `left_off` lists the wordings this document named and took back, by
  Undo of the mark or by Not a name, until it names one again: today's
  `Mapping::leave_off` and `not_names_of`, as references. A name one of
  the document's replies names is never left off.
- Readiness, `check_selection` and a review's proposals of known names
  read every wording of the owner's table, through `RestoreMap` built
  from `Names::names()`, less this document's `left_off`.
- **Open:** Decision 34 keeps a name whose mark was undone, and does not
  say whether its document must still replace that wording. `left_off`
  keeps today's answer, not there; without it an Undo would leave its
  document not Ready until the name is forgotten.
- An `owners` pair is read while its first name is no Person or
  Organization and its second is one, as `set_owner` asks today; a merged
  owner reads as the name it shows as.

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

## Replies

```rust
// crates/mdoc-vault/src/records.rs
pub struct Reply {
    pub id: String,
    pub owner: ReplyOwner,
    pub title: String,
    pub source_app: Option<String>,
    pub markdown: String,          // as received
    pub created: u64,
    pub tokens: Vec<ReplyToken>,   // in order
}
pub struct ReplyToken {
    pub start: usize,
    pub end: usize,
    pub name: Option<NameId>,      // None: an unresolved token
}
```

- `bindings` and the optional token list go: every reply has its tokens.
- At a save each alias-shaped token (`RestoreMap::tokens` over every
  alias, current and earlier, of the owner's table, forgotten names'
  included) takes the id of the name that holds that alias; no tab hands
  a save its own reading.
- A token that is an alias as written names that alias's holder, which
  is exact, because an alias has one name for good. A looser spelling of
  a generated alias (`date-1` for `DATE_1`) names its holder only where
  no alias as written covers that text: today's matcher gives the loose
  reading first, so a custom `PERSON-1` would be read as `PERSON_1`'s
  name.
- A token names the alias's own holder, never the name it shows as:
  links are followed when it restores.
- **Open:** text sent while X was merged into Y carries Y's alias, so
  after an Unmerge its reply restores Y where the text stood for X
  (#1589, gap 8).
- A token restores to the primary wording of the group its name shows in,
  read through `view::wording` unless a URL or an e-mail address, as
  today; a token of a forgotten or unknown name stays as written.
- A reply restores from its owner's table as it is at that moment: a
  Project's, or its Document's Project's, or that Document's own.
- **Open:** a reply to text copied before its document moved is read
  against the table the document is in at the save, where its aliases may
  be other names'. Decision 37 translates saved replies only (#1589,
  gap 7).
- The reply box, the Reply view, the Reply page, the Restore extension and
  `deliver_reply` read tokens and restore the same way, from the door,
  `reply_names` or `names_table`, a reply and its table as of one moment
  ([names-commit.md](names-commit.md)); none keeps a binding to rebind.
- A reply is written once, except that a move translates its tokens'
  names.
- **Open:** Decision 37 applies a move's translation to "its saved
  replies". Here that is the tokens' ids only; `markdown` stays as
  received.
- Promote to Document restores the reply as above; promoted into Unfiled,
  the new document's table starts with the names the reply's tokens
  restore, admitted with `admit`.
