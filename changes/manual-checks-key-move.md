- **A release run checks the Vault key over an update on macOS.** A hosted Mac
  updates v0.4.0, which keeps its key in the login keychain, to the build
  being released: the document opens with nothing asked, and the key is where
  the build keeps it, the same after a relaunch (refs
  [#1511](https://github.com/lawkitt/mdoc/issues/1511)).
