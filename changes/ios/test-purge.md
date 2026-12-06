- **CI: the iOS UI tests shrink to a smoke set.** 16 UI test classes and
  23 unit tests go, among them every quarantined one and every flaky one
  outside the identity tests; what stays covers launch, a document,
  review, edit mode, Vault, identities and the privacy rules, so a UI
  part takes minutes less and fails less often
  ([ADR 0113](https://github.com/lawkitt/mdoc/blob/0aaf8f706e754d8b4c9ad905305b7bac194218a1/docs/adr/0113-ci-targets-by-commit-and-detection-off-macos.md)).
