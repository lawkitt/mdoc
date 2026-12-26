# Personal documents and restore-only aliases

Status: Accepted, 2026-11-24 ([#1165](https://github.com/lawkitt/mdoc/issues/1165)); alias form amended 2026-12-24 ([#2170](https://github.com/lawkitt/mdoc/issues/2170)).

## Why

Everyone holds documents an AI could help with: a passport, a lease, a child's papers. The commonest task is filling in a form. The Vault gets a Personal section, by person and kind. An ID is a card: a scan and fields the user confirmed. Anything else is an ordinary Document.

Personal details get ordinary aliases (`SURNAME_16`, `ID_17`) in every Project and chat: a number is given once in the whole Vault ([ADR 0135](0135-a-place-keeps-its-words-and-a-number.md)), so nobody shares one. One alias stands for one stored field. mdoc puts it back exactly as stored and computes nothing: where a form wants a date split or an age, the AI says in words what to do by hand.

Each card field is an alias or readable in plain words (by default nationality, title, sex, document type, country, expiry), with a switch. AI access is off until the user allows documents. Real values and scans sit behind device authentication; the pseudonymized version does not.

## Rejected

- **Parts and formats computed by mdoc:** a wrong computed value on a form is worse than none, and "it only restores" is a promise users can check.
- **A preset Project:** one click shares it; it has no fields.
- **Per-Project aliases for personal details:** they collide beside a Project.
- **Closing Personal to the AI:** contracts are what people ask about.

## Revisit when

A form set shows that instructions done by hand fail too often.
