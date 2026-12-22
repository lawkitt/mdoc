- **AI apps never see half an alias.** When the AI connector shortens a long
  heading or splits a long line, it cuts beside an alias, not inside it, so
  `PERSON_12` no longer reads as `PERSON_1` in text without spaces, such as
  Japanese or Chinese. When an answer uses an alias mdoc can't match to what
  the app read, mdoc says so without telling the app what the Project holds
  (fixes #2066).
