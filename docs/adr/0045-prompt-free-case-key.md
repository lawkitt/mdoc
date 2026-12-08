# Prompt-free Vault key on macOS

Status: Accepted, 2026-10-14. The login-keychain move is superseded (#1667, 2026-12-07): a protected build creates its key in the data protection keychain and moves none.

## Why

A login-keychain item trusts only the code signature that created it, so a
key one build made prompts every build signed differently, and the prompts
look suspicious in a privacy app. Builds signed with a Developer ID
provisioning profile granting `keychain-access-groups` keep the key in the
data protection keychain, where access is by group, so it never asks and
survives updates. Each build decides its identity once at runtime; a dev
build keeps its own key and Vault, so it can never create a key that later
prompts the release. Launch reads the key with dialogs off. A protected
build moves the login-keychain keys over, unchanged, on the first read, and
deletes an old item only once the copy reads back, through calls that can
reach no other keychain
([#1524](https://github.com/lawkitt/mdoc/issues/1524)). Each release run
checks on a hosted Mac that no dialog shows.

## Rejected

- **A plaintext key file**, even for dev builds or as an opt-in default.
  The one exception is a debug build's `MDOC_DEV_PROFILE` scratch folder
  (#1153), which release builds ignore.
- **The per-query `kSecUseAuthenticationUIFail` flag**: it doesn't prevent
  the dialog; only the process-wide switch does.

## Revisit when

Apple changes how Developer ID apps get the data protection keychain.
