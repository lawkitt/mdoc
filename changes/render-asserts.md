- **Headless renders check as they go.** A screen in the wrong state fails
  the run where its scene builds it, with the theme and the screen named, and
  `just headless-renders --asserts` checks every screen in both themes without
  drawing (fixes #1477).
