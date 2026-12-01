- **CI shows which screens a change redraws.** A macOS run on a branch or in
  the merge queue compares its headless renders with `main`'s and uploads
  one sheet of the screens whose pixels changed, before and after in both
  themes, or a line that none did (fixes #1480).
