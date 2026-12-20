- **Same as on one replaced mention keeps the document saveable.** Moving
  one replaced mention to another name with Same as gave that name no
  record of the mention's words, so every later save was refused with "A
  replaced name is missing from its names. Review it again." The name now
  gets the words shown, and the mention opens again as written, under the
  name chosen. Same as on a mention of a forgotten name is refused, as New
  alias is (fixes #1971).
- **A document whose name's words were corrected elsewhere moves and
  opens.** When another document corrected a name's words to fewer ("Mr
  Ann" to "Ann"), moving a document that still showed the old ones to
  another Project left it unable to open there, and its Undo and a move on
  were refused. The name now brings the words it has, the document opens
  showing them, and one a move left stuck opens with its alias and can move
  again. A corrected mention shows its own name's words, never another
  person's of a merged group (fixes #1992).
