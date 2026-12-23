- **Known names are found however they are written.** A known name or
  address with bold, a link, a line break or an unusual space inside, or in
  a footnote label, could leave in a copy for AI. It now blocks the copy and
  is proposed like any other; where no alias fits, mdoc says why and what to
  change (fixes #2024, #1912).
- **An alias never runs into the text after it.** Before a digit, ORG_1
  could read as ORG_11, another name. Replace now leaves such a name and asks
  for a space after it.
