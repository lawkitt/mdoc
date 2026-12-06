- **Refused name changes leave nothing behind.** A name forgotten in a
  Project stays forgotten under every id it was known by. A mark refused
  after Undo leaves Redo able to bring the undone one back, and an Undo
  refused because another document changed the name leaves no Redo that
  would do nothing. A name unmerged from the middle of a chain keeps the
  names merged into it when reopened (#1645).
