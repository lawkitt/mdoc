# Names: who a wording belongs to

[#1955](https://github.com/lawkitt/mdoc/issues/1955), Decision 35. The table
of names ([names.md](names.md)) says whose a wording is, for every document of
its owner; a document keeps no choice of its own.

A wording in a name's entry is one of four, by who put it there:

- **attached**: mdoc found or matched it. Propagation may move its finds.
- **given**: the user, by New alias on one mention, for a name of its own.
  It stays its name's; a new find is its name's where nobody else holds it.
- **lent**: the user, by Same as on one mention. It stays its name's, and no
  new find of it is: one nobody else holds is a new name's, also when a
  document opens, and a move links no names by it.
- **chosen**: a Rename of every mention decided it. A new find is its name's.

Beside that it may have **left**: its last find went to another name. Places
already replaced still read it. A wording that came to its name by an action
Undo took back is **taken back**, stored as lent and left: nobody's, as if it
had not come, but for a place or a reply of a name with no other words.

A name's **own** words are the attached, given and chosen that have not left.
Replies, a move's question and every list show it by them
([names-replies.md](names-replies.md#restoring)).

A merge or a Rename decides the attached and the chosen, not a given or lent
one nor one that left
([2026-12-20](https://github.com/lawkitt/mdoc/issues/1960#issuecomment-7883554941)).

A name also keeps two decisions about its group: `decided`, what its own
merge link decided, and `renamed`, what a Rename of it decided for the names
merged into it. Each holds only while the wording's name shows in that group,
so whatever parts them ends it. One a move brought (`here` false) keeps the
wording with its name and decides no find.

| Action | attached | given, lent | chosen | left |
| --- | --- | --- | --- | --- |
| A scan finds it again, in any letter case | stays | given: stays; lent: another name's | the find is this name's | back, attached |
| Propagation finds another full name | leaves, unless its group decided it or it is marked here | stays | stays | stays |
| Mark by hand | stays; this document's mark is never moved | stays | stays | stays |
| New alias, Same as on one mention: the name that gets it | new: given, lent | stays | stays | stays |
| the same: the name that loses it | leaves with its last mention here, unless its group decided it | stays | stays, the mention alone is the other name's | stays |
| their Undo and Redo, and those of a mark, Same as on every mention and Fix the words, the forms these spread to included | a word they brought: taken back, or as it was; one they took: back as it was, or left again; unless changed since | same | same | same |
| Same as on every mention of one wording: the name that gets it | chosen | chosen | chosen | chosen |
| the same: the name that loses it | leaves | leaves | leaves, no longer chosen | stays |
| Rename of every mention | chosen; a merged name's: `renamed` | stays | stays | stays |
| Rename of one mention | stays | stays | stays | stays |
| Merge, which Same as on every mention of a name is | in `decided` | stays | stays | stays |
| Unmerge | `decided` ends | stays | stays | stays |
| Undo of a Rename or a merge | as it was | as it was | as it was | as it was |
| Redo of one | what it decided the first time, no more | same | same | same |
| Keep, Not a name, their Undo | stays | stays | stays | stays |
| A move, where the name is new | attached; given if a decision that stays behind held it | as it was | given | left |
| A move, where the name holds it | as that table has it | same | same | same |
| Forget | gone | gone | gone | gone |
| Fix the words, narrower | stands for the new words, which take its state | same | same | same |
| the same, otherwise: the new words | attached | as it was | attached | attached |

Undo and Redo change only a wording still as the step left it: one another
document's step changed since stays as it is.

## A find still to decide

An open, a follow and every action bring each find still to decide up to the
table first, in one function, so a document left open and one opened again
agree.

- Nothing done in one document makes another hide less, before a scan
  there. Fix the words changes its own document's finds only
  ([2026-12-20](https://github.com/lawkitt/mdoc/issues/1960#issuecomment-7888029685)),
  and a part marked by hand gives way to a longer wording the table holds.
- Its name forgotten since, corrected away from its words, or holding them
  only as lent: it keeps its whole range, and the next open or action names
  it anew, as a scan of this text groups what it finds; Same as joins the
  two. A follow leaves it proposed, so Forget does not bring the name back
  at once.
  A rename that is refused comes before that and changes no name.
- It goes to a name the user gave the wording only where nobody else holds it,
  and never to one a mention here was given to. A mention whose name the
  user chose is someone of its own, apart from the finds and the same for
  every place of that name.
- A lone surname waiting, undecided, joins the full name marked
  in its document, also after an Undo of the mark holding it. When another
  in the table holds that surname, the join is the document's own: the
  table keeps the words theirs, the document stores the surname as a form
  of its full name (`form_of`), which a reopen, a move, Not a name on the full
  name and an exit record read (#2006, #2009). Once that person is forgotten,
  the replaced occurrence keeps its own alias and restores no words (#2005).
- While the text names two people with it, even one kept, Not a name or made
  an organization, it is a name of its own, not the table's person's: scans,
  Undo, reopen and follow read the text (#2093, #2097).
- A lone surname inside someone else's full name ("Bennett" in "Daniel
  Bennett" beside Maya Bennett) is a question. While Maya is a person, no
  change to her ends it, here or elsewhere (#2083). Replace all leaves
  "Daniel Bennett" alone. A Keep taken back asks again.
  - Half the name still goes out after some changes to her as an
    organization (#2090), or at a sentence start
    ([#1891](https://github.com/lawkitt/mdoc/issues/1891)).
  - It asks about her full name as written here, else as her table has it,
    else the surname alone. It never asks by a forgotten name.
  - Same person gives his whole name her alias and category. If she is
    neither mentioned here nor known by a full name not taken off here, he
    gets his own alias, and no other name joins hers.
  - Neither answer moves any other place, except his own name where another
    letter knows it, which Same person merges into hers.
- Before Fix the words, one whose live name was corrected elsewhere stays
  with it, so the same correction is the same person's in both documents.
- It stays proposed in every state Undo and Redo reach, of the name it had
  there.

## Where a wording ends

- Every reader asks one rule (`exact_boundary`): the scan, the exits' check,
  the clipboard, a selection, Promote to Document. A wording is no part of a
  longer word: `Tanaka` is not in `Tanakas`, nor `Петров` in `Петрову`.
- It ends where another script starts (`замTanaka`), and beside its own
  where that writes no space between words or adds endings: Han, Hiragana,
  Hangul, Thai, Lao, Khmer, Burmese (`田中太郎は契約`, `由王小明签署`; #2082). A
  Katakana wording ends like a Latin one.
- **One letter is the exception:** beside letters of its own script it does
  not count, being a word's part far more often (`이` of `차이를`). So
  `王先生` leaves where only `王` is known, while `林さん` is held back
  (the maintainer, 23 December).

## Who holds one wording

- A wording two names hold that show apart, none of them having decided it,
  is `Several`: a name that lost its last find still counts as a holder, and
  one that holds it as lent only beside such a name.
- Two names that both decided one wording are `Several` too.
- A move leaves the choice behind ([names-moves.md](names-moves.md#what-comes)).

## Known limits

- Nothing stores how many mentions another document has of a wording, so one
  that left with the last mention of one document has left for all; a Rename
  then asks again rather than decide for a name the user took it from.
- A mark by hand is the document's, not the table's: another document's find
  of that wording is an attached one.
- A person made an organization is a firm once moved or custom-aliased (#2090).
