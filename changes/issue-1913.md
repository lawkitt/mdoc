- **A known name is hidden in shelf titles even when joined to other
  letters.** A document titled "Anna_Petrova contract", "annapetrova-2026"
  or "Anna Petrova2026" now shows "PERSON_1 contract", "PERSON_1-2026" and
  "PERSON_12026", whatever the letter case and even with character
  references or zero-width characters inside the name. A name under four
  letters, such as "Ann", still needs a whole word, so "Annual" stays
  (fixes #1913).
