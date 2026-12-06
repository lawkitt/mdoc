- **CI: desktop and core tests lose the ones that could not fail.** About
  60 Rust and desktop tests go: duplicates of other tests, checks of
  constants and enum mappings the compiler already holds, timer waits and
  slow cases the headless renders cover. The test-only hooks they needed
  leave the app code with them
  ([ADR 0112](https://github.com/lawkitt/mdoc/blob/0aaf8f706e754d8b4c9ad905305b7bac194218a1/docs/adr/0112-ci-speed-after-the-first-fortnight.md)).
