# Names: what goes, what is checked, where it lands

The procedures the table replaces, the rules the reference model checks
against the real core, and the item that builds each part
([#1589](https://github.com/lawkitt/mdoc/issues/1589)). The design starts
at [names.md](names.md).

## What is deleted

No procedure below is kept as a fallback, and none matches by alias or
wording outside `admit`'s Decision 3 rule and a reply's alias tokens.

| Where | Goes | Replaced by |
|---|---|---|
| `crates/mdoc-vault/src/mapping.rs` | `Mapping`, `Identity` (`folded`, `not_a_name_by`), `NotName` | `NamesTable`, `Name` |
| | `fold_document`, `merge`, `merge_from`, `link`, `links`, `split`, `renames_since` | the door's actions |
| | `arriving`, `adopt`, `reserve_strays`, `flattened` | `admit` |
| | `bound`, `root`, `export_of`, `exported`, `identity_named`, `linked_ids` | `Names::name`, `shown`, `names`, `alias_holder` |
| | `drop_wordings`, `leave_off`, `refill`, `drop_or_note`, `holder`, `not_names_of` | `left_off`, a document's mark |
| | `numbers`, `next_alias`, `high_water`, `keep_given`, `reserved_aliases`, `reserved_aliases_for`, `forgotten_ids`, `is_forgotten` | the table's `given`, `standing` |
| | `Binding`, `Bound`, `ReplyMap`, `bindings`, `bindings_of`, `bound_of`, `reply_map`, `saved_reply_map` | `ReplyToken::name` |
| | `forget` | `Names::forget` |
| `crates/mdoc-vault/src/records.rs` | `Project::forget_identity`; `dismissed_hints` as wordings | `Names::forget`; pairs of ids |
| `crates/mdoc-vault/src/vault/moves.rs` | `realias`, `stray_aliases`, `still_finding`, `move_into`, `place_document`, `put_back`, `drop_unused`, `move_document_past`, `Target`, `Landing` | `move_document`, `admit`, `commit` |
| | `undo_move`, `check_undo`, `MoveUndo`, `Names`, `VaultError::ChangedSinceMove` | a move back |
| `crates/mdoc-vault/src/vault/replies.rs` | `reply_identities`, `reply_bound`, `bound_or`, `bound_identities`, `save_shared_reply_bound`, `update_shared_reply_bound` | tokens read from the table |
| `crates/mdoc-vault/src/manifest.rs` | `Record::keyed` | the converter |
| `crates/mdoc-pii/src/numbering.rs` | `Numbering`, `Numbers` | `Names` |
| `crates/mdoc-pii/src/restore.rs` | `ExportedIdentity` | `NameView` |
| | `export_identities`, `export_identities_with_ids`, `seed`, `seed_on_step`, `relink`, `reserve_aliases` | reads through the door; `Review::restore` |
| | `plan_join`, `plan_join_past`, `JoinPlan`, `Linking`, `sole_holder`, `RestoreMap::realias`, `restored_aliases` | `admit`, `translated` |
| `crates/mdoc-pii/src/identities.rs` | `Identity`, `IdentityStore`'s definitions, `edited`, `retired`, `primary`, `absorbed`, `dropped` and `normalized` | reads through the door |
| | `rekey`, `follow_merge`, `move_merged`, `split_merged`, `split_wordings`, `take_merged_out`, `moved_occurrences`, `merge_ops`, `unsent_merge_ops`, `mark_merges_sent`, `split_keys`, `absorbed_keys`, `absorb`, `drop_own_keys`, `seed_restoration` | `merge`, `unmerge`, `render` |
| | `drop_retired_aliases`, `drop_retired_aliases_held`, `renumber_idle_held`, `reassign_aliases`, `issue`, `allocate_alias`, `set_numbering`, `alias_taken` | the table's aliases |
| | `forget_project_identity`, `forget_identity`, `cancelled_pairs`, `cancelled_wordings`, `lacks`, `identity_by_key`, `identity_by_alias` | `forget`, `render`, `left_off` |
| | `rename_identity`, `recategorize_identity`, `merge_identity`, `merge_identity_as`, `merge_identity_into`, `new_identity` | calls of `rename`, `set_category`, `merge`, `name_wordings`, `new_name` |
| `crates/mdoc-pii/src/saved.rs` | format 2, `fill_keys`, `lacks_keys` | format 3; the converter |
| `crates/mdoc-ffi/src/document_session/` | `join_project`'s join, `rejoin_vault`, `follow_vault`, `open_review`'s join, `vault_pending`'s names, `Pending::write`'s fold, `write_names`, `used_elsewhere`, `Place.synced` | the door, `admit_new` |
| | `ReviewText::join`, `join_past`, `join_now`, `open_mapping`, `follow_project`, `follow_now`, `follow_since`, `split_here`, `undone_here`, `merged_again`, `merges_sent`, `take_stays_merged` | `render`, `NameStep` |
| | `ReviewText.numbers`, `set_numbers`, `given`, `dismiss_pairs`, `dismissed_pairs`; `FOLLOWS`, `StepKind::JoinProject`, `names_stay_merged`, `SavedVaultChange.rejoined` | the door; hints by id |
| `crates/mdoc-ffi/src/vault.rs` | `numbers`, `Undo.moves` | `Vault::names`, a move back |
| `apps/desktop/src/workspace/projects/` | `Projects.numbers`, `numbered`, `fold_into_project`, `project_changed`, `fold`, `restored_in_members`, `attach_project`'s numbering and `leave_off`, the mapping in `keep_fields` and `Projects::moved` | the door |
| | `fold_members`, `sync_members`, `alias_changes`, `count_renumbered`, `move_not_undone`, `NAMES_STAY_MERGED`, `names_not_kept`, `move_names_not_kept` | `Moved`, `NameStep` |
| | `add_project_name`'s `issue` and `merge`, `Workspace::forget_project_identity` | `name_wordings`, `forget` |
| `apps/desktop/src/review/project_sync.rs` | `join_project_identities`, `sync_project_identities`, `follow_identities_since`, `DocumentView::forget_project_identity` | `render` |
| `apps/desktop/src/document/` | `open_project_mapping`, `open_names`, `schedule_project_save`'s 700 ms fold, `ProjectState.names`, `set_names` | `Review::restore` |
| `apps/desktop/src/review/` | `forget_project_originals` (`mapping.rs`); `bind_reply`, `follow_reply_aliases_soon`, `follow_replaced_review` (`reply/actions.rs`) | tokens read from the door |
| `apps/desktop/src/workspace/replies/actions.rs` | `reply_restore_map` | the same |

## Invariants

Each holds after every step of a random sequence of the door's actions,
marks, saves, closes, reopens, replies and moves over several Projects
and Unfiled documents.

1. Every occurrence of every document, and every saved reply, restores to
   the text the model restores.
2. No alias, current or earlier, is held by two names of one table.
3. An alias never leaves its name: a table's alias-to-name pairs only
   grow.
4. No name is removed, no id changes, and no wording changes its number
   or its text except by erasure.
5. After `forget`, neither the table nor its Project's record holds a
   wording of that name or of a name merged into it, and no action in
   that owner brings one back.
6. A name whose id the destination forgot arrives under a fresh id, and
   the forgotten name stays forgotten.
7. `admit` leaves every name the destination held with its alias,
   earlier aliases, category, link and each wording it had.
8. `admit` links no two names the destination held.
9. A name forgotten at the source restores nothing where it goes, and its
   alias there is one no other name there holds or held.
10. A move and its move back between two Projects leave every occurrence
    and reply restoring as before, the aliases in the text as before, and
    the source's table as it was.
11. A move back is never refused.
12. A crash at any write step of a move leaves, after reopening, the
    document, its replies and the tables all as before the move or all as
    after it.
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
21. `names_in_use` is exactly the ids the owner's saved reviews refer to.
22. A closed document restores the same before and after its next open,
    whatever was renamed, merged or unmerged meanwhile.
23. Text that leaves gives no two names one alias and holds no wording of
    its table.
24. A reply's token restores to its group's primary wording, and a
    forgotten name's token stays as written.
25. Converting twice changes nothing, and a converted document restores
    as it did; every alias in its text that its old mapping held is a
    reference.
26. `admit` gives no two incoming names one id, and adds no wording to a
    name of another id.
27. Undo of a move returns each name to the id it had where it returns,
    unless either side forgot it since; it undoes no Forget and adds no
    second forgotten name for one alias.
28. A move leaves its document not Ready.
29. A reader paused across a move reads a reply, its owner and the table
    all as before it or all as after it.
30. A reply's token that is an alias as written names that alias's
    holder.
31. No text leaves through the connector that was checked against a
    table changed since, and a door action whose owner is gone writes
    nothing.

The window-level test (`apps/desktop/src/workspace/tests/wrong_names.rs`)
keeps its checks, and its `OPEN` list ends empty: #1547 by 5 and 13,
#1551 by 6 to 8, #1552 and #1568 by 15 and 16, #1553 and #1532 by 2 and
3, #1590 by 12 and 29.

## Where it lands

| Item | Builds | Paths |
|---|---|---|
| [#1594](https://github.com/lawkitt/mdoc/issues/1594) | `Names`, `NameView`, `NameStep`, `Translation`; `NamesTable`, `VaultNames`, `MemoryNames`, the transactions and their owner check, `names_in_use`, hints by id; the model's sequences pass | `crates/mdoc-pii/src/names.rs`, `crates/mdoc-vault` |
| [#1595](https://github.com/lawkitt/mdoc/issues/1595) | `standing`, `Incoming`, `admit`, `admit_new`, `move_document` and `MoveTo::Back`, `commit` and its recovery, `reply_names`, `names_table`, `ReadAt::names`, replies as tokens; #1587's classifier tests, #1590's crash test | `crates/mdoc-vault` |
| [#1596](https://github.com/lawkitt/mdoc/issues/1596) | the review through the door, format 3, `restore`, `render`, `translated`, Undo's `NameStep`; #1580's tests as invariants 5 and 13 | `crates/mdoc-pii`, `crates/mdoc-ffi` |
| [#1597](https://github.com/lawkitt/mdoc/issues/1597) | one `VaultNames` per owner in the window, `render` after each action, `reload`, the Project write without names, Unfiled on the same path | `apps/desktop` but the names list |
| [#1598](https://github.com/lawkitt/mdoc/issues/1598) | unused, duplicate, Unmerge, `AliasHeld`, Forget's question, against a stand-in `Names`; #1583's refusal tests without "Use it anyway" | `apps/desktop/src/workspace/projects/project_page`, the names list |
| [#1599](https://github.com/lawkitt/mdoc/issues/1599) | the app and its extensions on `Vault::names` and `names_table` | `apps/ios` |
| [#1600](https://github.com/lawkitt/mdoc/issues/1600) | the names it makes and shows, through the door | `apps/android` |
| [#1601](https://github.com/lawkitt/mdoc/issues/1601) | `convert`; `unconverted`, `raw` and `commit_converted` come from #1595's hub | `crates/mdoc-convert` |
| [#1602](https://github.com/lawkitt/mdoc/issues/1602) | every row of the table above gone, `OPEN` empty | both |

- A builder deletes each old procedure in the PR that replaces it.
- A builder who finds a rule here that cannot be built as written reports
  it on #1589 and does not work around it.
