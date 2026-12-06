# Names: what is checked, where it lands

The rules the reference model checks against the real core, and the item
that builds each part
([#1589](https://github.com/lawkitt/mdoc/issues/1589)). The design starts
at [names.md](names.md); what it replaces is in
[names-deleted.md](names-deleted.md).

## Invariants

Each holds after every step of a random sequence of the door's actions,
marks, Undo and Redo, saves, closes, reopens, replies and their edits,
and moves over several Projects and Unfiled documents, from several
handles.

1. Every occurrence of every document, and every saved reply, restores to
   the text the model restores.
2. No alias, current or earlier, is held by two names of one table.
3. An alias never leaves its name: a table's alias-to-name pairs only
   grow.
4. No name is removed, no id changes, and no wording changes its number
   or its text except by erasure.
5. After `forget`, neither the table nor its Project's record holds a
   wording of that name or of a name merged into it; no action in that
   owner adds one to it, renames it or links it; and nothing of it is
   sent or restored under another name's alias.
6. A name whose id the destination forgot arrives under a fresh id,
   unless it arrives forgotten and that record shows its alias or the
   destination gave that alias to another name; the forgotten name stays
   forgotten.
7. `admit` leaves every name the destination held with its alias,
   earlier aliases, category, link and each wording it had.
8. `admit` links no two names the destination held.
9. A name forgotten at the source restores nothing where it goes, is
   linked to nothing there, and its alias there is one no other name
   there holds or held.
10. A move and its move back between two owners leave every occurrence
    and reply restoring as before, the aliases in the text as before, and
    the source's table as it was.
11. A move back is never refused.
12. A crash at any write step of a move leaves, after reopening, the
    document, its replies and the tables all as before the move or all as
    after it; so does a commit of records that together exceed the file
    limit.
13. A saved review, serialized, holds no alias and no wording of its
    table.
14. Every name id in a saved review or reply is in its owner's table.
15. One wording of one category, asked by any number of documents while
    one group holds it, gets one `NameRef`.
16. Two names that show apart are linked only by `merge`.
17. `merge` then `unmerge` restores what every name shows as and every
    restore; names merged into the one unmerged stay with it.
18. Undo of a name action leaves the table as its opposite does; an alias
    a rename gave stays with its name.
19. A refused action writes nothing; any other writes one table once,
    with `revision + 1`.
20. A second handle, after `reload`, answers every read as the first.
21. `names_in_use` is exactly the ids the owner's saved reviews'
    wordings, applied occurrences and assignments refer to.
22. A closed document restores the same before and after its next open,
    whatever was renamed, merged or unmerged meanwhile.
23. Text that leaves gives no two names one alias, and holds no wording
    of its table outside its document's Not a name marks but one its own
    Undo took back that no other document and none of its replies uses.
24. A reply's token restores to its group's primary wording, and a
    forgotten name's token stays as written, whatever it was merged into.
25. Converting twice changes nothing, and a converted document restores
    as it did. No token of its text becomes an occurrence but a
    generated alias that Forget or a 0.4.0 move left, and every other
    doubt is a `failed` document.
26. `admit` gives no two incoming names one id, and adds no wording to a
    name of another id.
27. Undo of a move returns each name to the id it had where the
    document returns, unless either side forgot it since; it
    undoes no Forget and adds no second forgotten name for one alias.
28. A move leaves its document not Ready.
29. A reader paused across a move reads a reply, its owner and the table
    all as before it or all as after it.
30. A reply's token that is an alias as written names that alias's
    holder.
31. No text leaves through the connector that was checked against a
    table changed since.
32. A door action whose owner is gone, or whose document is no longer
    that owner's, writes nothing.
33. `undo` and `redo` change the table only while it is as the step left
    or found it: no Undo takes back a link or an alias another action
    gave since.
34. `admit` brings no wording the document and its replies do not use,
    and no name for a Keep, a Not a name or an `owners` pair.
35. After a move, `admit_new` or a commit finished at recovery, the
    handle's reads know every name its documents refer to.
36. A record of an old shape is `Unconverted`: never `Damaged`, and
    never a record with an empty table.
37. A reply edited keeps its id, and each alias it held keeps its name;
    an alias new to it names what a new save would read.
38. Every name of a linked group has one category: `merge` refuses two
    of different categories, `set_category` changes the whole group,
    `admit` links no name across categories, and the converter splits
    an old group of several.
39. Within a window's session, until a move, a mark undone and made
    again names the occurrence as before.

The window-level test (`apps/desktop/src/workspace/tests/wrong_names.rs`)
keeps its checks, and its `OPEN` list ends empty: #1547 by 5 and 13,
#1551 by 6 to 8, #1552 and #1568 by 15 and 16, #1553 and #1532 by 2 and
3, #1590 by 12 and 29.

## Where it lands

| Item | Builds | Paths |
|---|---|---|
| [#1594](https://github.com/lawkitt/mdoc/issues/1594) | `Names`, `NameView`, `NameStep`, `Translation`; `NamesTable`, `VaultNames`, `MemoryNames`, the transactions, `names_of` and the owner check, `undo` and `redo`, `names_in_use`, hints by id; the model's sequences pass | `crates/mdoc-pii/src/names.rs`, `crates/mdoc-vault` |
| [#1595](https://github.com/lawkitt/mdoc/issues/1595) | `standing`, `Incoming`, `admit`, `admit_new`, `move_document` and `MoveTo::Back`; the staged `commit`, its recovery, `refresh` under the lock and the handle's state after it; `reply_names`, `names_table`, `ReadAt::names`; replies as tokens and their edit; the `left_off` rule in `readiness`; old shapes as `Unconverted`; #1587's classifier tests, #1590's crash test | `crates/mdoc-vault` |
| [#1596](https://github.com/lawkitt/mdoc/issues/1596) | the review through the door, format 3, `restore`, `render`, `translated`, Undo's `NameStep`, names as `NameId` on the uniffi surface; #1580's tests as invariants 5 and 13 | `crates/mdoc-pii`, `crates/mdoc-ffi` |
| [#1597](https://github.com/lawkitt/mdoc/issues/1597) | one `VaultNames` per owner in the window, `names_of` per tab, `render` after each action, `reload`, the queued Project write gone for `update_project` jobs, the ordering tests, Unfiled on the same path | `apps/desktop` but the names list |
| [#1598](https://github.com/lawkitt/mdoc/issues/1598) | unused, duplicate, Unmerge, `AliasHeld`, Forget's question, against a stand-in `Names`; #1583's refusal tests without "Use it anyway" | `apps/desktop/src/workspace/projects/project_page`, the names list |
| [#1599](https://github.com/lawkitt/mdoc/issues/1599) | the app and its extensions on `Vault::names`, `names_of` and `names_table`; the names list's unused marker, a duplicate row with Merge, Unmerge, `AliasHeld` refused; on a device: a rename, a merge, Unmerge, Forget and a move | `apps/ios` |
| [#1600](https://github.com/lawkitt/mdoc/issues/1600) | the names it makes and shows, through the door | `apps/android` |
| [#1601](https://github.com/lawkitt/mdoc/issues/1601) | `convert`; `unconverted` and `convert_owner` come from #1595's hub | `crates/mdoc-convert` |
| [#1602](https://github.com/lawkitt/mdoc/issues/1602) | every row of [names-deleted.md](names-deleted.md) gone, `OPEN` empty | both |

- On the uniffi surface a name is its `NameId`: `IdentityRow.id` and
  `owner`, `Mention.identity`, `LinkHint`, `HistoryStep.identity` and the
  `ReviewAction` targets stop being a review's own `u64`.
- Each test a file of this spec names is built with the rule it checks,
  in the item that builds that rule.
- A builder deletes each old procedure in the PR that replaces it.
- A builder who finds a rule here that cannot be built as written reports
  it on #1589 and does not work around it.
