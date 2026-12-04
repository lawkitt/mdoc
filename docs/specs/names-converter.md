# Names: the converter

The first launch of the new version converts every document once, with
the move's function ([#1527](https://github.com/lawkitt/mdoc/issues/1527),
Decision 40). `admit` is in [names-moves.md](names-moves.md), the commit
in [names-commit.md](names-commit.md), the new formats in
[names-saved.md](names-saved.md).

```rust
// crates/mdoc-convert (the Windows hub's path)
pub struct Converted { pub failed: Vec<Failed> }
pub struct Failed { pub document: String, pub title: String, pub reason: String }
pub fn convert(vault: &Vault) -> Result<Converted, VaultError>;

// crates/mdoc-vault: all it calls, beside `admit`
impl Vault {
    pub fn unconverted(&self) -> Result<Vec<Owner>, VaultError>;
    /// A record's JSON, unsealed, whatever its format.
    pub fn raw(&self, kind: ObjectKind, id: &str) -> Result<Vec<u8>, VaultError>;
    pub fn commit_converted(&self, owner: &Owner, table: NamesTable,
        documents: Vec<Document>, replies: Vec<Reply>) -> Result<(), VaultError>;
}
```

- Each app calls `convert` at launch, before any document opens; it
  converts each owner `unconverted` lists, one commit per owner that also
  drops the owner's `mapping`, and a converted owner is not listed again.
- A Project or Document record that still has a `mapping` is
  `VaultError::Unconverted` to every reader but `raw`: it never loads as
  a record with an empty table, and no write drops its `mapping`.
- `mdoc-convert` holds the only readers of the old formats, as verbatim
  serde copies: the old `Mapping`, `Identity`, `Reply` and `Binding`, and
  format 1 and 2 of `SavedReview` with `fill_keys`.
- An owner's table starts as its old mapping: each identity a name with
  its id, alias, earlier aliases, category, custom flag, link and
  wordings in their order; one with no wording a forgotten name with one
  erased slot; `given` kept.
- An alias two identities of an old mapping held stays with the one
  whose current alias it is, else with the earliest, and the other loses
  it.
- An id `folded` into an identity reads as that identity's, in reviews
  and replies. A Not a name note becomes its document's `left_off`
  reference ([names-saved.md](names-saved.md)), and goes when its name no
  longer holds that wording.
- A Project's dismissed hints become pairs of the ids of the names whose
  primary wordings they were; a pair that names none is dropped, so no
  wording stays in the Project's record.
- Each document, oldest first, is then admitted: its saved review's
  identities, each with the wordings the review holds, forgotten when the
  table's name of that id is, are an `Incoming` for `admit` into that
  table, and the review is written in format 3 with `translated`.
- Alias text no review covers is given its reference. A 0.4.0 move
  cleared the review and kept the text, and a Forget leaves its alias in
  the text outside the review; in the new format only a reference keeps
  such an alias from naming someone else after a move. Each token of the
  text that no occurrence of the review covers and that is, as written,
  an alias of the old mapping, current or earlier, becomes an applied
  occurrence of that alias's name: under its first wording, or the
  erased slot of a forgotten one. A document with no review gets one
  made of these.
- A document with such a token whose alias two identities held is
  `failed`: the converter does not guess.
- Each reply's tokens take their names from its `tokens` and `bindings`;
  one saved without tokens is read once, alias by alias, against its
  bindings.
- A document whose review does not fit its text or whose record does not
  open is `failed`: left as stored, named to the user, and not opened by
  this version.
- **Open:** Decision 40 says such a document is named; it does not say
  what remains of it.
- The converter and `raw` go in the version after 0.5.0
  ([#1603](https://github.com/lawkitt/mdoc/issues/1603)).
