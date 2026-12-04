# Names belong to the Project; a document holds marks

Status: Accepted, 2026-12-04 ([#1527](https://github.com/lawkitt/mdoc/issues/1527), Decisions 29 to 31).

## Why

[ADR 0133](0133-an-identity-carries-one-id-everywhere.md) gave every identity one id, and the stored data has been sound since. What kept failing was copies: the Project's mapping, each open review, each closed document's saved review, reply bindings and phone sessions hold the same facts, repaired pairwise on every save, sync, retry, reopen, move and Undo. Four fixes to those repairs found two new wrong-name bugs in each review round.

So the copies go, not the bugs one by one. Within a device an open Project has one live table of names, which its open documents read and write directly. Across Projects and devices, where copies cannot be avoided, one merge function works over facts that only grow: a name made, a wording added, an alias given, two names linked, a name forgotten.

In a Project, rename, merge, split and Forget are then Project actions. They reach every document at once and are no step in one document's Undo; a merge is reversed by an explicit Unmerge.

Costs accepted: a rewrite of the reconciliation code, and a document's Undo that no longer takes back a rename or a merge.

## Rejected

- **Rebuilding storage:** it did not fail, and the editors and the property test rest on it.
- **More point fixes:** each covers one path of one repair.

## Revisit when

Vault transfer needs facts that shrink, or the live table costs more than the repairs did.
