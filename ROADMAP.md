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

- **[Official GPUI](https://github.com/lawkitt/mdoc/milestone/23):** official
  released GPUI against mdoc's locked family, reported as go or defer before
  the redesign starts.
- **[Safe reply restoration](https://github.com/lawkitt/mdoc/milestone/24):**
  an alias never names another person after a move. It blocks desktop 0.5.0.
- **[iOS 0.2.0](https://github.com/lawkitt/mdoc/milestone/10):** on
  TestFlight, waiting for the maintainer's acceptance.
- **[Recognition backlog](https://github.com/lawkitt/mdoc/milestone/8):**
  detection misses that hold no release.

Android is paused under #1610:
**[Android 0.1.0](https://github.com/lawkitt/mdoc/milestone/11)** and
**[Identity ids, Android](https://github.com/lawkitt/mdoc/milestone/22)**
wait until the maintainer resumes it.

## Next

In this order:

1. **[Desktop redesign](https://github.com/lawkitt/mdoc/milestone/12)**, as
   0.5.0, once Official GPUI has reported.
2. **[AI connector](https://github.com/lawkitt/mdoc/milestone/13)**: on by
   default for fresh installs only once its consent and delivery work lands,
   otherwise opt-in.
3. **[Personal documents](https://github.com/lawkitt/mdoc/milestone/14)**,
   once its form set passes.
4. **[Vault transfer](https://github.com/lawkitt/mdoc/milestone/15)** between
   devices.

**[Craft & Zorite sync](https://github.com/lawkitt/mdoc/milestone/20)**:
#1558 unblocks the editor side of the GPUI migration; the other source and
fork work follows it.

Neither holds desktop 0.5.0:
**[Recognition 0.5](https://github.com/lawkitt/mdoc/milestone/17)**, two
name forms an accepted name leaves unreplaced, and the separate
**[Recognition baseline](https://github.com/lawkitt/mdoc/milestone/25)** on
fresh English and Russian legal documents.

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
