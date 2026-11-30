- **Headless renders have a fixed clock.** Each theme starts at one time and
  each saved change is a second later, so "1 min ago", dates and the order of
  records no longer depend on the day or the speed of a run. Release builds
  and tests keep the system's clock (fixes #1478, fixes #1339).
