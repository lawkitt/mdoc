# A place keeps its own words and a person's number

Status: Accepted, 2026-12-24 ([#2170](https://github.com/lawkitt/mdoc/issues/2170)). Replaces [ADR 0133](0133-an-identity-carries-one-id-everywhere.md) and [ADR 0134](0134-names-belong-to-the-project.md) once [#2172](https://github.com/lawkitt/mdoc/issues/2172) lands; until then those describe what runs.

## Why

A name held one list of words for its whole Project, and documents pointed into it. A correction, New alias or Undo in one document changed what another meant, and whose a word is was worked out again at every open, scan and move.

Now each replaced place keeps the words that stand there and its person's number. A number is given once in the whole Vault, for good. An alias is a label and that number: `TENANT_7`.

Whose a place is, is decided once, and only the user changes it. mdoc joins two finds by itself only for the same words in one Project, or a shorter form in one document. A form that can also be another person's own name ("Александра Петрова") stays apart.

Costs accepted: one person can get two aliases until the user combines them, and numbers have gaps.

## Rejected

- **Narrower rules on the shared list:** most of the bugs' patches stay.
- **Real words in the store, aliases made on the way out:** where one way out misses the check, real names leave.
- **Only suggesting a join:** the same obvious question in every document.
- **A list of first names:** never complete, and a wrong entry joins two people.

## Revisit when

Users keep combining the same kind of pair, or an answer still reads the wrong person.
