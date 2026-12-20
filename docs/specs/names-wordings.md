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
already replaced, and replies, still read it.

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
| A scan finds it again | stays | given: stays; lent: another name's | the find is this name's | back, attached |
| Propagation finds another full name | leaves, unless its group decided it or it is marked here | stays | stays | stays |
| Mark by hand | stays; this document's mark is never moved | stays | stays | stays |
| New alias, Same as on one mention: the name that gets it | new: given, lent | stays | stays | stays |
| the same: the name that loses it | leaves with its last mention here, unless its group decided it | stays | stays, the mention alone is the other name's | stays |
| their Undo and Redo | back as it was, or left again, unless changed since | stays | stays | the same |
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

- A wording two names hold that show apart, none of them having decided it,
  is `Several`: a name that lost its last find still counts as a holder, and
  one that holds it as lent only beside such a name.
- Two names that both decided one wording are `Several` too.
- A move leaves the choice behind ([names-moves.md](names-moves.md#what-comes)).

## Known limits

- Nothing stores how many mentions another document has of a wording, so one
  that left with the last mention of one document has left for all; a Rename
  then asks again rather than decide for a name the user took it from.
- A given or lent wording stays so when Undo takes the mention back. It decides
  nothing.
- A mark by hand is the document's, not the table's: another document's find
  of that wording is an attached one.
