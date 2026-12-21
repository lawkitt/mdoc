- **An alias already written in your document is nobody's.** When a
  document's own text holds something like `PERSON_1` or `person 1`, no name
  found there takes that alias, so a reply never puts a person in its place,
  not even one another document of the Project calls by it.
  A custom alias can no longer look like one kept for personal documents,
  such as `NAME_P1` (#1962).
- **Names keep their numbers when you file a document.** A number belongs to
  one name in your whole Vault, so filing documents into a Project no longer
  turns `PERSON_1` into `PERSON_2`. A new Project may start at a higher number
  (#1962).
- Deleting a Project is all or nothing: if the app stops midway, the Project is
  whole or gone when you open it again, never half deleted.
- A move to a Project where you forgot two merged names now asks about both,
  not only the one they show as (#2013).
- A custom alias that spells someone's name is no longer proposed as that
  person, so a reply can't put them in the other one's place. A copy it
  stops asks for another alias (#2016).
- A document saves again after you keep a name, forget it and replace it, or
  forget someone whose name another document shares (#2005).
