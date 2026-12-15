- **Undoing a merge no longer leaves a name under two aliases.** When a
  document moved into a Project that had merged one of its names into
  another, Undo of that merge, or Unmerge, parted the Project's name and
  left the moved document's copy of it merged. A name that arrives now
  follows the name that holds its wording (fixes #1848).
