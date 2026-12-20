- **Names stay the same people when a document moves.** A name, its
  wordings and every reply keep who they are in each Project, so a move and
  its Undo leave all replies restoring as before. When a document would go
  to a Project where you forgot one of its names, mdoc now asks first,
  because it can't restore that name there; moving the document back
  restores it again. Merging two names, or renaming one everywhere, now
  also settles who their words belong to in every document of the Project,
  and Unmerge gives each mention back to its own person. Same as on one
  replaced mention no longer stops the document from saving, and a name you
  forgot while it was only proposed is proposed again
  ([#1960](https://github.com/lawkitt/mdoc/issues/1960),
  [#1996](https://github.com/lawkitt/mdoc/issues/1996)).
- **A kept mention stays kept after a reopen.** When two people shared a
  name and you kept one mention as written, opening the document again
  turned it into a proposal for the other person
  ([#1983](https://github.com/lawkitt/mdoc/issues/1983)).
- **Fix the words keeps each mention with its own person.** When two people
  shared a wording, correcting it made them one person or stopped the
  document from saving. It changes the document you are in; another
  document keeps the whole name hidden until you decide there
  ([#1982](https://github.com/lawkitt/mdoc/issues/1982),
  [#1987](https://github.com/lawkitt/mdoc/issues/1987)).
- **Same as on one mention settles that mention only.** A new mention of the
  same word is no longer taken for that person, and a reply to another
  mention still restores that person's own name
  ([#1960](https://github.com/lawkitt/mdoc/issues/1960)).
- **A forgotten name's alias stays.** Not a name no longer turns it into
  plain text, which moving the document back could not restore
  ([#1960](https://github.com/lawkitt/mdoc/issues/1960)).
- **Undo takes back every word a mark or a correction gave.** A reply could
  restore a first name or another form in place of the name as written
  ([#1960](https://github.com/lawkitt/mdoc/issues/1960)).
- **A document opens again after Undo and Redo of a Keep or Not a name.**
  With some of its names replaced or kept before, it could not be opened
  ([#1960](https://github.com/lawkitt/mdoc/issues/1960)).
