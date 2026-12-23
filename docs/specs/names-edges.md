# Names: where a wording and an alias end

What stands right beside a wording or an alias decides whether it is one or
a part of a longer word (#2082). [names.md](names.md) has the table.

## Where a wording ends

- Every reader asks one rule (`exact_boundary`): the scan, the exits' check,
  the clipboard, a selection, Promote to Document. A wording is no part of a
  longer word: `Tanaka` is not in `Tanakas`, nor `Петров` in `Петрову`.
- It ends where another script starts (`замTanaka`), and beside its own
  where that writes no space between words or adds endings: Han, Hiragana,
  Hangul, Thai, Lao, Khmer, Burmese (`田中太郎は契約`, `由王小明签署`). A
  Katakana wording ends like a Latin one.
- **One letter is the exception:** beside letters of its own script it does
  not count, being a word's part far more often (`이` of `차이를`). So
  `王先生` leaves where only `王` is known, while `林さん` is held back
  (the maintainer, 23 December).
- A wording also ends where one of the document's own aliases stands, told
  by where the review placed it, never by its spelling (`Aliases`, #2076).

## Where an alias may be written

- Never right before a Latin letter without an accent, or a digit: it would
  read as another alias or as none. The document is held back and says to
  put a space after the name (`runs_on`, #2076).
- A name right before another replaced one waits for a space too, unless
  both are replaced in one step.

## Where an alias is read

Every reader of aliases uses this rule (`mdoc_pii::restore`).

- An alias starts and ends where no Latin letter, digit of any script or `_`
  stands beside it; a combining mark before it is read by its letter, and a
  hyphen ends it. So `PERSON_1は` and `замPERSON_1` hold `PERSON_1`; `BUYERS`,
  `BUYERÉ` and `PERSON_1２` hold none.
- One mdoc numbered also starts after a digit (`第3PERSON_1`), and ends
  before the next (`ORG_1PERSON_1`) or before a raised digit, a note's mark:
  `PERSON_1²` is not `PERSON_12`.
- A custom alias right after a Cyrillic or Greek letter is part of a word
  (`ПромOKбанк`).
- A loose spelling stands apart from every script's letters, but for a
  Cyrillic ending: "Date 1月5日" is no `DATE_1`.
- Promote to Document keeps an alias where its wording, put back, would be
  part of a longer word (`PERSON_1у`): no check could find it there again.

## Known gaps

- An AI that writes a note's mark plain (`PERSON_12` for `PERSON_1²`) names
  whoever is `PERSON_12`.
- An alias written after a Latin letter, before an accented one or beside
  `_` hides its name, but an answer restores no one there (#2119).
