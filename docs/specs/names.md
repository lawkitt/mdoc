# Names

Whose each replaced place is, what mdoc asks about, what leaves and how an
answer reads ([#2170](https://github.com/lawkitt/mdoc/issues/2170);
[ADR 0135](../adr/0135-a-place-keeps-its-words-and-a-number.md)). Where a rule turns
out wrong, it changes here, with the maintainer; it gets no exception.

The rules are plain functions in `crates/mdoc-pii/src/rules`. The Vault runs
each under its lock (`crates/mdoc-vault/src/vault/acts.rs`). The apps and the
connector call the same ones.

## What is stored

The types are in `rules/records.rs`.

- **Name**: a number, a label, a category and the number it is combined into.
  A Project has one set of names, an Unfiled document its own. A name holds
  words only from Add name, of a document deleted or moved away, and, for
  answers alone, words taken back after a copy with them had left.
- **Document**: one value with one version: the text with aliases, its
  *places* (number, the words that stand there, chosen by hand, words
  corrected), the words once replaced there, what is left as is, and its
  finds. One function changes them, and Undo brings back all of it.
- **Reply**: the text as received, what it answers, and the number each alias
  read. Never a restored text.
- **Copy**: written once when a text leaves: the document, its Project then,
  the way out, and who really stood under each alias, at which places. No
  name's words. A connected app is its share and the name it gives itself.
- Names, documents and replies count their changes by device, so that a
  transfer ([ADR 0127](../adr/0127-cross-device-p2p-vault-transfer.md)) can
  tell which side changed.

## Aliases

- An alias is a label, `_` and a number: `PERSON_7`, `TENANT_7`. There is one
  series for the whole Vault. A number is one person's for good, also after a
  Forget. Each device has a block of its own, counted
  in `device.enc`; a lost one takes a new block.
- The user types a label: Latin letters, words joined by `_`. mdoc drops
  digits and adds the number. Two people may share a label. A new label or
  category keeps the number.
- A label may say no known name and no single word of a known person's. Where
  such a name becomes known later, the text does not leave until the user
  gives another label.

## Whose a place is

It is decided once, when a find is accepted. Only the user changes it.

- **The same words in one Project** are one person, in any case form or in
  capitals, and with initials before or after the surname. The first category
  counts for all of them.
- **A shorter form in one document** is the only full name there that it
  fits; a person's is never a firm's. A surname with initials counts as a
  full name. Where it fits two, or somebody forgotten there, it joins nobody.
  A joined short form says nothing about other documents.
- **What fits:** a form that a full name's patronymic rules out does not. A
  lone word that stands letter for letter in one full name is that one's
  before another's that it fits only as a case form whose basic form stands
  nowhere in the document. If the word can itself be the other name's basic
  form, it goes to nobody.
- **A case form that can be another person's own name** is not joined:
  "Александра Петрова" beside "Александр Петров". No list of first names
  decides it. The very same words still join.
- **One word of a known person beside another capitalized word** may be half
  of somebody else's name: "Daniel Bennett" is asked about whole. At a
  sentence start only the known word is taken. Words that recognition cuts
  off a name ("Judge", "Ltd") are no half of one. What mdoc adds to a find
  never runs past the end of bold, a link or a tag.
- **Up to two initials beside a known surname** belong to it, on either side.
  "Daniel A Hart" is "Daniel A. Hart"; "A Hart" is Hart.
- **A choice by hand** counts for its place. If it is somebody else than mdoc
  would say, new finds of a full name in the Project, or of a single word in
  that document, get an alias of their own.
- **Belongs to** (an address, a phone) is one field of the document and
  decides nothing.

Everything else gets its own alias; the user combines it once per Project. "Possible match" only suggests a Combine.

## What the user does

- **Fix the words** changes only its document, as if mdoc had found them
  right. Whose the place is, is decided again, with the document's other
  places that mdoc had put under that number; a choice by hand stays. No
  longer name reaches over the corrected words. What a correction cuts off is
  asked about: capitalized words, and any where the place was corrected
  before.
- **Typing into an alias** drops the place; its words stay known.
  **Not a name** on a replaced place takes it back, and nothing asks because
  of it.
- **Rename**, **category**, **Combine** and **Separate** write only the
  names; a document brings its aliases up to date when it is read. Combine
  (*Merge* in the apps) links two names of one category and moves no number.
  Separate, at the joined name, unlinks them. None is in a document's Undo.
- **Forget** removes the person's words from every document, name, list and
  Undo of the Project, in one commit. Places stay as bare aliases, and saved
  replies read nobody there. A document outside the Project then still has
  the person and brings them back when filed.
- **A move** asks nothing and keeps numbers and links. Then the rules apply
  as if the document were scanned there: who has the same words there is
  combined, and Separate undoes it. A Keep asks again in a Project. Undo Move
  is a move back.

## What a Project knows

The words of its documents' places and finds, words once replaced there, and
those its names hold; of a person also each single word of three letters or
more. Not known from it: words the user corrected away or called no name.

## What leaves

One function (`let_out`) lets a text out and writes its copy.

- Copy for AI, Share, the shelf, the connector and Ask's label are refused
  while a known name stands undecided, a Keep stands in a Project's document,
  or a scan is due.
- A known name counts in its case forms, across formatting, and where Latin
  and Cyrillic letters meet. Other scripts are not covered
  ([#2082](https://github.com/lawkitt/mdoc/issues/2082)).
- An ordinary word at a sentence start ("Grant of a room") and a known number
  that stands as an amount are asked about, but Replace all leaves them.
- Copy text, Export and a copy by hand are the user's own: never refused, but
  recorded. Replace Known Names in Clipboard replaces all that is known.

## Answers

- An answer is matched when it arrives, by number: with the copies of the
  document it answers, then with its Project's. What a connected app delivers
  reads only what that app got of the documents it names.
- It shows the words of the document it answers, the person's first
  place with the most words; only without any, the Project's.
- An alias that stood for two people who are apart now reads nobody, and mdoc
  asks who is meant. The user's answer counts for that reply.
- `Person 1` and `person-1` are read as `PERSON_1`. A digit
  after the number, or a letter before the label, makes it another word. What
  the document itself said that way reads as its own words.
- An edit reads only the aliases it touches again.

## The commit

- One action is one commit of every record it changes. They are staged in
  `commit/`, then published by the rename of `commit.enc`. Whoever takes
  `.lock` next finishes one that a crash left; without `commit.enc`, what is
  staged never happened.
- An action on an outdated version writes nothing.

## Damaged files

A file that is damaged or missing is never read as empty. mdoc goes on, says
once what was lost, and keeps the damaged file under another name
(`.damaged`) until its owner is deleted.

- **A document** stops only itself. Its names stay known from its last
  summary in the manifest; without one, only the user's own copies leave a
  Project. The lists show it, and it can be deleted. One whose folder is
  there without its file counts as damaged, not as deleted.
- **The names** are built again from the documents: each notes the label and
  category of a number that has words in it. What was combined, words that no
  document has and later labels are lost. Names are never built beside a good
  file, and one that is there is never changed.
- **The copies** of a Project are joined from those that its documents keep.
  An answer to one that is in no document reads nobody until the user says
  who is meant. The names file has a mark that copies left, so a missing file
  is seen.
- **After a Forget** a bare alias brings nobody back. A document that Forget
  couldn't reach still has the words, so its person comes back with it, under
  the same number. Forget names such documents.
- **The numbers** (`device.enc`) start in a new block, one further where any
  file with numbers is lost, so none is given twice.

## Known limits

- A full name that comes after its short form was replaced gets its own
  alias. Two windows that decide the same words at once can give two aliases.
  One Combine fixes each.
- Two people taken for one name in two documents share an alias until they
  are separated.
- An answer to an older copy can repeat or miss a word after a correction.
- With its file of copies lost, an answer to a whole Project can't tell who a
  document meant that was deleted since.
- An older file of copies put back is not seen as damaged: an answer to a
  copy that it lacks reads as today's names.
