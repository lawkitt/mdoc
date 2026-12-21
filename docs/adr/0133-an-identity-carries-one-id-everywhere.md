# An identity carries one id everywhere

Status: Accepted, 2026-12-02; amended 2026-12-04 ([#1527](https://github.com/lawkitt/mdoc/issues/1527)) 2026-12-20 ([#1960](https://github.com/lawkitt/mdoc/issues/1960)) and 2026-12-21 ([#1961](https://github.com/lawkitt/mdoc/issues/1961), [#1962](https://github.com/lawkitt/mdoc/issues/1962)).

## Why

The Vault gave each identity a stable id ([ADR 0125](0125-unified-encrypted-vault-and-projects.md)), but each crossing between a document and its Project worked the person out again from alias and wording. Two people got one alias (#1505, #1506).

So an identity gets its id when the review creates it, keeps it in every table it goes to, and everything matches by id. So do its wordings. The Vault numbers, one counter per category and a block of numbers per device, so filing a document renumbers no one. An alias keeps its name for good, even after Undo; only the Undo of a hand mark hands its wording back. A wording joins an existing identity by itself only when exactly one holds it. Forms of a name share one alias; a document restores each occurrence as written.

A reply restores an alias only as the exit records that carried it agree, else as no one until Who is names it.

Costs accepted: numbering gaps, a Project that starts at `PERSON_47`, and an alias a mistaken rename spent.

## Rejected

- **Documents as original text plus decisions:** every editor is built on alias text.
- **An alias per form:** the AI loses that "Peter" is "Peter Jackson".
- **A confirmed move of a custom alias:** text already sent restores as the other name.

## Revisit when

Renames, moves or replies still produce wrong names, or two devices need more than a numbering range each ([ADR 0127](0127-cross-device-p2p-vault-transfer.md)).
