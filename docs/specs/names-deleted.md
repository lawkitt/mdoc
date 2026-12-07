# Names: what is deleted

The procedures the table replaces
([#1589](https://github.com/lawkitt/mdoc/issues/1589)). The design starts
at [names.md](names.md); the rules they are replaced under and the items
that replace them are in [names-build.md](names-build.md).

No procedure below is kept as a fallback, and none matches by alias or
wording outside `admit`'s Decision 3 rule and a reply's alias tokens. A
builder deletes each in the PR that replaces it;
[#1602](https://github.com/lawkitt/mdoc/issues/1602) checks that every
row is gone.

| Where | Goes | Replaced by |
|---|---|---|
| `crates/mdoc-vault/src/mapping.rs` | `Mapping`, `Identity` (`folded`, `not_a_name_by`), `NotName` | `NamesTable`, `Name` |
| | `fold_document`, `merge`, `merge_from`, `link`, `links`, `split`, `renames_since` | the door's actions |
| | `arriving`, `adopt`, `reserve_strays`, `flattened` | `admit` |
| | `bound`, `root`, `export_of`, `exported`, `identity_named`, `linked_ids` | `Names::name`, `shown`, `names`, `alias_holder` |
| | `drop_wordings`, `leave_off`, `refill`, `drop_or_note`, `holder`, `not_names_of` | `left_off`, a document's Not a name |
| | `numbers`, `next_alias`, `high_water`, `keep_given`, `reserved_aliases`, `reserved_aliases_for`, `forgotten_ids`, `is_forgotten` | the table's `given`, `standing` |
| | `Binding`, `Bound`, `ReplyMap`, `bindings`, `bindings_of`, `bound_of`, `reply_map`, `saved_reply_map` | `ReplyToken::name` |
| | `forget` | `Names::forget` |
| `crates/mdoc-vault/src/records.rs` | `Project::forget_identity`; `dismissed_hints` as wordings | `Names::forget`; pairs of ids |
| `crates/mdoc-vault/src/vault/moves.rs` | `realias`, `stray_aliases`, `still_finding`, `move_into`, `place_document`, `put_back`, `drop_unused`, `move_document_past`, `Target`, `Landing` | `move_document`, `admit`, `commit` |
| | `undo_move`, `check_undo`, `MoveUndo`, `Names`, `VaultError::ChangedSinceMove` | a move back |
| `crates/mdoc-vault/src/vault/replies.rs` | `reply_identities`, `reply_bound`, `bound_or`, `bound_identities`, `save_shared_reply_bound`, `update_shared_reply_bound` | tokens read from the table |
| `crates/mdoc-vault/src/manifest.rs` | `Record::keyed` | nothing: an old Vault is not converted |
| `crates/mdoc-pii/src/numbering.rs` | `Numbering`, `Numbers` | `Names` |
| `crates/mdoc-pii/src/restore.rs` | `ExportedIdentity` | `NameView` |
| | `export_identities`, `export_identities_with_ids`, `seed`, `seed_on_step`, `relink`, `reserve_aliases` | reads through the door; `Review::restore` |
| | `plan_join`, `plan_join_past`, `JoinPlan`, `Linking`, `sole_holder`, `RestoreMap::realias`, `restored_aliases` | `admit`, `translated` |
| `crates/mdoc-pii/src/identities.rs` | `Identity`, `IdentityStore`'s definitions, `edited`, `retired`, `primary`, `absorbed`, `dropped` and `normalized` | reads through the door; [#1700](https://github.com/lawkitt/mdoc/issues/1700) |
| | `rekey`, `follow_merge`, `move_merged`, `split_merged`, `split_wordings`, `take_merged_out`, `moved_occurrences`, `merge_ops`, `unsent_merge_ops`, `mark_merges_sent`, `split_keys`, `absorbed_keys`, `absorb`, `drop_own_keys`, `seed_restoration` | `merge`, `unmerge`, `render`; the last three [#1700](https://github.com/lawkitt/mdoc/issues/1700) |
| | `drop_retired_aliases`, `drop_retired_aliases_held`, `renumber_idle_held`, `reassign_aliases`, `issue`, `allocate_alias`, `set_numbering`, `alias_taken` | the table's aliases; `issue` and `alias_taken` [#1700](https://github.com/lawkitt/mdoc/issues/1700) |
| | `forget_project_identity`, `forget_identity`, `cancelled_pairs`, `cancelled_wordings`, `lacks`, `identity_by_key`, `identity_by_alias` | `forget`, `render`, `left_off`; `forget_identity` [#1700](https://github.com/lawkitt/mdoc/issues/1700) |
| | `rename_identity`, `recategorize_identity`, `merge_identity`, `merge_identity_as`, `merge_identity_into`, `new_identity` | calls of `rename`, `set_category`, `merge`, `name_wordings`, `new_name`; [#1700](https://github.com/lawkitt/mdoc/issues/1700) |
| `crates/mdoc-pii/src/saved.rs` | format 2, `fill_keys`, `lacks_keys` | format 3 |
| `crates/mdoc-ffi/src/document_session/` | `join_project`'s join, `rejoin_vault`, `follow_vault`, `open_review`'s join, `vault_pending`'s names, `Pending::write`'s fold, `write_names`, `used_elsewhere`, `Place.synced` | the door, `admit_new` |
| | `ReviewText::join`, `join_past`, `join_now`, `open_mapping`, `follow_project`, `follow_now`, `follow_since`, `split_here`, `undone_here`, `merged_again`, `merges_sent`, `take_stays_merged` | `render`, `NameStep` |
| | `ReviewText.numbers`, `set_numbers`, `given`, `dismiss_pairs`, `dismissed_pairs`; `FOLLOWS`, `StepKind::JoinProject`, `names_stay_merged`, `SavedVaultChange.rejoined` | the door; hints by id |
| `crates/mdoc-ffi/src/vault.rs` | `numbers`, `Undo.moves` | `Vault::names`, a move back |
| `apps/desktop/src/workspace/projects/` | `Projects.numbers`, `numbered`, `fold_into_project`, `project_changed`, `fold`, `restored_in_members`, `attach_project`'s numbering and `leave_off`, the mapping in `Projects::moved` | the door |
| | `write_project`, `queue_project_writes`, `write_now`, `ProjectsState.unwritten`, `keep_fields` | one `Vault::update_project` job per change ([names-actions.md](names-actions.md)) |
| | `fold_members`, `sync_members`, `alias_changes`, `count_renumbered`, `move_not_undone`, `NAMES_STAY_MERGED`, `names_not_kept`, `move_names_not_kept` | `Moved`, `NameStep` |
| | `add_project_name`'s `issue` and `merge`, `Workspace::forget_project_identity` | `name_wordings`, `forget` |
| `apps/desktop/src/review/project_sync.rs` | `join_project_identities`, `sync_project_identities`, `follow_identities_since`, `DocumentView::forget_project_identity` | `render` |
| `apps/desktop/src/document/` | `open_project_mapping`, `open_names`, `schedule_project_save`'s 700 ms fold, `ProjectState.names`, `set_names` | `Review::restore` |
| `apps/desktop/src/review/` | `forget_project_originals` (`mapping.rs`); `bind_reply`, `follow_reply_aliases_soon`, `follow_replaced_review` (`reply/actions.rs`) | tokens read from the door |
| `apps/desktop/src/workspace/replies/actions.rs` | `reply_restore_map` | the same |

## What stays

- `Vault::update_shared_reply`, the reply box's edit of a saved reply
  ([names-replies.md](names-replies.md)).
- `Vault::update_project`, for a Project's own fields, one writer job per
  change.
- `Vault::refresh`, `ReplyHandle::refresh` and the manifest's check,
  which learn the commit and the old shapes
  ([names-commit.md](names-commit.md)).
