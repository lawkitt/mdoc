- **A move of a document with merged names no longer changes a name its
  Project held.** A document that learned a Project's merge keeps each
  merged name's own id, so moved on it takes the names apart where they
  are apart. A name a Project holds twice counts as held there, so a merge
  bringing it comes apart instead of leaving it merged and apart. A merge
  moved in, back out by Undo and in again no longer renames a name there.
  A move to Unfiled keeps a merge's links, and a name the Project forgot
  inside a merge no longer takes another's wording (fixes #1551).
