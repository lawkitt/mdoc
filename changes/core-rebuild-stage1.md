- **Names stay the same people when a document moves.** A name, its
  wordings and every reply keep who they are in each Project, so a move and
  its Undo leave all replies restoring as before. When a document would go
  to a Project where you forgot one of its names, mdoc now asks first,
  because it can't restore that name there; moving the document back
  restores it again. Merging two names, or renaming one everywhere, now
  also settles who their words belong to in every document of the Project,
  and Unmerge gives each mention back to its own person. Same as on one
  replaced mention no longer stops the document from saving. A name you
  forgot while it was only proposed is proposed again, so it isn't sent
  written out. A reply box follows the Project its reply belongs to, also
  after its document has left, and empties when that reply is deleted
  (fixes #1960, fixes #1996).
- **Same as on one mention settles that mention only.** A new mention of the
  same word is no longer taken for that person, and a reply to another
  mention still restores that person's own name (#1960).
- **A forgotten name's alias stays.** Review again and Not a name no longer
  turn it into plain text, which moving the document back could not restore
  (#1960).
- **Undo takes back every word a mark or a correction gave.** A reply could
  restore a first name or another form in place of the name as written
  (#1960).
- **A document opens again after Undo and Redo of a Keep or Not a name.**
  With some of its names replaced or kept before, it could not be opened
  (#1960).
