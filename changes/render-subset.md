- **Headless renders of a few screens.** `just headless-renders <dir> '<globs>'`
  draws only the screens whose names match, in both themes, and fails before
  drawing when a glob matches none. The rest of the story still runs, so the
  pictures are a full run's (fixes #1476).
