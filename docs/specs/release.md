# Releases

How desktop and mobile builds are cut, signed, accepted and published; the
recipes and workflows say how each step runs.

## Targets and channels

- Desktop ships for Apple Silicon macOS (`.dmg`) and Windows x64 (the NSIS
  `.exe`, no `.msi`, no `.zip`), through GitHub Releases only. Linux, Intel
  macOS and Windows arm64 build from source, unsupported. winget, Homebrew
  and Scoop return with signed `1.0` builds. No Nix.
- A future `.msi` reuses UpgradeCode `3D50EAE8-D339-41B6-82BC-126389601487`.
- The installer lists mdoc under Open with, never as the default app.
- iOS ships through TestFlight and then the App Store. Android ships to
  Play's internal track and as a Play-signed APK on a draft GitHub Release.

## Pipeline rules

- Actions are pinned to full commit SHAs; only the release-publishing job
  has `contents: write`. The default `GITHUB_TOKEN` is read-only; Actions
  cannot approve PRs; fork PRs need approval to run.
- Each platform's secrets live in its own environment (`release`,
  `release-ios`, `release-android`), which admits only `main` and its
  tags (`v*`, `ios-v*`, `android-v*`), without required reviewers.
- No signing secret or upload key is on the maintainer's machines,
  readable from a feature branch, or in chat, files or remote URLs. Only the
  maintainer enters or revokes one.
- Nothing installable is published without the maintainer: agents stop at
  drafts and internal tracks.
- Never pipe answers to `just release`'s prompts; an unattended run passes
  `--yes`.
- No runner: agents run `scripts/release/rerun-no-runner.sh <run-id>` unasked.

## macOS signing

To set up Developer ID signing or replace the certificate, the account
holder `cd`s alone into the directory whose direnv `.envrc` loads the
`CERTIFICATE_OSX_*` variables from the Keychain and runs this, which pipes
every value:

```sh
gh api -X PUT repos/lawkitt/mdoc/environments/release
for pair in APPLE_CERTIFICATE=CERTIFICATE_OSX_P12_DATA APPLE_CERTIFICATE_PASSWORD=CERTIFICATE_OSX_P12_PASSWORD APPLE_ID=CERTIFICATE_OSX_ID APPLE_PASSWORD=CERTIFICATE_OSX_APP_PASSWORD; do
  src=${pair#*=}
  [[ -n ${(P)src} ]] || { echo "$src is empty"; break; }   # zsh
  printf %s "${(P)src}" | gh secret set "${pair%%=*}" --env release -R lawkitt/mdoc
done
gh variable set APPLE_TEAM_ID --env release -R lawkitt/mdoc --body F33DLM8K53
gh variable set APPLE_SIGNING_IDENTITY --env release -R lawkitt/mdoc --body "Developer ID Application: Tebriz Tagiev (F33DLM8K53)"
```

- Signing exists because from macOS 15 right-click → Open no longer
  bypasses Gatekeeper, and lawyers give up at Open Anyway.
- The certificate expires on 2027-02-01 and the membership renews yearly:
  replace the secrets before expiry. A lapse blocks new builds, never
  published ones.
- Windows builds stay unsigned until `1.0`, because Microsoft's Trusted
  Signing limits individual eligibility and SmartScreen's "Run anyway" is
  one click.
- A Developer ID provisioning profile (App ID `io.github.lawkitt.mdoc` with
  **Keychain Sharing**, in `APPLE_PROVISIONING_PROFILE_BASE64`) keeps the
  Vault key in the data protection keychain, so macOS never asks for the
  login password.
- `keychain-launch-check.sh` never runs on a Mac that holds a Vault key.

## Release candidates

- A minor gets one RC and full desktop acceptance; must-fix fixes are
  re-checked on a debug build with a scratch profile, only the rows each
  touches.
- Cut another RC only for a feature after rc.1, or a fix to what only a
  signed, installed build exercises (installer, signing, update, the
  keychain Vault key); full acceptance then runs on it.
- A patch gets no RC: a green release run, a test for each fix, and a
  desktop session only for rows a fix touches.
- The maintainer's part of a minor is the verdict, a yes to publish and
  starting the two desktop sessions; of a patch, the yes. A row returns to
  them only when its code changed and no test reaches it, at most 3
  ([#1492](https://github.com/lawkitt/mdoc/issues/1492)).
- Agents never run a signed build on the maintainer's machines, because it
  uses the real profile and Keychain; hosted runners check it.
- A minor publishes once CI's checks and both sessions end with no must-fix
  Fail. A check that didn't run, or the installed Mac check after 2 hours
  without a runner, is recorded as not run, never as a pass; publishing is
  the maintainer's call.
- iOS acceptance keeps at most 8 rows.
- During acceptance only test-only and CI-only PRs merge; product PRs and
  fork rev bumps wait for both runs.

## Desktop acceptance

Hosted runners check the installed app from outside, with no test hooks in a
release build. A group not
[built yet](https://github.com/lawkitt/mdoc/milestone/16) counts as not run.

Once per minor, the maintainer starts a Claude Desktop session on the Mac and
one on the PC ([brief](../../scripts/desktop-session/README.md)), in their own
account, when free for an hour. Each runs these rows with full display
control, then walks the app freely.

| ID | Check |
|---|---|
| S1 | Files dropped from Finder or Explorer onto Home and the sidebar open; an image dropped on a Project page lands in it |
| S2 | *macOS:* "Open with" from the OS opens a file in mdoc |
| S3 | *macOS:* the menu bar shelf's Copy for AI and a drag of a ready document into TextEdit both deliver the aliased text |
| S4 | ⌃Tab or Ctrl+Tab held, stepped and released opens the chosen document |
| S5 | Russian typed on a Russian layout appears correctly in the editor and find, and misspellings are underlined |
| S6 | *Windows:* Win+V doesn't hold a marked hand copy |
| S7 | Moving a document with a reply between Projects keeps the reply's names right |
| S8 | *macOS:* quitting from ⌘Q or the Dock asks nothing and keeps the last edit |

- A session runs a debug build of the RC's commit on a scratch profile,
  other apps hidden and Do Not Disturb on. Input it didn't make stops it. It
  opens no browser or AI app and answers no system dialog.
- Never delete a Vault key: the Vault becomes unreadable.
- Show only public fixtures (`docs/product-media/`, `tests/fixtures/`).
- Results go in one issue per release, each row Pass, Fail or Not run.
  A Fail gets its own issue and the run goes on; nothing is fixed during a
  run.
- A Fail is must-fix when it loses data, blocks a listed flow, or leaves a
  control unreachable by keyboard; anything else becomes an issue
  outside the release milestone.

## iOS betas

- Agents never sign in to App Store Connect, and only the maintainer
  changes `MARKETING_VERSION`.
- **Gate:** `just ios-device-test` on the commit to be tagged. If the gate
  phone is unreachable, tell the maintainer and tag nothing; the gate is
  never skipped. A build for Lawyers also passes on the iPhone 17 Pro,
  which gets mdoc from TestFlight only.
- **What to Test**, kept outside the repository, says what is new for
  testers since the last uploaded build (from the `changes/ios/` and
  `changes/mobile/` fragments; recognition in a line or none), what to try
  and the known gaps.
- An agent on the Mac with the gate's phone tags with `just release-ios`
  and reports version, build and run link once the build is in
  "Maintainer". Rerun a runner or network failure once; any other failure
  gets a fix PR and a new `rc.N`.
- Builds for the "Lawyers" group (5 to 10 invited testers, no public link)
  go at most weekly, for a fix that affects testers; internal builds have
  no cap. The maintainer adds testers, answers Beta App Review and releases
  the plain `ios-v<x.y.z>`.
- The App Store Connect key has the Admin role, the least cloud signing
  accepts.
- Testers send feedback through TestFlight only. App Store submission waits
  for a run on a real iPad.
- **Last resort**, hosted macOS down for long: the maintainer archives a
  clean full-history checkout of the tag in Xcode (after
  `MDOC_REQUIRE_FULL_HISTORY=1 just ios-core`) and distributes with "App
  Store Connect", never "TestFlight Internal Only".

## iOS acceptance

On a TestFlight build, by the maintainer, before Lawyers get a version.

| ID | Check |
|---|---|
| I1 | Scan with the document camera recognizes a printed English and Russian page |
| I2 | On cellular, the model download asks first; leaving the app keeps it going |
| I3 | After locking the phone, the Vault is unreadable to a backup or file browser, and a restored backup starts empty |
| I4 | A 20-page scan and Find names keep running in the background, or offer to resume on return |
| I5 | Share to the ChatGPT or Claude app sends aliases only; Restore with mdoc from the AI app restores the names |
| I6 | Below the device floor, setup offers only text recognition and the app says why it cannot find names |

## Android

- Google holds the app signing key (Play App Signing); CI holds only a
  resettable upload key in `release-android`.
- Run `just android-device-test` before every Android release after the
  first.
- Play's Data safety form says no data is collected.
- Firebase Test Lab phones get public fixtures only; Test Lab closes on
  2027-09-30.
- Closed testing follows iOS: `android-v<x.y.z>-rc.N` tags, one invite-only
  "Lawyers" track, the same "never client files" line.
