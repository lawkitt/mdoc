- **Each Project and each Unfiled document has one table of names in the
  Vault.** The table at
  [crates/mdoc-vault/src/names.rs](crates/mdoc-vault/src/names.rs) is the
  only door to a name's alias, category, wordings and merge link: naming a
  wording, adding one, rename, merge, unmerge, forget, Undo and Redo each
  write one Vault transaction, a dismissed hint is kept as a pair of name
  ids, and the reference model's sequences pass against it (fixes #1594).
  A category change and a reply's later edit go through it too, and a
  wording two names hold that show apart is refused rather than named.
  Nothing calls it yet.
