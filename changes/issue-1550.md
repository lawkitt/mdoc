- **A move after a Forget no longer shows a wrong name or one that cannot
  come back.** A forgotten name's alias left in a document's text stays
  reserved in the place the document moves to, rewritten where that place
  already gives it to someone else, so no name arriving later takes it
  (fixes #1550). A name moved into a Project that forgot it arrives as a new
  name there, so the Project restores the alias the document shows (fixes
  #1569).
