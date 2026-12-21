# Names belong to the Project; a document holds marks

Status: Accepted, 2026-12-04 ([#1527](https://github.com/lawkitt/mdoc/issues/1527), Decisions 29 to 44); amended 2026-12-20 ([#1960](https://github.com/lawkitt/mdoc/issues/1960)) and 2026-12-21 ([#1961](https://github.com/lawkitt/mdoc/issues/1961)).

## Why

[ADR 0133](0133-an-identity-carries-one-id-everywhere.md) gave every identity one id. What kept failing was copies of the same facts in the Project, each review, replies and phone sessions.

The copies go: a Project has one table of names, which a review reads and changes; an Unfiled document is a Project of one. A saved review keeps positions and references, never aliases or wordings; each action is one Vault transaction.

Rename, merge, split and Forget act on the table, reaching every document at once; Undo issues the opposite, and Forget has none.

The table stores what used to be worked out: forgotten names, corrected wordings, who added each wording.

A move admits a document's names into the destination's table by id; its Undo is a move back. A name forgotten at the destination stays so, and the move asks first.

Every exit records, in one Vault call, the aliases it carried. A known wording leaves written out only where the user chose it; otherwise the exit refuses and names the step that lets it go.

Cost accepted: no second copy of a document's names outside its Project.

## Rejected

- **New ids where a name was forgotten, and a translation:** what it missed restored no one, or someone else.
- **Rebuilding storage of text:** the editors rest on alias text.
- **More point fixes:** each covers one path.

## Revisit when

A lost Project record costs more than stale copies did.
