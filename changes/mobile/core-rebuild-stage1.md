- **Names stay the same people when a document moves.** A move and its Undo
  keep each name's alias, so replies restore as before. Same as on one
  replaced mention no longer stops the document from saving.
  ([#1960](https://github.com/lawkitt/mdoc/issues/1960),
  [#1996](https://github.com/lawkitt/mdoc/issues/1996)).
- **A kept mention stays kept after a reopen.** When two people shared a
  name and you kept one mention as written, opening the document again
  turned it into a proposal for the other person
  ([#1983](https://github.com/lawkitt/mdoc/issues/1983)).
- **Fix the words keeps each mention with its own person.** When two people
  shared a wording, correcting it made them one person or stopped the
  document from saving. It changes only the document you are in
  ([#1982](https://github.com/lawkitt/mdoc/issues/1982),
  [#1987](https://github.com/lawkitt/mdoc/issues/1987)).
- **Same as on one mention settles that mention only.** A new mention of the
  same word is no longer taken for that person, and a reply to another
  mention still restores that person's own name
  ([#1960](https://github.com/lawkitt/mdoc/issues/1960)).
- **A forgotten name's alias stays.** Not a name no longer turns it into
  plain text ([#1960](https://github.com/lawkitt/mdoc/issues/1960)).
- **Undo takes back every word a mark or a correction gave.** A reply could
  restore a first name or another form in place of the name as written
  ([#1960](https://github.com/lawkitt/mdoc/issues/1960)).
- **A document opens again after Undo and Redo of a Keep or Not a name.**
  With some of its names replaced or kept before, it could not be opened
  ([#1960](https://github.com/lawkitt/mdoc/issues/1960)).
