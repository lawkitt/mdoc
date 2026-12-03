# Roadmap

mdoc prepares local documents as editable Markdown for external AI tools.
This page is the plan. Each ticket is an
[`item` issue](https://github.com/lawkitt/mdoc/issues?q=is%3Aissue+is%3Aopen+label%3Aitem)
in a milestone, whose description holds its scope, gates and order
([how it is kept](docs/development.md#roadmap-upkeep)). Ideas and deferred
work are in the [backlog](docs/backlog.md); what shipped is in the changelogs
of the [desktop](CHANGELOG.md), [iOS](apps/ios/CHANGELOG.md) and
[Android](apps/android/CHANGELOG.md) apps.

## Now

Desktop, iOS and Android release separately, each when ready.

- **[Fewer manual checks](https://github.com/lawkitt/mdoc/milestone/16):**
  CI, tests and agents run what the maintainer ran by hand.
- **[Headless renders](https://github.com/lawkitt/mdoc/milestone/18):**
  cheaper runs and a sheet of what changed, before the redesign's tokens
  start.
- **[iOS 0.2.0](https://github.com/lawkitt/mdoc/milestone/10):** on
  TestFlight, waiting for the maintainer's acceptance.
- **[Android 0.1.0](https://github.com/lawkitt/mdoc/milestone/11):** the
  first Play closed test and Play-signed APK.
- **[Recognition backlog](https://github.com/lawkitt/mdoc/milestone/8):**
  detection misses that hold no release.

## Next

First, **[Identity ids](https://github.com/lawkitt/mdoc/milestone/19)**, in
0.5.0: one id for a name from the review to the Vault, which the redesign's
names and Vault transfer build on. Then, in this order:

1. **[Desktop redesign](https://github.com/lawkitt/mdoc/milestone/12)**, as
   0.5.0.
2. **[AI connector](https://github.com/lawkitt/mdoc/milestone/13)**, on by
   default from 0.5.0.
3. **[Personal documents](https://github.com/lawkitt/mdoc/milestone/14)**,
   once its form set passes.
4. **[Vault transfer](https://github.com/lawkitt/mdoc/milestone/15)** between
   devices.

Beside the redesign,
**[Recognition 0.5](https://github.com/lawkitt/mdoc/milestone/17)**: two
name forms an accepted name leaves unreplaced, about two days.

After Identity ids,
**[Craft & Zorite sync](https://github.com/lawkitt/mdoc/milestone/20)**:
two editor crash fixes, GPUI 0.3.15, copy from the source pane, and the
converter forks' fixes.

## Not planned

- **Realistic fake names as pseudonyms:** harder to restore, and they may
  collide with real ones.
- **An irreversible redaction mode.**
- **Watermarking and watched folders:** outside AI preparation.
- **Notes-app features** (slides, wikilinks, Mermaid and LaTeX, slash
  templates, a synced library): outside AI preparation, and mdoc renders
  standard Markdown only.
- **Document version history:** snapshots would keep client names in
  plaintext outside the Project and the file lifecycle.
- **An editor-wide Markdown reformat:** it moves every proposal and alias;
  cleanup belongs at conversion.
- **A local search server for agents**
  ([xerj](https://github.com/xerj-org/xerj)): no fit for a single-document
  editor, and its optional off-machine reranker conflicts with offline use.
- **rdocx instead of AnyDoc** for DOCX: conversion changes belong in the
  AnyDoc fork.
