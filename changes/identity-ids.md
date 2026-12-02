- **Two people no longer share an alias across a Project's documents.**
  Each name carries its Project's identity id between a document and its
  Project, so names found in two open documents at once, a merge, a rename
  and Not a name all reach the right person; reviews saved by v0.4.0 take
  their ids when they open (fixes #1505). A merge that has reached the
  Project stays merged: Undo leaves it and a notice says so.
