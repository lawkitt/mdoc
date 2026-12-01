- **A move no longer loses the names a scan proposed.** Moved right after an
  Undo or Redo, before its names were found again in the changed text, a
  document forgot them, counted as reviewed and could be copied for AI with
  those names as written (fixes #1513).
