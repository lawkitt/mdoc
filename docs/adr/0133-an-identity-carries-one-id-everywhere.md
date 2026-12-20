# An identity carries one id everywhere

Status: Accepted, 2026-12-02; amended 2026-12-04 ([#1527](https://github.com/lawkitt/mdoc/issues/1527)) and 2026-12-20 ([#1960](https://github.com/lawkitt/mdoc/issues/1960)).

## Why

The Vault gives each identity a stable id ([ADR 0125](0125-unified-encrypted-vault-and-projects.md)), but a review did not carry it. Each crossing between a document and its Project (the fold, a move, the reply box) worked the person out again from alias and wording. Two members numbering alone gave two people one alias, which the Project merged; a reply's alias passed to the next name (#1505, #1506).

So an identity gets its id when the review creates it, keeps it in every table it goes to, and everything matches by id. So does each of its wordings. The Project numbers: one call gives id and alias, the same to every open document for one wording, and an alias keeps its name for good, even after Undo. A wording joins an existing identity by itself only when exactly one holds it. Forms of a name share one alias; a document restores each occurrence as written, a reply one wording per identity.

Costs accepted: numbering gaps, an alias a mistaken rename spent, and a new saved-review format.

## Rejected

- **Documents as original text plus decisions,** aliases made when text leaves: no rewrites on a move, but every editor is built on alias text, and it fixes neither bug.
- **An alias per form:** the AI loses that "Peter" is "Peter Jackson".
- **A confirmed move of a custom alias:** text already sent restores as the other name.

## Revisit when

Renames and moves still produce wrong names, or two devices need more than a numbering range each ([ADR 0127](0127-cross-device-p2p-vault-transfer.md)).
