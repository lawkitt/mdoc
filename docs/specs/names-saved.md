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
- A token restores to the primary wording of the group its name shows in;
  a token of a forgotten or unknown name stays as written.
- A reply restores from its owner's table as it is at that moment: a
  Project's, or its Document's Project's, or that Document's own.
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
