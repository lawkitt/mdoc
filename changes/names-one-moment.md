- **A reply and its table are read at one moment.** `Vault::reply_names`
  and `ReplyHandle::names_table` read a reply, its owner and the owner's
  table of names under one lock, after any commit left is finished, so a
  reader paused across a move never restores a reply of before with a
  table of after. The connector's read receipt also names the table's
  revision: a name made in the Project between the check and the release
  sends the text to be read again (part of #1595).
