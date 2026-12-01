- **The Vault key survives its move on macOS.** A build with a provisioning
  profile moves the Vault key, and a recovery key kept for it, from the login
  keychain to the data protection keychain. The old item goes only once the
  copy reads back, and deleting it can't reach the copy (refs
  [#1524](https://github.com/lawkitt/mdoc/issues/1524)).
