- **A surname two people share is no longer guessed.** When a document names
  both "Maya Bennett" and "Daniel Bennett", a lone "Bennett" now gets an alias
  of its own. Before, Done after an edit or an Undo could give it to one of them once
  the other was kept or taken off, or to someone from another document, and
  a reply then said a full name where yours says only "Bennett". If you know
  whose it is, use Same as…
  ([#2093](https://github.com/lawkitt/mdoc/issues/2093),
  [#2097](https://github.com/lawkitt/mdoc/issues/2097)).
- **A surname in another case may be somebody else's, too.** With "Олега Титова"
  and "Игорь Титов", or "Daniel Harts" and "Maya Hart" in a document, a lone
  "Титов" or "Hart" now gets an alias of its own. The same goes for "Титов" beside
  "Олег Титов" and "Вера Титова" where mdoc doesn't know the first name, or
  beside "Титова В. И.", whose initials don't tell.
