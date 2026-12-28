# Names

Whose each replaced place is, what mdoc asks about, what leaves and how an
answer reads ([#2170](https://github.com/lawkitt/mdoc/issues/2170); [ADR
0135](../adr/0135-a-place-keeps-its-words-and-a-number.md)). A wrong rule
changes here, with the maintainer; it gets no exception.

Plain functions in `crates/mdoc-pii/src/rules`, run
under the Vault's lock (`crates/mdoc-vault/src/vault/acts.rs`).

## What is stored

In `rules/records.rs`.

- **Name**: a number, a label, a category and the number it is combined into. A
  Project has one set of names, an Unfiled document its own. A name holds words
  only from Add name, of a document deleted or moved away, and, for answers
  alone, those taken back after a copy left.
- **Document**: one value with one version: the text with aliases, its *places*
  (number, the words that stand there, chosen by hand, words corrected), the
  words once replaced there, what is left as is, and its finds. One function
  changes them; Undo brings all back.
- **Reply**: the text as received, what it answers, and the number each alias
  read. Never a restored text.
- **Copy**: written once when a text leaves: the document, its Project then,
  the way out, and who really stood under each alias, at which places. No
  name's words. A connected app is its share and the name it gives itself.
- Names, documents and replies count their changes by device, so a transfer
  ([ADR 0127](../adr/0127-cross-device-p2p-vault-transfer.md)) knows which side
  changed.

## Aliases

- An alias is a label, `_` and a number: `TENANT_7`. The Vault has
  one series. A number is one person's for good, even after Forget. Each
  device counts its own block in `device.enc`; a lost one takes an unused
  block.
- The user types a label: Latin letters, words joined by `_`. mdoc drops
  digits and adds the number. Two people may share a label. A new label or
  category keeps the number.
- A label may say no known name and no single word of a known person's. Once
  such a name is known, the text stays until the label changes.
- No find takes part of an alias, nor of a pasted `PERSON_99` (a category's
  label).

## Whose a place is

Decided once, when a find is accepted; only the user changes it.

- **The same words in one Project** are one person, in any case form or
  capitals, with initials before or after the surname. The first category
  counts for all.
- **A shorter form in one document** is the only full name there that it fits; a
  person's fits people only. A surname with initials counts as a full name.
  "Мирнова" is no word of "Cмирнова" (Latin C). Fitting two, or somebody
  forgotten there, it joins nobody. A joined short form says nothing about other
  documents.
- **Two people joined** by "and", "&", "и", "und" or "et" are two finds, if
  each side can be a person's name: four words at most. A firm is never cut.
- **The legal form** is no part of a firm's name; one word ("Apple
  Ltd") or a known person's name says nothing without it. "Ltd" and
  "Limited" are one form, "Ltd" and "LLP" two firms: "Elm Row" beside both is
  nobody's.
- **A man's and a woman's title** never belong to one person in a document,
  except before the same full name. Neither of "Mr Grant" and "Mrs Grant" joins
  a full name both fit; an untitled "Grant" there is nobody's.
- **What fits:** a form that a full name's patronymic rules out does not. A
  lone word that stands letter for letter in one full name is that one's
  before another's that it fits only as a case form whose basic form stands
  nowhere there. If it can be the other's basic form, it is nobody's.
- **A case form that can be another person's own name** is not joined:
  "Александра Петрова" beside "Александр Петров".
- **One word of a known person beside another capitalized word** may be half of
  somebody else's name: "Daniel Bennett" is asked about whole, as is "Maeve
  Corrigan" where a scan finds "Maeve". At a sentence start only the known word
  counts. Words recognition cuts off ("Judge", "Ltd") are no half. Nothing mdoc
  adds runs past bold, a link or a tag.
- **Up to two initials beside a known surname** belong to it, on either side.
- **A choice by hand** counts for its place. If it is somebody else than mdoc
  would say, new finds of a full name in the Project, or of a single word in
  that document, get their own alias.
- **Belongs to** (an address, a phone) is one field of the document and
  decides nothing.

Everything else gets its own alias, to combine once per Project; "Possible
match" only suggests it.

## What the user does

- **Fix the words** changes only its document, as if mdoc had found them right.
  Whose the place is, is decided again, with the document's other places mdoc
  had put under that number; a choice by hand stays. No longer name reaches
  over the corrected words. What a correction cuts off is asked about:
  capitalized words, and any where the place was corrected before.
- **Typing into an alias** drops the place; its words stay known.
  **Not a name** on a replaced place takes it back, and nothing asks because
  of it.
- **Rename**, **category**, **Combine** and **Separate** write only the names;
  a document updates its aliases when read. Combine (*Merge* in the apps) links
  two names of one category and moves no number. Separate unlinks them. None is in a document's Undo.
- **Forget** removes the person's words from every document, name, list and
  Undo of the Project. Places stay as bare aliases, and saved replies read
  nobody there. A document outside the Project brings the person back when
  filed.
- **A move** asks nothing and keeps numbers and links. Then the rules apply as
  in a scan there: who has the same words there is combined, and Separate
  undoes it. A Keep asks again in a Project. Undo Move moves back.

## What a Project knows

The words of its documents' places and finds, those once replaced there, and
its names' own; of a person also each word of three letters or more. Not known
from it: words the user corrected away or called no name.

## What leaves

`let_out` lets a text out and writes its copy.

- Copy for AI, Share, the shelf, the connector and Ask's label are refused
  while a known name stands undecided, a Keep stands in a Project's document,
  or a scan is due.
- A known name counts in case forms, small letters, across formatting, and
  where Latin and Cyrillic letters meet; not in other scripts
  ([#2082](https://github.com/lawkitt/mdoc/issues/2082)). An ordinary word
  ("grace") and a firm's single word need their capital.
- Replace all leaves the user ordinary words at a sentence start ("Grant of a
  room") and known numbers as amounts.
- Copy text, Export and a copy by hand are recorded, never refused. Replace
  Known Names in Clipboard replaces all that is known.

## Answers

- An answer is matched when it arrives, by number: with the copies of the
  document it answers, then its Project's. What a connected app delivers reads
  only what that app got of the documents it names.
- It shows the words of the document it answers, the person's first
  place with the most words; without any, the Project's.
- An alias that stood for two people now apart reads nobody; mdoc asks who is
  meant. The answer counts for that reply.
- `Person 1` and `person-1` are read as `PERSON_1`. A digit
  after the number, or a letter before the label, makes it another word. What
  the document said that way stays its own words.
- An edit rereads only the aliases it touches.

## The commit

- One action is one commit of every record it changes, staged in `commit/` and
  published by renaming `commit.enc`. Whoever takes `.lock` next finishes
  what a crash left; without `commit.enc` it never happened.
- An action on an outdated version writes nothing.

## Damaged files

None reads as empty; mdoc says so.

- **A document** stops only itself: the manifest has its names. Without,
  only own copies leave Projects.
- **Names** are rebuilt from the documents, without combines.
- **Copies** are joined from the Project's documents.
- **A document that Forget couldn't reach** brings its person back; a bare
  alias never does.
- A place without a name is refused.

## Known limits

- A full name after its replaced short form gets its own alias; so can the
  same words decided in two windows at once. One Combine fixes each.
- Two people taken for one name in two documents share an alias until
  separated.
- An answer to an older copy can repeat or miss a word after a correction.
- An answer can read the wrong one of two people after an Undo instead of
  Separate, or once the copies and the copied document are gone.
