- **A document never undoes another document's change to a name.** When
  another document of the Project changed a name since, Undo and Redo of
  a rename leave the name as that document has it. A merged document
  reopened keeps each name's own wordings, so Unmerge parts them again.
  A mark the Project's names cannot save is refused, with no name made
  for it (#1645).
