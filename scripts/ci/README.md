# scripts/ci

The merge queue's machinery; lanes need only
[docs/specs/ci.md](../../docs/specs/ci.md). Script and workflow headers say
what each piece does; this page says how they fit and why.

## How the pieces fit

- GitHub's merge queue (ruleset 26419046) builds one entry at a time, on
  `main` plus the PRs ahead of it, and squash-merges up to 4 green PRs at
  once (minimum 1, 5-minute wait); a required check with no conclusion
  after 120 minutes fails its entry.
- One diff decides every job: what a queue commit brings onto its merge
  base with `main`, routed by the commit's own `ci-areas.txt` (except a
  queue commit whose own change is docs only: see
  [ci.md](../../docs/specs/ci.md)). `queue.yml`
  (`ci-areas.sh --queue`), the PC's runners and `merge-gate.sh` all read
  it, so a job one skips, the others do not wait for.
- `merge-gate.sh` alone posts the verdict. `merge-gate.yml` runs `main`'s
  copy, never PR code, so test a change to it with `test-merge-gate.sh` and
  a dry run against shadow commits, not a shadow run's own `merge-gate`.

The hosted jobs are the `ci-*.yml` workflows. The PC posts `ci/windows`;
`merge-gate.sh` dispatches its hosted fallback. Hosted `ci/macos` has the
maintainer's Mac as its fallback, which posts `ci/macos (Mac)` (#1940). Android is paused (#1610):
no job runs for it, and the gate names it paused.

## Hosted iOS

- Keep each Xcode pin in `../tools.env` on what its image ships (tests:
  `macos-26`, builds: `xcode-27`): a runtime the image lacks downloads about
  8 GB per job.
- Parallel Simulator clones (`MDOC_IOS_TEST_WORKERS`) stay off: two clones
  were slower and failed UI tests.

## Caches

- Only `main` saves caches: a branch restores only its own and `main`'s.
  rust-cache keys by job id, so a job that builds something new needs a
  `main` job of the same id (`main-caches.yml` or
  `main-caches-desktop.yml`), or every queue commit builds it cold.
- A cache that matches its key exactly is never saved again; new builds
  reach it only under a new key (a job id, `Cargo.lock` or the toolchain).
  Those workflows run only for a push that changes a key's input (their
  `paths`): add a new input there, or its cache goes stale.
- Re-run a warmer that failed: no later push repeats it. The nightly saves
  the desktop keys too.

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
- iOS joins the Mac's fallback only if it still fails for want of a runner
  more than about once a week (#1940).
- Build tools (sccache, other linkers, Cranelift) wait until a job's warm
  build step passes 5 minutes; building takes 2 to 4 minutes of each job.

## Trying it

- Shadow branches (`ci-shadow/main/*`) run as queue commits without
  merging. End their commit subjects "(#N)" so the group is not taken for
  third-party code. A docs-only top commit runs nothing, so a full-suite
  trial puts code and docs in one commit. The iOS UI part runs only for a
  change on the table's `ios` lines.
- `gh workflow run nightly.yml --repo lawkitt/mdoc` runs the nightly;
  `-f drill=true` runs only the CI targets job, forced red.

## The Mac's runner

`../queue-runner.sh` with `QUEUE_CI_JOB=macos`, whose header says when it
takes a commit. `queue-runner-mac.sh install` starts it on the maintainer's
Mac, `uninstall` removes it. `queue-runner.sh` there also takes `status`,
`pause` (which stops a running job) and `resume`.

## The PC's runners

Two copies of `../queue-runner.sh`, one per job; `queue-runner-setup.ps1`'s
header names their tasks, homes and output folders.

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
