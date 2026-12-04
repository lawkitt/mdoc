# Names belong to the Project; a document holds marks

Status: Accepted, 2026-12-04 ([#1527](https://github.com/lawkitt/mdoc/issues/1527), Decisions 29 to 44).

## Why

[ADR 0133](0133-an-identity-carries-one-id-everywhere.md) gave every identity one id, and the stored data has been sound since. What kept failing was copies: the Project's mapping, each open review, each closed document's saved review, reply bindings and phone sessions hold the same facts, repaired pairwise on every save, sync, reopen, move and Undo. Fixes to those repairs found new wrong-name bugs in every review round.

So the copies go. A Project has one table of names, and a review reads and changes names only through it; an Unfiled document is a Project of one. A saved review keeps positions and references, never an alias or a wording, and a name stays in the table until forgotten. Each action is one Vault transaction.

Rename, merge, split and Forget act on the table and reach every document at once. A document's Undo takes one back by issuing its opposite; Forget has none.

A move admits a document's names into the destination's table with one function, all or nothing; its Undo is a move back.

Costs accepted: a rewrite of the reconciliation code, and no second copy of a document's names outside its Project.

## Rejected

- **Rebuilding storage of text:** documents keep alias text; the editors rest on it.
- **More point fixes:** each covers one path of one repair.

## Revisit when

Vault transfer needs facts that shrink, or a lost Project record costs more than stale copies did.
