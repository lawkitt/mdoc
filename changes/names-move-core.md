- **A move's names as one function of what it reads.** `names::carry`
  takes a document's text, its saved review and its replies from the
  table it leaves into the table it joins. It gives them back as they
  read there, with the table it joins and the translation an Undo
  carries. It writes nothing, and the move is not wired to it yet (part
  of #1595).
