# Names: the converter

The first launch of the new version converts every document once, with
the move's function ([#1527](https://github.com/lawkitt/mdoc/issues/1527),
Decision 40). `admit` is in [names-moves.md](names-moves.md), the commit
in [names-commit.md](names-commit.md), the new formats in
[names-saved.md](names-saved.md) and [names-replies.md](names-replies.md).

```rust
// crates/mdoc-convert (the Windows hub's path)
pub struct Converted { pub failed: Vec<Failed> }
pub struct Failed { pub document: String, pub title: String, pub reason: String }
pub fn convert(vault: &Vault) -> Result<Converted, VaultError>;

// crates/mdoc-vault: all it calls, beside `admit`
impl Vault {
    /// The owners with a record of an old shape.
    pub fn unconverted(&self) -> Result<Vec<Owner>, VaultError>;
    /// Under one `.lock`: reads `owner`'s records and table, calls `f`,
    /// commits what it answers. `Ok(false)`: `owner` is no longer listed.
    pub fn convert_owner(&self, owner: &Owner,
        f: &mut dyn FnMut(OwnerRecords) -> ConvertedOwner)
        -> Result<bool, VaultError>;
}
pub struct OwnerRecords {             // JSON, unsealed, whatever its shape
    pub table: NamesTable,            // empty when none is stored
    pub project: Option<Vec<u8>>,
    pub documents: Vec<(String, Option<Vec<u8>>)>, // None: does not open
    pub replies: Vec<(String, Option<Vec<u8>>)>,
}
pub struct ConvertedOwner { pub table: NamesTable, pub project: Option<Project>,
    pub documents: Vec<Document>, pub replies: Vec<Reply> }
```

## Old shapes

- A record is of an *old shape* when its JSON, read as a value before any
  record is built from it, has: a `mapping` key (a Project, a Document);
  a `review` whose `format` is below 3, or a place in its Project's
  `unconverted` (a Document); a `bindings` key or no `tokens` list (a
  Reply).
- An Unfiled document that named nothing has no `mapping` key, which is
  not written empty; its review's format finds it, and its replies'
  shape finds them.
- Such a record is `VaultError::Unconverted` to every reader but `convert_owner`,
  never `Damaged`: it does not load as a record with an empty table, and
  no write drops its `mapping`.
- `Vault::open`'s check lists it with its owner's records, under its
  title and Project read from that JSON, with `unconverted: true` in its
  summary, and not among the damaged. A record of no known shape is
  `Damaged`, as today.
- `unconverted` answers from those summaries with each such record's
  owner: its Project, or the Unfiled Document it is or belongs to.

## The run

- Each app calls `convert` at launch, before any document opens. It
  converts each owner listed, one commit per owner: `convert_owner`
  writes the table, the Project's record without its `mapping` and with
  its hints as ids (`project`), and each document and reply that
  converted.
- Each owner converts under one `.lock`, in one `convert_owner`: its
  records and table are read, admitted and committed under it, and an
  owner no longer listed then is passed over. So two apps converting at once never commit a table
  read before the other's commit, nor undo a Forget made since.
- A document that fails is left as stored, and an Unfiled one keeps its
  `mapping`. Its owner is listed again at the next launch: what is still
  old is tried again, against the owner's table as it is then, and named
  again while it fails. An owner with nothing old left is not listed.
- A Project's document with no review has no old shape of its own once
  its Project's `mapping` is gone. So the converted Project's record
  lists each such document that failed, `Project.unconverted: Vec<String>`,
  and a document listed there is of an old shape (`Unconverted`, listed
  by `unconverted`) until a later run converts it and takes it off. The
  tests: such a document failed, then `refresh` and a relaunch.
- `mdoc-convert` holds the only readers of the old formats, as verbatim
  serde copies: the old `Mapping`, `Identity`, `Reply` and `Binding`, and
  format 1 and 2 of `SavedReview` with `fill_keys`.

## The table

- An owner's table starts as its old mapping: each identity a name with
  its id, alias, earlier aliases, category, custom flag, link and
  wordings in their order; `given` kept.
- An identity with no wording that the old mapping calls forgotten
  (`Mapping::is_forgotten`: no Not a name note, and its group restores
  nothing) is a forgotten name with one erased slot and no link. Any
  other with no wording is a name with no slot: a merge root that
  Not a name emptied is not forgotten, and still names its group.
- An old group of several categories is split (Decision 74): a member
  whose category differs from its root's loses its link and shows as
  itself. One of the root's category whose links passed through such a
  member is linked to the root, and still shows as it. The test: a
  Person linked to an Organization linked to a Person. No notice: each occurrence restores its own wording
  (Decision 4).
- An alias two identities of an old mapping held stays with the one
  whose current alias it is, else with the earliest, and the other loses
  it.
- An id `folded` into an identity reads as that identity's, in reviews
  and replies.
- A Not a name note of the mapping is its document's mark (Decision 49):
  it becomes that document's Not a name mark, an exclusion, as the
  review's own marks do. `left_off` starts empty: it holds only marks
  Undo took back (Decision 55).
- A Project's dismissed hints become pairs of the ids of the names whose
  primary wordings they were; a pair that names none is dropped, so no
  wording stays in the Project's record.

## Each document

- Each document, oldest first, is admitted: its saved review's
  identities, each with the wordings the review holds, forgotten when the
  table's name of that id is, are an `Incoming` for `admit` into that
  table, and the review is written in format 3 with `translated`.
- The converter never guesses what a token of the text stood for. Take a
  token no occurrence of the review covers that is, as written, an
  alias, current or earlier, of the owner's table:
  - under a review that fits its text, the review is the record of what
    was replaced, and the token stays text;
  - except a forgotten name's generated alias, which becomes an applied
    occurrence of that name on its erased slot: Forget leaves it outside
    the review, today's move reads it as that name's (`reserve_strays`),
    and it restores nothing;
  - a forgotten name's custom alias there is Forget's trace or a plain
    word: the document is `failed`;
  - a document with no review (a 0.4.0 move cleared it and kept the
    text) gets one made of its tokens that are generated aliases: only a
    replacement writes that shape, and `relink` reads it so today. Each
    is an applied occurrence of that alias's name, under its first
    wording or a forgotten one's erased slot; a name with no slot fails
    the document;
  - a custom alias as a token of such a document is a replacement or a
    plain word: `failed`;
  - an alias two identities of the old mapping held: `failed`.
- Each reply's tokens take their names from its `tokens` and `bindings`;
  one saved without tokens is read once, alias by alias, against its
  bindings, and a token no binding names stays unresolved.
- A document whose review does not fit its text, whose record does not
  open, or that a rule above fails is `failed`: left as stored, named to
  the user with the reason, and `Unconverted` to this version.
- So its old review keeps its wordings as text, which a later Forget in
  its Project does not reach, and the rules above fail every document
  with no review that holds a custom alias as a word, which today's
  `relink` reads as an occurrence. Both are accepted (Decision 70).
- The converter and `convert_owner` go in the version after 0.5.0
  ([#1603](https://github.com/lawkitt/mdoc/issues/1603)).
