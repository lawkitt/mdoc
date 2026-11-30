# Tickets are issues; the roadmap is one page

Status: Accepted, 2026-11-30. Decided in [#1270](https://github.com/lawkitt/mdoc/issues/1270); replaces ADR 0059 (retired), which kept tickets in `ROADMAP.md`.

## Why

`ROADMAP.md` held the plan, every ticket, the ideas, history and rules: 10,844 words. 98 of 334 commits in two weeks touched it, mostly to remove finished items. Neighbouring removals conflict, so lanes could not edit it and the hubs removed items for them. "Item 5" existed in three sections, and a hub asked the maintainer about work that already had a ticket.

So a ticket is an issue labelled `item`, its number is its name, and the pull request closes it. A milestone is a release or a track, and its description holds scope, gates and order. `ROADMAP.md` is Now, Next and Not planned in at most 600 words. Ideas are one line each in [the backlog](../backlog.md). The rules are in [Roadmap upkeep](../development.md#roadmap-upkeep).

The plan now needs GitHub to be read in full, which the old file did not.

## Rejected

- **One file per ticket in the repository:** no conflicts either, but its index needs upkeep.
- **A bot or a lint for labels:** the rules and a sweep at each grooming are enough for one maintainer.
- **An issue for every idea:** it buries the issues somebody must act on.

## Revisit when

Work moves off GitHub, or tickets are again found in two places.
