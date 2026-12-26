- **Names stay the same people when a document moves.** A move and its Undo
  keep each name's alias, so replies restore as before. Same as on one
  replaced mention no longer stops the document from saving. A reply box
  follows the Project its reply belongs to, also after its document has
  left, and empties when that reply is deleted. (fixes #1960, fixes #1996).
- **Same as on one mention settles that mention only.** A new mention of the
  same word is no longer taken for that person, and a reply to another
  mention still restores that person's own name (#1960).
- **A forgotten name's alias stays.** Review again and Not a name no longer
  turn it into plain text (#1960).
- **Undo takes back every word a mark or a correction gave.** A reply could
  restore a first name or another form in place of the name as written
  (#1960).
- **A document opens again after Undo and Redo of a Keep or Not a name.**
  With some of its names replaced or kept before, it could not be opened
  (#1960).
