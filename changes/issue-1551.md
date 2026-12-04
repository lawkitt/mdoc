- **A move of a document with merged names no longer changes a name its
  Project held.** A move reads each name's id once against the place it
  joins: a name there, forgotten there, or new. A forgotten id, even one
  inside a merge, names no one: the name arrives under a new id and keeps
  its wording. A document that learned a Project's merge keeps each merged
  name's own id, a name a Project holds twice makes a merge bringing it
  come apart, and a merge reaching a Project or Unfiled keeps each merged
  name's record and wordings in whatever order it comes (fixes #1551).
