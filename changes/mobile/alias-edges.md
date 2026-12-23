- **Answers in Japanese, Chinese, Korean and Thai get their names back.** An
  alias right beside letters of these scripts, as in `PERSON_1は`, now
  restores, also when the document is in English. An alias your document
  writes that way itself is no longer given to someone else (part of #2082).
- **A name right after a number, or with a footnote mark, comes back too:** the
  aliases in `第3PERSON_1` and `PERSON_1²` now restore. So do two names side by
  side, `ORG_1PERSON_1` (#2082).
- **Known names are found right beside Japanese, Chinese, Korean and Thai
  letters.** `田中太郎は契約した。` is now held back until you replace the name or
  mark it Not a name; before, a name mdoc knew could leave there. A name of one
  letter does not count beside letters of its own script: with only `王` known,
  `王先生` still leaves (#2082).
- **Promote to Document keeps an alias inside a longer word**, as in `PERSON_1у`,
  because mdoc could not find the name there again to protect it (#2082).
- **Hide name hides only the name you select in Japanese, Chinese, Korean and
  Thai text.** Before, it hid every letter up to the next space or full stop
  (#2082).
- **A document held back for one word of a known name now says so.** With
  `Anna Petrova` known, `Petrova signed.` was refused with nothing to act on;
  mdoc now names the word and says to mark it by hand (#2017).
