# Names belong to the Project; a document holds marks

Status: Accepted, 2026-12-04 ([#1527](https://github.com/lawkitt/mdoc/issues/1527), Decisions 29 to 44); amended 2026-12-20 ([#1960](https://github.com/lawkitt/mdoc/issues/1960)).

## Why

[ADR 0133](0133-an-identity-carries-one-id-everywhere.md) gave every identity one id. What kept failing was copies: the Project, each review, replies and phone sessions held the same facts. Each repair's fix brought new wrong-name bugs.

The copies go. A Project has one table of names; a review reads and changes names only through it; an Unfiled document is a Project of one. A saved review keeps positions and references, never an alias or a wording. Each action is one Vault transaction.

Rename, merge, split and Forget act on the table and reach every document at once. A document's Undo takes one back by issuing its opposite; Forget has none.

The table stores what used to be worked out: that a name is forgotten, what a corrected wording stands for, whether the user or mdoc put a wording in its name.

A move admits a document's names into the destination's table under the ids they have; its Undo is a move back. A name forgotten at the destination stays so, and the move asks first.

Cost accepted: no second copy of a document's names outside its Project.

## Rejected

- **New ids where a name was forgotten, and a translation:** what it missed restored no one, or someone else.
- **Rebuilding storage of text:** the editors rest on alias text.
- **More point fixes:** each covers one path.

## Revisit when

A lost Project record costs more than stale copies did.
