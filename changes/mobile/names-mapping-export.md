- **A Project page with many names opens faster.** Its names are grouped
  in one pass over its mapping, not a pass per name, so thousands of
  names, merged or not, load in milliseconds rather than seconds (part of
  #1653).
