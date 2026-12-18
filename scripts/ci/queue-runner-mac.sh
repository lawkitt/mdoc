#!/usr/bin/env bash
# Usage: scripts/ci/queue-runner-mac.sh [install | prepare | uninstall]
#
# The maintainer's Mac as a fallback for hosted ci/macos (#1940): a launchd
# agent of this user that runs `queue-runner.sh run` with QUEUE_CI_JOB=macos
# (its header says when it takes a commit).
#
#   install    prepare, then write the agent and start it; re-run from an
#              updated checkout to update it at once
#   prepare    only the runner's home, $QUEUE_CI_HOME (~/ci/queue-macos): a
#              clone, a copy of the runner, and its own Rust and tools
#   uninstall  stop and remove the agent; the home stays
#
# The runner uses the login gh keeps in this user's keychain, never a token
# from the environment. Pause it with `bash
# ~/ci/queue-macos/runner/scripts/queue-runner.sh pause` (or `resume`,
# `status`) and QUEUE_CI_JOB=macos.
source "$(dirname "$0")/../lib.sh"

[ "$(platform)" = macos-arm64 ] || die "for Apple Silicon macOS; the PC has queue-runner-setup.ps1"

agent=com.lawkitt.mdoc.queue-runner
plist=$HOME/Library/LaunchAgents/$agent.plist
home=${QUEUE_CI_HOME:-$HOME/ci/queue-macos}
repo=${QUEUE_CI_REPO:-lawkitt/mdoc}
# gh and git; the job's tools come from $home/cargo/bin.
path=/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin:/sbin

loaded() { launchctl print "gui/$(id -u)/$agent" >/dev/null 2>&1; }

stop_agent() {
  launchctl bootout "gui/$(id -u)/$agent" 2>/dev/null || true
  # bootout returns before the runner has ended its job.
  for _ in $(seq 1 90); do
    loaded || return 0
    sleep 1
  done
  die "$agent did not stop"
}

prepare() {
  local tool bin=$home/cargo/bin user_bin=${CARGO_HOME:-$HOME/.cargo}/bin ndk
  env -u GH_TOKEN -u GITHUB_TOKEN PATH="$path" gh auth status >/dev/null 2>&1 ||
    die "gh has no login of its own: run gh auth login without GH_TOKEN set"
  mkdir -p "$home/runner/scripts" "$home/state" "$bin"
  if [ ! -d "$home/mdoc/.git" ]; then
    echo "cloning $repo into $home/mdoc"
    git clone --quiet "https://github.com/$repo.git" "$home/mdoc"
  fi
  cp scripts/queue-runner.sh scripts/lib.sh "$home/runner/scripts/"
  # A rustup of its own; setup.sh installs the pinned toolchain into it.
  if [ ! -x "$bin/rustup" ]; then
    cp "$user_bin/rustup" "$home/rustup-init"
    CARGO_HOME=$home/cargo RUSTUP_HOME=$home/rustup RUSTUP_INIT_SKIP_PATH_CHECK=yes "$home/rustup-init" -y --quiet \
      --no-modify-path --profile minimal --default-toolchain none
    rm -f "$home/rustup-init"
  fi
  # Saves building them: setup.sh replaces one at another version.
  for tool in just cargo-nextest cargo-deny cargo-packager actionlint shfmt; do
    [ -x "$bin/$tool" ] || [ ! -x "$user_bin/$tool" ] || cp "$user_bin/$tool" "$bin/"
  done
  ndk=$(android_home)/ndk
  if [ ! -d "$home/android/ndk" ] && [ -d "$ndk" ]; then
    mkdir -p "$home/android"
    # A copy-on-write clone: no download, no disk.
    cp -Rc "$ndk" "$home/android/ndk"
  fi
  echo "prepared $home"
}

write_plist() {
  cat >"$plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>$agent</string>
  <key>ProgramArguments</key>
  <array>
    <string>/bin/bash</string>
    <string>$home/runner/scripts/queue-runner.sh</string>
    <string>run</string>
  </array>
  <key>EnvironmentVariables</key>
  <dict>
    <key>QUEUE_CI_JOB</key><string>macos</string>
    <key>QUEUE_CI_HOME</key><string>$home</string>
    <key>PATH</key><string>$path</string>
  </dict>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>ThrottleInterval</key><integer>60</integer>
  <key>ExitTimeOut</key><integer>60</integer>
  <key>StandardOutPath</key><string>$home/state/launchd.log</string>
  <key>StandardErrorPath</key><string>$home/state/launchd.log</string>
</dict>
</plist>
EOF
}

case "${1:-}" in
  prepare) prepare ;;
  install)
    # The running runner reads its copy of the script.
    stop_agent
    prepare
    mkdir -p "$(dirname "$plist")"
    write_plist
    launchctl bootstrap "gui/$(id -u)" "$plist"
    echo "installed $agent"
    ;;
  uninstall)
    stop_agent
    rm -f "$plist"
    echo "removed $agent; its home stays at $home"
    ;;
  *) die "usage: scripts/ci/queue-runner-mac.sh [install | prepare | uninstall]" ;;
esac
