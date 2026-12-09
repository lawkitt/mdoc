# Development

## Before users

Until the first store or public release with outside users (the
maintainer's own test builds don't count), this section overrides every
rule here and every lane brief. The goal: a change costs what it did in the
first weeks.

- Remove weight before adding any; add no gates. Delete a bad pattern's
  examples, since agents copy what they see.
- No compat: no migrations, converters, `Legacy` variants, fallbacks or
  old-data tests. Wipe the dev profile.
- No test by default: the profile's first two `rules` say when one is
  written and what it may assert. Tests don't specify screens; renders and
  design tokens do. A test a refactor breaks without changing behaviour is
  deleted. Test code stays under half the product code.
- Cross-provider review covers privacy and data paths; a finding that
  matters only with users is "moot".
- A rule added here removes one. A milestone ends with a removal item, done
  when net lines fell, and reports the median Queue time, the test-to-code
  ratio and this file's length.

## Build from source

All dependencies are public:
`git clone https://github.com/lawkitt/mdoc.git`, `cd mdoc`, then `cargo run`.
Development commands are [just](https://just.systems) recipes that CI runs
too.

**The repository gate.** Before a PR is ready, run `just lint` and the tests
of what it changes (the profile's `gate` below). A slow test is a bug to
fix, not a limit to raise; tests never retry, except the iOS smoke set once.

## Docs

The code is the record of what mdoc does. Read this file and your area's
spec in [specs/](specs/). [ROADMAP.md](../ROADMAP.md) is the plan,
[Issues](https://github.com/lawkitt/mdoc/issues) the work,
[CONTEXT.md](../CONTEXT.md) terms, and [adr/](adr/) the few hard-to-reverse
choices. [privacy.md](privacy.md) is for users.

### Writing docs

- **A doc line says what the code can't**: intent, a promise to users, a
  rejected option, or why code that looks wrong is right. A line that
  restates code, tests, lint, config or `just --list` is a *cache*: it goes
  stale, so delete it. History lives in git, PRs and issues.
- **Specs hold what the code can't show.** One rule per bullet, with at
  most one "because" clause, paths only where an agent must go, and no
  narration. A rule about privacy, document loss or detection quality that
  a test can pin becomes that test and leaves the spec; no other rule
  becomes a test, and a behaviour the code already shows leaves.
- **ADRs** record a choice that is hard to reverse, surprising without
  context and the result of a real trade-off. Template: title;
  `Status: Accepted, YYYY-MM-DD.`; Why; Rejected; Revisit when. A change
  rewrites the ADR in place; numbering follows [adr/README.md](adr/README.md).
- **Comments** give a non-obvious why in their own words, without decision
  numbers or history.
- **CONTEXT.md** keeps a term only if it fixes a word users see, forbids a
  synonym, or names a domain idea with no type in the code.
- Grills decide product questions only (what users see, data formats,
  privacy, releases, scope); their record goes in a PR or issue. A refactor
  gets a one-screen plan in its issue. Docs for one script or module live
  beside it, in its header or folder README. Agent guidance lives here: no
  `AGENTS.md` or `CLAUDE.md`.
- Survey or before-and-after PNGs go in the PR. Evidence stays only while a
  rerun script reads it; acceptance results go in the release's issue.
- A PR that trims rules lists each one it dropped, with a reason.

### Roadmap upkeep

[ROADMAP.md](../ROADMAP.md) is one page, [backlog.md](backlog.md) holds
ideas, and each ticket is an issue
([ADR 0132](adr/0132-tickets-are-issues.md)).

- An issue has one kind label: `item`, `bug`, `flaw` (a detection miss),
  `test` (flaky or quarantined), `ci`, `record` (a grill record or spec) or
  `maintainer` (the maintainer's rows). `hub:` labels are extra.
- It does one job and is open only while someone must act. A record holds
  decisions, its comments only corrections; it closes once its work is
  ticketed or merged, a `test` issue once its test is fixed or deleted. A
  run has one channel issue, closed with a digest.
- Only a grill's ticket step or the maintainer creates an `item`: what and
  why, `**Blocked by:**`, `**Done when:**` on one line, its record. Its
  number is its name; answers about it go on it. A hub files `bug`, `test`
  and `ci` freely; its ideas go to the backlog's end.
- Every `item` has a milestone, a release or a track; its description holds
  scope, gates and order. A release's holds only what blocks it, about five
  must-fix items.
- A bug enters the patch milestone when it gives wrong output, loses data or
  makes an action fail silently, and needs no design decision.
- Finishing an item: its PR says `fixes #n`; a change users can see adds a
  `changes/<slug>.md` ([format](../changes/README.md)). Roadmap updates ride in it, never in a
  PR of their own.
- Groom after each release and acceptance run: close the milestone, triage
  issues and fork upstreams, pick the next minor's items, merge green patch
  and minor crate bumps, close superseded ones. Major bumps and new crates go
  to the maintainer.

## Code layout

[ADR 0069](adr/0069-app-architecture-and-code-ownership.md) sets ownership.
Conversion and OCR algorithm changes belong in the dependency forks
([ADR 0001](adr/0001-conversion-and-ocr-in-dependency-forks.md)). Each
module's header says what it owns.

**Where code goes:**

- New state goes into an owner with private fields, never onto `Workspace`
  or `DocumentView` unless it is view state (focus handles, scroll, hover).
- A state machine is a plain struct whose transitions are synchronous,
  GPUI-free and return that owner's effect enum; the view carries effects
  out. No trait hierarchy or service container.
- Logic that needs no GPUI goes into a GUI-free crate (`mdoc-store`,
  `mdoc-import`, `mdoc-detect`, `mdoc-pii`, …), with typed errors.
- A document reaches the window only through `TabEvent`. Actions live with
  the feature that handles them. Boundary easements were declined
  ([#895](https://github.com/lawkitt/mdoc/issues/895)).
- A user-facing key binding is a row in `apps/desktop/src/commands/shortcuts.rs`; plumbing keys
  (Tab in a control group, moving in a menu, caret basics) stay with the
  feature.
- mdoc is an application: code the binary cannot reach is dead unless a
  named consumer exists.
- A refactor preserves behaviour; anything a user can observe needs its own
  decision. Judge it by clearer ownership, explicit effects and measured
  cost; file size alone never justifies a split.
- Desktop flow tests boot through the real tab shell with production
  dependencies and deterministic fixtures, never real downloads.
- A closed tab or stale completion never changes another tab or frees a
  running worker's slot.

**Dependencies.** `Cargo.toml` is the only place to change a revision:
`just lint` fails when `Cargo.lock` isn't what cargo resolves from it. An
exact pin carries its reason in a comment. Bump `dirs`, `aes-gcm` and
`docxide-pdf` deliberately, one PR each, checking their paths, Vault files
and the preview corpus. Leave global Cargo configuration alone (other
projects share it), and never distribute local user-provided fixtures (they
may hold real names).

**Native checks.** Appearance, shortcuts, IME, accessibility, GPU
presentation and installers need a native run by agents in the PR, on both
platforms. A manual row covers only what no test, render or CI can, and is
run, tested or dropped each release. A slow check is dropped or cheapened
unless it guards leaked or wrongly restored names
([#1492](https://github.com/lawkitt/mdoc/issues/1492)).

**Tests and OS services.** A test never asks the OS's security or identity
services: `mdoc-store`'s `deny-os-services` feature makes those calls panic
in every test build, and a new call into one goes behind the same guard.

**Shell scripts.** Recipes stay one command; anything longer is a Bash
script in [scripts/](../scripts/README.md) that sources `lib.sh`, no
`xtask`. Scripts run in Git Bash on Windows; one whose header says so stays
Bash 3.2 compatible for macOS's `/bin/bash`.

## Build cache

- A dependency gets its own dev `opt-level` (2) only when a profile shows it
  hot and the cold test build grows no more than about 30% on macOS and
  Windows.
- Never override profiles or `RUSTFLAGS` through environment variables, or
  share a `CARGO_TARGET_DIR` between worktrees: both invalidate artifacts,
  and a shared one tested stale code.
- After a toolchain bump or large dependency update, run
  `cargo clean --profile dev`: Cargo never deletes superseded artifacts.

## Fleet

- Other machines: the maintainer's `fleet` skill. A lane's stop rules,
  Android's freeze ([#1610](https://github.com/lawkitt/mdoc/issues/1610))
  included, are the profile's `rules` below.
- A GUI check runs a debug build with `MDOC_DEV_PROFILE=<new folder>`
  (macOS and Windows): the Keychain and DPAPI are never asked. Without it,
  a debug build uses the real profile.
- A change to a shared type, record format or core API has one owner on
  one branch and lands as a few large PRs, reviewed by area; other lanes
  take only independent work. A hub runs at most 3 lanes.
- The [quarantine](specs/ci.md#quarantine) list is capped at 16: adding a
  test means fixing or deleting one
  ([#1264](https://github.com/lawkitt/mdoc/issues/1264)).

**Profile.** The maintainer's `fleet` tools read this block; change it
with the rules above.

```toml fleet-profile
version = 1
base = "main"
roadmap = "ROADMAP.md"
read_first = [
  "`docs/development.md` (Fleet, Code layout, repository gate)",
  "`CONTEXT.md` (the terms the item uses)",
]
# The tests of what a change touches: the app is `-p mdoc --features
# headless-renders`, a script's suite `bash scripts/<area>/test-<suite>.sh`, and a
# change to Cargo.lock, the toolchain or .config/nextest.toml runs `just test`.
gate = ["just lint", "cargo nextest run -p <each changed crate>"]
merge_queue = true
checks = ["lint (ubuntu)", "merge-gate"]
rules = [
  "Write no test unless the change touches a name leak, document or Vault loss, detection quality on a fixture, or a bug a user could hit (failing-first). Go through a public surface (an exported FFI object, `Vault`, `recognition::proposals`, a fixture, the real tab shell); never assert private items, intermediate state, call order, counters, copy, sizes or old formats. A review finding gets a test only on those grounds. Why: tests of internals broke on every refactor and caught no bug.",
  "No new UI test or snapshot. What users see goes in a headless scene (desktop) or the agent's GUI or simulator check; keyboard, IME, appearance and accessibility too. The iOS smoke set holds at most 8 UI tests: adding one removes one. Why: UI tests and snapshots froze layouts and took most of the CI time.",
  "Never run the app against the real profile (`~/Library/Application Support/mdoc`, `%LOCALAPPDATA%\\mdoc`) or touch the real Keychain key; tests use injected stores, and a GUI row runs a debug build with `MDOC_DEV_PROFILE=<new scratch folder>`. Why: that profile holds the maintainer's real documents and names.",
  "Stop and report to the hub before adding a dependency, vendoring code, patching `vendor/` or a GPUI platform crate, or editing outside the item's area.",
  "Android code is frozen while its CI is paused (#1610): stop and report to the hub before editing `apps/android/**` or `scripts/android/**`.",
]

[disk]
per_worktree_gib = 30
first_build_gib = 40
warm_gib = 15

[renders]
# A new scene gets a picture only when it shows a layout no other scene shows; a text-only variant is an assert.
produce = "`just headless-renders <new-directory> '<globs>'`, only the screens the change touches; without globs, every screen"
# The change sheet, also on every queue run; sheet.md says when nothing changed. screens= adds pictures it left out.
fetch = "dispatch `ci-desktop.yml` on the branch with `-f os=macos`, then `gh run download <run> --name renders-macos-sheet --dir <new-directory>`: read `sheet.md`, then each changed screen's `before/` and `after/` pictures. Other screens: `-f screens=<globs>` and `--name renders-macos-screens`"
done_when = "headless renders of {what}, light and dark (the hosted desktop job uploads them)"

[bookkeeping]
issue = "the PR body says `fixes #{number}`; no roadmap edit"
fragment = "only for a change users can see: add `changes/{slug}.md`, or `changes/ios/{slug}.md` / `changes/android/{slug}.md` for one app, `changes/mobile/{slug}.md` for both (format in `changes/README.md`)"

[ci]
scarce = { macos = { slots = 5, labels = ["macos-26", "xcode-27"] } }
shadow = "they pass a shadow run on `ci-shadow/main/<name>` before the hub enqueues them (`docs/specs/ci.md`, Changing CI). A change that adds or alters a red path also needs a deliberately broken twin that must fail. Delete both branches afterwards."
targets = "Since the rollout (#1611 merged, 2026-12-06T08:06:48Z): `scripts/ci/ci-stats.sh --since 2026-12-06T08:06:48Z` gives a core change's queue median of 30 minutes or less, and no failed `merge-gate` status on a queue commit in that window names `no macOS runner` (read every one, not only the script's drop summary, which leaves out drops the PR also caused); the maintainer reviews both at the 2026-12-20 check."
runners = { windows = '`fleet run windows -- powershell -NoProfile -Command "Get-Content E:\ci\out\queue-windows\status.txt"`: its `heartbeat:` line is from the last 5 minutes and it has no `offline:` line' }
notes = [
  "`docs/specs/ci.md` has a 500-word ceiling (docs-lint; count with `LC_ALL=en_US.UTF-8`): make room by tightening lines that restate the code, never by raising it.",
  "On the Mac, reproduce a hosted iOS failure with Xcode 27.2 (ADR 0124): a queue or branch failure on the iOS 26.2 Simulator runtime (the default), a nightly one with `MDOC_XCODE=builds` (iOS 27.2).",
]

[machines.macbook-air]
setup = "Never set `CARGO_TARGET_DIR`: this worktree builds into its own `target/` (a shared one gives stale builds). First build is cold."
builds = ["rust", "macos", "ios"]

[machines.windows]
disk_check = "`Get-PSDrive E` (not `just disk`, which fails while another lane builds)"
lanes = { windows-lane-1 = 'E:\t3\worktrees\mdoc\windows-lane-1', windows-lane-2 = 'E:\t3\worktrees\mdoc\windows-lane-2', windows-lane-3 = 'E:\t3\worktrees\mdoc\windows-lane-3', windows-lane-4 = 'E:\t3\worktrees\mdoc\windows-lane-4' }
notes = "Every lane, the root checkout and the queue runners' homes (`E:\\ci`) are on `E:`, a ReFS Dev Drive (a VHDX on `D:`); `CARGO_HOME` and `RUSTUP_HOME` stay on `C:`."
builds = ["rust", "windows"]

[machines.wsl]
disk_check = "`df -h ~`"
lanes = { wsl-lane-1 = "~/.t3/worktrees/mdoc/wsl-lane-1" }
gate = ["cargo test -p mdoc-pii -p mdoc-editor -p mdoc-history"]
notes = "Only the platform-neutral crates build here; a Linux build of the app is not a shipped target."
builds = ["rust-neutral"]
```
