# Names

Whose a place is and what leaves
([#2170](https://github.com/lawkitt/mdoc/issues/2170); [ADR
0135](../adr/0135-a-place-keeps-its-words-and-a-number.md);
`crates/mdoc-pii/src/rules`). A wrong rule changes here, with the maintainer.

## What is stored

- **Name**: a number, a label, a category and the number it is combined into. A
  Project has one set, an Unfiled document its own. A name holds words
  only from Add name, of a document deleted or moved away, and, for answers
  alone, those taken back after a copy left.
- **Document**: one value with one version: the text with aliases, its *places*
  (number, the words that stand there, chosen by hand, words corrected), the
  words once replaced there, what is left as is, and its finds.
- **Reply**: the text received, what it answers, and each alias's number, read
  or told by the user. Never a restored text.
- **Copy**: written once when a text leaves: the document, its Project then,
  the way out, and who stood under each alias and where, without words.

## Aliases

- An alias is a label, `_` and a number: `TENANT_7`. The Vault has
  one series. A number stays one person's, even after Forget. Each
  device counts its own block in `device.enc`; a lost one takes an unused
  block.
- The user types a label: Latin letters, words joined by `_`. mdoc drops digits
  and adds the number. Two people may share a label. A new label or category
  keeps the number. A label may say no known name nor one word of a known
  person's. Once one is known, the text stays until the label changes.
  No find takes part of an alias, nor of a pasted `PERSON_99` (a category's
  label).

## Whose a place is

Decided once, when a find is accepted; only the user changes it.

- **The same words in one Project** are one person, in any case form or
  capitals, with initials on either side. The first category counts.
- **A shorter form in one document** is the only full name there that it fits; a
  person's fits people only. A surname with initials is a full name.
  "Cмирнова" with a Latin C is "Смирнова". Fitting two, or somebody
  forgotten there, it joins nobody. For a lone word the Project's others count
  as if they stood there.
- **A lone word new to a document** joins a name of only that word, else whom
  the user said it is, unless two people fit: two full names, or one and
  somebody known by that word whom a title or the user keeps apart. Such an
  answer counts only in its documents.
- **May be the same**: mdoc asks about a shorter form elsewhere, a doubtful
  case form or other capitals, never about two full names, Mr with Mrs or
  pairs kept apart.
- **Two people joined** by "and", "&", "и", "und" or "et" are two finds, if
  each can be a person's name: up to four words. No firm is cut.
- **The legal form** beside a name makes it a firm: "Lee Ltd"; an ИП is the
  person. It is no part of the name, nor a find alone; one word or a known
  person's name says nothing without it. "Limited" is "Ltd", "LLP" another;
  "Elm Row" beside both is nobody's.
- **A man's and a woman's title** in a Project never belong to one person,
  except before the same full name; both rule nobody out.
  Neither "Mr Grant", "Mrs Grant" nor "Grant" joins a full name both fit.
- **What fits:** a form that a full name's patronymic rules out does not. A
  lone word that stands letter for letter in one full name is that one's
  before another's that it fits only as a case form whose basic form stands
  nowhere there. If it can be the other's basic form, it is nobody's:
  "Титов" beside "Олега Титова".
  Initials fit in their order.
- **A case form that can be another person's own name** is not joined:
  "Александра Петрова" beside "Александр Петров".
- **One word of a known person beside another capitalized word** may be half of
  somebody else's name: "Daniel Bennett" is asked about whole. At a sentence
  start only the known word counts. Words recognition cuts off ("Judge") are no
  half. Nothing added runs past bold or a link. Up to two initials
  beside a known surname belong to it.
- **A choice by hand** counts for its place, not a firm's name over it. Its
  words name that person only if they say more of the name or stand alone. If
  two people then go by a full name, or nobody, new finds of it get their own
  alias. So does a single word in that document, if mdoc would say somebody
  else.
- **Belongs to** (an address, a phone) decides nothing.

All else gets its own alias.

## What the user does

- **Fix the words** changes only its document, as if found right. Its owner is
  decided again, with those mdoc put under that number there; a choice by hand
  stays. No longer name reaches over them. What is cut off is asked about:
  capitalized words, or any if corrected before.
- **Typing into an alias** drops the place; its words stay known.
- **Not a name** and **Keep** decide about exactly those words, with or without
  a firm's legal form, until marked. A mark that cuts a word counts for the
  whole word. Another name in them is asked about, for those words alone:
  "Oakes" in "landlord Oakes", not in "Margaret Oakes".
- **Rename**, **category**, **Combine** and **Separate** write only the names;
  a document updates its aliases when read. Combine (the apps' *Merge*) links
  two names of one category and moves no number. None is in a document's Undo.
- **Forget** removes the person's words from every document, name and Undo
  of the Project. Places stay bare aliases; saved replies read nobody there.
- **A move** asks nothing and keeps numbers and links. The same words there are
  combined; Separate undoes it. In a Project a Keep asks again, and Not a name
  if others there know those words; moved back, it stands.

## What a Project knows

The words of its documents' places and finds, also a person's in an
organization, once replaced there, and its names' own; of a person each word of
three letters or more. Not words the user corrected away or called no name.

## What leaves

`let_out` writes the copy.

- Copy for AI, Share, the shelf, the connector and Ask's label are refused
  while a known name stands undecided, a Keep stands in a Project's document,
  or a scan is due.
- A known name counts in every case form, small letters, across formatting, and
  where Latin and Cyrillic letters meet; not in other scripts
  ([#2082](https://github.com/lawkitt/mdoc/issues/2082)). An ordinary word, a
  firm's single word and a Latin name with "s" ("Müllers") need their capital.
  "Ивановы" and "the Grants" join nobody. "Le" of "Le Bihan", "Sie", "30
  January" and `<nav>` are no names.
- Replace all leaves the user ordinary words at a sentence start and known
  numbers as amounts. Copy text, Export and a copy by hand are recorded, never
  refused. Replace Known Names in Clipboard replaces all known.

## Answers

- An answer, also saved, is matched by number: with the copies of the
  document it answers, then its Project's. What a connected app delivers reads
  only what that app got of the documents it names. It shows the person's first
  place with the most words in that document, basic forms first, after Combine
  the kept name's, else in the Project. An alias reads whoever is now at its
  places in the copies, else its number; nobody where two are, until the user
  says who, for each reply.
- `person-1` and the user's `Agent-1` read as aliases, unless the document says
  so itself; `Person 1` only asks. An edit rereads only aliases it touches.

## The commit

- One action is one commit of every record it changes, staged in `commit/`,
  published by renaming `commit.enc`. Whoever takes `.lock` next finishes
  what a crash left; without `commit.enc` it never happened. On an
  outdated version nothing is written.

## Damaged files

None reads as empty; mdoc says so.

- **A document** stops only itself: the manifest has its names. Without,
  only own copies leave Projects.
- **Names** are rebuilt from documents, without combines. **Copies** are joined
  from the Project's documents.
- **A document that Forget couldn't reach** brings its person back; a bare
  alias never does. A place without a name is refused.
- **A Project's record** loses pairs kept apart: mdoc asks again.

## Known limits

- A full name after its replaced short form gets its own alias; so can the same
  words decided in two windows at once.
- An answer to an older copy can repeat or miss a word after a correction; any
  can read the wrong one of two people after an Undo instead of Separate, or
  once the copies or places are gone.
