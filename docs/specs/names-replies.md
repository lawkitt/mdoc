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
    pub tokens: Vec<NameToken>,    // in order
}
pub struct NameToken {
    pub start: usize,
    pub end: usize,
    pub name: Option<NameId>,      // None: it names no one
}
```

- Every reply has its tokens: the list is never optional.
- `ReplySummary.names`, the ids its tokens name, is kept in the manifest
  as a document's are ([names-actions.md](names-actions.md)).

## Reading its tokens

- At a save each alias-shaped token (`RestoreMap::tokens` over every
  alias, current and earlier, of the owner's table, forgotten names'
  included) takes the id of the name that holds that alias; no tab hands
  a save its own reading.
- A token that is an alias as written names that alias's holder,
  exact, as an alias has one name for good. A looser spelling of
  a generated alias (`date-1` for `DATE_1`) names that alias's holder.
  No custom alias reads as a generated one (`rename` refuses it,
  [names.md](names.md)), so no spelling has two readings.
- A token names the alias's own holder, never the name it shows as:
  links are followed when it restores.
- Text sent while X was merged into Y carries Y's alias, so after an
  Unmerge its reply restores Y, the name it showed (Decision 56).
- A reply's save reads the table and writes the reply under one lock
  ([names-commit.md](names-commit.md)).
- Where an alias came from (#1781, replacing Decision 57): an alias the
  exit records of the owner's table carried names the one name they all
  read it as now, and no one where they disagree; one no record carried
  names its holder. A move's entry reads as its name while that name
  holds the alias, else as no one, for a reply from its own document or
  its Project as a whole. Text nobody recorded never restores the name a
  move's collision gave its alias.
- A member's copy made outside the Project speaks for its own replies;
  for others, no one where the Project's holder differs (#1818).
- A move's entry gives way only to its document's copies made before it;
  a later copy votes beside it (#1809), so a reply to it in the alias
  that collided reads as no one.
- A draft in the reply box when its document moves is saved first, where
  it was pasted; a later paste reads by the rule above.

## What was handed out

```rust
// crates/mdoc-vault/src/records.rs; records/<project id>.enc and docs/<id>/records.enc
pub struct ExitRecord {
    pub id: String,
    pub made_under: Owner,         // the table it was made under
    pub document: Option<String>,  // the document it left from
    pub aliases: Vec<HandedAlias>, // each once, in order
    pub request: Option<String>,   // a connected app's request id (milestone 13)
    pub moved: bool,               // a move's entry, below
}
pub struct HandedAlias { pub alias: String, pub name: Option<NameId> }
```

- `Vault::exit(Exit)` is every exit (#1955 decision 7): under `.lock` it
  refuses a blocking exit as `text_for_ai` does, or records the aliases
  the text carried. A refusal records nothing. `Exit::Copy` is Copy for
  AI, Share and the shelf; `Exit::Connector` a connected app's read, with
  its activity line, reading the label and headings too.
- A record holds each alias the text shows with its name's id, never
  text, a wording, a title or a time. One equal to a record a file keeps
  is not added there. It is written in one commit to its owner's file
  (`records/<project id>.enc`; the document's own while Unfiled) and its
  document's (`docs/<id>/records.enc`).
- Only a delete removes one: a document's delete its own file, a
  Project's delete the Project's; with Move to Unfiled, the documents'
  copies still name the deleted Project.
- A record is a use: Undo hands back no name an exit carried
  ([names-saved.md](names-saved.md)).
- A move writes one `moved` entry to its document's file, bringing no
  name: each alias the text or a reply token showed that the destination
  gives another name (#1826), and each alias (current, earlier, its
  group's) a name it brings shows no more (#1824, costs as #1809), with
  its id there (none if forgotten), made under the table it left.
- `Vault::reply_origin` reads replies by the records of the owner's file
  and its documents', each once; `Vault::reply_places` names
  the places whose records (never move entries) carried most of a reply's
  aliases: the Restore extension and its shortcut use that place only
  when it is one, else ask; never the last copy (#1781).

## Restoring

- A group's *primary wording* is the fullest of the own words
  ([names-wordings.md](names-wordings.md)) of the name it shows as, else of
  the names merged into it, else the fullest other one. Fullest: most
  characters as read; on a tie one with no line-end hyphen, then one already
  NFC, then the oldest. Computed, never stored (Decision 58), by one function
  for replies, questions and lists.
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
  `Vault::update_shared_reply(id, from, title, markdown)` keeps the id, so
  a promoted Document still points at it, the app, creation time and
  owner, and writes `title`, `markdown` and `tokens` under one lock.
  `NotFound` once the reply is deleted. A reply a Project owns stays there: once its
  document has left that Project, the box's next edit saves a new reply.
- A token whose alias the stored reply already binds takes that id: within
  one reply an alias names one name (Decision 76). Unless another name holds it now
  and the handoffs read it as someone else: then no one (#1826). Known
  risk (#1804): a Who is on an alias no one held, later taken there, names its name for a reply to an unrecorded copy.
  Only an alias new to the reply is read from the owner's table.
- Nothing else changes a reply's `markdown` or its tokens' ids, a move
  included.
- Promote to Document restores the reply as above; promoted into Unfiled,
  the new document's table starts with the names the reply's tokens
  restore, admitted with `admit` ([names-moves.md](names-moves.md)).

## Naming an alias in one reply

#1785, #1774 Q7. A token that restores no one can be given a name in its
reply alone.

- `Vault::reply_choices(reply, alias)` offers each live group of the
  reply's owner table once, under the wording it restores as, in the
  table's order; only its category's names for a generated alias.
  Never a forgotten name, a name merged into another, or another
  table's name.
- `Vault::assign_reply_alias(reply, alias, name)` writes `name` on that
  reply's tokens of `alias` (any spelling of a generated alias) that
  restore no one, under the write lock. It is then a binding like any
  other: an edit keeps it unless a move gave its alias away (#1826), a
  move leaves it, Forget undoes it. Nothing else changes.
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
  job, as a new reply when its own was deleted; the choice names it by id. iOS: the Reply pane's
  Who is button. Leave unresolved stores nothing.
- Desktop: a deleted reply empties a box whose document is not where it
  belonged, or moves after, and a Project delete each member's
  box not holding its document's own reply unedited (#1892): its aliases
  could name others.
