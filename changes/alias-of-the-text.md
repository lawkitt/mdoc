- **An alias that came with the text stays whole.** In a text pasted from an
  AI chat, `PERSON_99` could become `PERSON_1_99`, because mdoc took the
  "PERSON" in it for a name, and then asked about every "Person" in the
  Project. It no longer looks for names inside such an alias.
