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
- A custom alias held as written that the matcher also reads as a
  generated alias (`PERSON-1`, not `PERSON__1`), where any handoff carried
  that alias for someone else than it reads, reads as no one until Who is
  names it, copied itself or not (#1810): a copy carrying both Anna's
  `PERSON-1` and Carl's `PERSON_1` leaves it to Who is.
- A token names the alias's own holder, never the name it shows as:
  links are followed when it restores.
- Text sent while X was merged into Y carries Y's alias, so after an
  Unmerge its reply restores Y, the name it showed (Decision 56).
- A reply's save reads the table and writes the reply under one lock
  ([names-commit.md](names-commit.md)).
- Where an alias came from (#1781, replacing Decision 57): an alias the
  handoffs of the owner's documents carried names the one name they all
  read it as now, and no one where they disagree; one no handoff carried
  names its holder. A move's entry reads as its name while that name
  holds the alias, else as no one, for a reply from its own document or
  its Project as a whole. Text nobody recorded never restores the name a
  move's collision gave its alias.
- A member's copy made outside the Project speaks for its own document's
  replies; for others it names no one where the Project's holder differs
  (#1818).
- A move's entry gives way only to its document's copies made before it;
  a later copy votes beside it (#1809). So a reply to a copy made after a
  colliding move, in the alias that collided, reads as no one until Who
  is names it.
- A draft in the reply box when its document moves is saved first, where
  it was pasted; a later paste reads by the rule above.

## What was handed out

```rust
// crates/mdoc-vault/src/records.rs; docs/<id>/handoffs.enc
pub struct Handoff {
    pub id: String,
    pub project: Option<String>,   // the Project it left from
    pub aliases: Vec<HandedAlias>, // each once, in order
    pub moved: bool,               // a move's entry, below
}
pub struct HandedAlias { pub alias: String, pub name: Option<NameId> }
```

- `Vault::hand_out` is the exit of Copy for AI, Share and the shelf's
  copy and drag, the mobile core's `text_for_ai` included: `text_for_ai`'s
  check and the record in one moment under `.lock` (#1776). A refusal
  records nothing.
- It records each token written exactly as its name's alias, current or
  earlier, with that name's id; never text, a wording, a title or a time.
  A handoff equal to one kept (same Project, same aliases) is not added.
- A selection copied by hand, Copy Markdown, Export Markdown and
  Pseudonymize Clipboard record nothing; connector reads join with #1783.
- A move translates each name with its `Translation`, as a reply's tokens,
  and keeps `project`; a name that did not come reads `None`.
- Forget writes nothing to it: the forgotten name restores nothing from
  then on. Deleting the Document deletes the file with its folder.
- A move writes one `moved` entry, bringing no name: each alias the
  text showed that the destination gives another name, and each
  alias (current, earlier, its group's) a name it brings shows no more
  (#1824, costs as #1809), with its id there (none if forgotten), and
  its old Project.
- `Vault::handoffs` reads it; `Vault::reply_origin` reads replies by it,
  and `Vault::reply_places` names the places whose handoffs (never move
  entries) carried most of a reply's aliases: the Restore extension and
  its shortcut use that place only when it is one, else ask; never the
  last copy (#1781).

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
  whatever it was merged into.
- A reply restores from its owner's table as it is at that moment: a
  Project's, or its Document's Project's, or that Document's own. After
  a move that is the destination's, with its links
  ([names-moves.md](names-moves.md#admitting)).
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
  save reads it.
- Nothing else changes a reply's `markdown`. A move translates its
  tokens' ids only; `markdown` stays as received (Decision 59).
- Promote to Document restores the reply as above; promoted into Unfiled,
  the new document's table starts with the names the reply's tokens
  restore, admitted with `admit` ([names-moves.md](names-moves.md)).

## Naming an alias in one reply

#1785, #1774 Q7. A token that restores no one can be given a name in its
reply alone.

- `Vault::reply_choices(reply, alias)` offers each live group of the
  reply's owner table once, under the wording it restores as, in the
  table's order; only names of the alias's category when it is a
  generated one. Never a forgotten name, a name merged into another, or
  another table's name.
- `Vault::assign_reply_alias(reply, alias, name)` writes `name` on that
  reply's tokens of `alias` (any spelling of a generated alias) that
  restore no one, under the write lock. It is then a binding like any
  other: an edit keeps it, a move translates it, Forget undoes it. The
  table, handoffs and other replies stay as they were.
- It refuses, writing nothing, a name `reply_choices` does not offer, and
  an alias that restores someone wherever the reply has it.
- One key groups a reply's spellings, for the assignment and for
  reading (`restore::alias_key`): text a name holds as written, current
  or earlier, forgotten included, is its own alias unless it is the
  canonical `PERSON_n` form; any other spelling of a generated alias is
  that alias. An edit's spelling of a generated alias the reply binds
  takes that binding, unless the reply binds it to two names.
- Desktop: a click on a red token on the Reply page or in a box's Reply
  view opens the menu, a box's only after its draft is saved, as a writer
  job, as a new reply when its own was deleted; the choice names that
  reply by its id. iOS: the Reply pane's
  Who is button. Leave unresolved stores nothing.
