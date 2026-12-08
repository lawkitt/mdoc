# Names: what a reply stores

A reply keeps its tokens and their names' ids, and restores from its
owner's table ([#1527](https://github.com/lawkitt/mdoc/issues/1527),
Decisions 4 and 33). The table and the door are in [names.md](names.md),
the saved review in [names-saved.md](names-saved.md).

## The record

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
- `ReplySummary.names`, the ids its tokens name, is kept in the manifest
  as a document's are ([names-actions.md](names-actions.md)).

## Reading its tokens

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
- Text sent while X was merged into Y carries Y's alias, so after an
  Unmerge its reply restores Y, the name it showed (Decision 56).
- A reply's save reads the table and writes the reply under one lock
  ([names-commit.md](names-commit.md)).
- A reply to text copied before its document moved is read against the
  table the document is in at the save, where its aliases may be other
  names' (Decision 57).

## Restoring

- A group's *primary wording* is the fullest wording of the name it shows
  as: most characters as read (`view::unwrapped(view::wording(w))`, in
  NFC); on a tie one with no line-end hyphen, then one already NFC, then
  the lowest number. When that name has none, the same over the names
  merged into it. Computed, never stored (Decision 58).
- A token restores to the primary wording of the group its name shows in,
  read through `view::wording` unless a URL or an e-mail address, as
  today; a token of a forgotten or unknown name stays as written.
- A forgotten name shows as itself, so its token restores nothing,
  whatever it was merged into; the test is a reply saved after a merged
  name was forgotten alone.
- A reply restores from its owner's table as it is at that moment: a
  Project's, or its Document's Project's, or that Document's own. After
  a move that is the destination's, with its links
  ([names-move-undo.md](names-move-undo.md)).
- The reply box, the Reply view, the Reply page, the Restore extension and
  `deliver_reply` read tokens and restore the same way, from the door,
  `reply_names` or `names_table`, a reply and its table as of one moment
  ([names-commit.md](names-commit.md)); none keeps a binding to rebind.

## Changing a reply

- The reply box's later edits keep the reply:
  `Vault::update_shared_reply(id, from, title, markdown)` stays. It
  keeps the id, so a Document promoted from the reply still points at
  it, with its app and creation time and its owner, and writes `title`,
  `markdown` and `tokens` together under one lock. `NotFound` once the reply is
  deleted, as today. A reply a Project owns stays there: once its
  document has left that Project, the box's next edit saves a new reply.
- A token whose alias the stored reply already binds takes that id:
  after a move that is the translated one, whatever the destination
  gives its alias (Decision 59). So within one reply an alias names one
  name (Decision 76), and which of two such tokens an edit kept does not matter. Only
  an alias new to the reply is read from the owner's table, as a new
  save reads it. The tests: a reply moved into a table where another
  name holds its token's alias, then edited elsewhere; and an edit there
  that adds a second such token and deletes the first.
- `update_shared_reply_bound`, `save_shared_reply_bound` and the tab's
  reading they carried go.
- Nothing else changes a reply's `markdown`. A move translates its
  tokens' ids only; `markdown` stays as received (Decision 59).
- Promote to Document restores the reply as above; promoted into Unfiled,
  the new document's table starts with the names the reply's tokens
  restore, admitted with `admit` ([names-moves.md](names-moves.md)).
