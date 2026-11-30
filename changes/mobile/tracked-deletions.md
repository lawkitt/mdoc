- **Deleted text in a Word or RTF table no longer reaches the AI.** With
  tracked changes, a deleted cell's footnote, a cell merged into a deleted
  one, a link whose whole text was deleted, and an RTF cell marked deleted
  after its text could still show a name in the import. They are now left
  out, and an RTF row below a deleted cell keeps its text (#1330).
