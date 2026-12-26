- **Names in wrapped and quoted text stay together.** mdoc reads a name as one
  where a quoted mail wraps it, or where the line ends at its hyphen
  ("Smith-Jones"), and asks about a number split over two lines. What is left
  of a company beside a name found in it is asked about too. "A M Lee" is Anna
  Maria Lee, and "3Anna Petrova" no longer leaves "3Anna" in the text
  (fixes #2193).
