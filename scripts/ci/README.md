# scripts/ci

See [CI](../../docs/specs/ci.md) for the merge rules.

## How the pieces fit

- GitHub builds one entry at a time and squash-merges up to four
  green entries. Required checks time out after 120 minutes.
- Queue, local runners and the gate use the commit’s `ci-areas.txt`
  against its merge base with `main`. A docs-only entry runs nothing.
- Only `main`’s `merge-gate.sh` decides merges. Check changes using
  `test-merge-gate.sh` and a read-only replay against shadow commits.
- Windows falls back to GitHub. Desktop Mac and iOS jobs can fall back
  to one Mac. Android is paused (#1610).

## Hosted iOS

- Keep each Xcode pin in `../tools.env` on what its image ships (tests:
  `macos-26`, builds: `xcode-27`): a runtime the image lacks downloads about
  8 GB per job.
- Parallel Simulator clones (`MDOC_IOS_TEST_WORKERS`) stay off: two clones
  were slower and failed UI tests.

## Caches

- Only `main` saves caches. Match job IDs in `main-caches.yml` or
  `main-caches-desktop.yml` to the consuming workflows. Include every
  cache input in trigger paths. An exact key is never saved twice.
- Retry failed warmers. Later pushes may skip them. Nightly saves
  desktop keys too.

## Rules

- No self-hosted Actions runners and no paid larger runners: on a public
  repository a fork PR could route jobs to a self-hosted machine, so the PC
  polls for queue commits instead. Workflows that read PR code have
  read-only tokens.
- Every script suite runs on every change that could break it, on hosted
  Linux at least.
- Infrastructure steps (emulator boot, Gradle and network fetches, `setup.sh`
  downloads) retry once, logged; tests do not.
- No external log store, and no link checker (it needs the network and
  flakes).
- An advisory with no fix yet gets a dated `deny.toml` ignore with its
  reason.
- Build tools (sccache, other linkers, Cranelift) wait until a job's warm
  build step passes 5 minutes; building takes 2 to 4 minutes of each job.

## Mac fallback

- An idle, powered Mac takes trusted jobs after two minutes without
  a worker, immediately on unassigned cancellation. It checks existing
  compilers and locks out heavy builds. Wrap direct commands with
  `scripts/dev/mac-build.sh cargo build` to respect that lock.
- Desktop cannot clear iOS. Combining local and hosted iOS requires
  the same passing hosted job ID at decision time. Unit includes Release.
  Reproduce Nightly with `MDOC_XCODE=builds scripts/ci/ci-mac-ios.sh all`.
- For routine checks on a trusted pushed `mac/` branch, use
  `scripts/ci/ci-pc.sh lint` (also `rust`, `check-bin`, `scripts`).
  It uses a separate Windows checkout and publishes no statuses.
- Nightly samples 25 settled entries per window. Use
  `scripts/ci/ci-stats.sh --since <UTC-time>` for a rollout.

## Trying it

- Shadow branches (`ci-shadow/main/*`) run as queue commits without
  merging. End their commit subjects "(#N)" so the group is not taken for
  third-party code. A docs-only top commit runs nothing, so a full-suite
  trial puts code and docs in one commit. The iOS UI part runs only for a
  change on the table's `ios` lines.
- `gh workflow run nightly.yml --repo lawkitt/mdoc` runs the nightly;
  `-f drill=true` runs only the CI targets job, forced red.

## The PC's runners

See `queue-runner-setup.ps1` for tasks, homes and output folders.

- **Check:** `status.txt` in each output folder has a `heartbeat:` line
  from the last 5 minutes and no `offline:` line; `queue-runner.sh status`
  on the PC also checks that the tailnet serves `/ci`.
- **Install or update at once:** in PowerShell, not as admin, from a
  checkout of current `main`:
  `powershell -ExecutionPolicy Bypass -File scripts\ci\queue-runner-setup.ps1`.
  An idle runner updates itself from `main`'s `queue-runner.sh` and
  `lib.sh`, which is why both stay at the top of `scripts/`.
- **Stop and start:** `powershell -ExecutionPolicy Bypass -File
  scripts\ci\queue-runner-setup.ps1 -Jobs android -Stop` disables the task
  and ends the runner with its job's whole tree (builds, Gradle, CI's
  emulator); `-Start` enables and starts it. `Stop-ScheduledTask` alone ends
  only the task's conhost: the runner goes on, and the task's 5-minute
  trigger would start it again anyway (#1554).
- **A runner that ended** comes back within 5 minutes; if one has not,
  `state\runner.log` in its home says why it ended.
- **After a restart:** if `status.txt` still says
  `tailnet: /ci not served`, check `tailscale status` first (a stopped
  Tailscale serves nothing: `tailscale up`), then restart the
  `mdoc queue CI web` task or run
  `tailscale serve --bg --set-path /ci http://127.0.0.1:8787`.
