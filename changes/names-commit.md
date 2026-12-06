- **A change to several Vault records lands whole or not at all.** The
  Vault can now write a set of records as one commit: a crash or power
  loss at any step leaves either none of it or all of it, and the next
  open, read or refresh finishes one that was cut short (part of #1595).
