- **A move into a Project asks about a kept name again, also where its link was
  replaced.** With "Macdonald" kept in a link and a name in the link's address
  replaced, the move asked about nothing, and "Macdonald" stayed in the text
  that leaves (part of #2175).
- **Replace all keeps a link whole where a name begins before it.** "Ann
  [Macdonald](…)", with a name in the link's address replaced already, lost the
  link's first bracket. mdoc now asks about "Ann" and "Macdonald" (part of
  #2175).
