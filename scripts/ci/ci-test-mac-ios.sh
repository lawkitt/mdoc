#!/usr/bin/env bash
# Run the Mac fallback with fake Xcode and no installed simulator, Rust or network.
source "$(dirname "$0")/../lib.sh"
[ "$(platform)" != windows-x64 ] || exit 0
tmp=$(mktemp -d)
trap 'rm -rf "${tmp:?}"' EXIT
mkdir -p "$tmp"/{bin,scripts/ci,scripts/ios}
cp scripts/lib.sh scripts/tools.env "$tmp/scripts/"
cp scripts/ci/{ci-mac-ios,quarantine}.sh "$tmp/scripts/ci/"
cp scripts/ios/ios-failed-tests.py "$tmp/scripts/ios/"
cd "$tmp"
export MDOC_MAC_BUILD_LOCKED=1 PATH="$tmp/bin:$PATH" TRACE=$tmp/trace QUARANTINE_FILE=$tmp/quarantine
export ID=03000000-1111-2222-3333-000000000001
echo 'ios:mdocTests/Case/testName  #5  2099-12-01' >quarantine
cat >scripts/ios/ios-toolchain.sh <<'STUB'
#!/usr/bin/env bash
[ "$*" = --no-simulator ] || exit 1
echo DEVELOPER_DIR=/fake
STUB
cat >bin/just <<'STUB'
#!/usr/bin/env bash
echo "$*" >>"$TRACE"
[ "$*" != "$FAIL" ]
STUB
cp bin/just scripts/ios/ios-core-cache.sh
cp bin/just scripts/ios/build-ios-core.sh
cat >bin/xcrun <<'STUB'
#!/usr/bin/env bash
echo "$*" >>"$TRACE"
case "$1 $2" in
  'simctl list')
    [ "$FAIL" != missing ] || { echo '{"runtimes":[]}'; exit; }
    echo '{"runtimes":[{"platform":"iOS","version":"'"$IOS_SIM_RUNTIME"'","buildversion":"'"$IOS_SIM_RUNTIME_BUILD"'","identifier":"runtime","isAvailable":true}]}'
    ;;
  'simctl create')
    if [ "$FAIL" = invalid ]; then echo all; else echo "$ID"; fi
    ;;
  'simctl bootstatus' | 'simctl shutdown' | 'simctl delete') [ "$3" = "$ID" ] ;;
  'xcresulttool get')
    if [ "$4" = tests ]; then echo '{"testNodes":[]}'; exit; fi
    n=1
    [ "$FAIL" != stale ] || ID=other
    [ "$FAIL" != empty ] || n=0
    echo '{"result":"Passed","passedTests":'"$n"',"failedTests":0,"skippedTests":0,"devicesAndConfigurations":[{"device":{"deviceId":"'"$ID"'","osBuildNumber":"'"$IOS_SIM_RUNTIME_BUILD"'"}}]}'
    ;;
  *) exit 2 ;;
esac
STUB
cat >bin/xcodebuild <<'STUB'
#!/usr/bin/env bash
echo "$IOS_SIM_RUNTIME|${TEST_RUNNER_MDOC_TIMING_TESTS:-}|$*" >>"$TRACE"
[[ $* = *"id=$ID "* && $* = *"-skip-testing:mdocTests/Case/testName"* ]] || exit 65
if [ "$FAIL" = hang ] && [[ $* = *-only-testing:mdocUITests* ]]; then
  exec sleep 15
fi
[[ $* != *"-only-testing:$FAIL "* ]]
STUB
chmod +x bin/* scripts/ios/*.sh
run() {
  local rc=0
  : >"$TRACE"
  FAIL=$2 MDOC_XCODE=${4:-} bash scripts/ci/ci-mac-ios.sh "$1" >log 2>&1 || rc=$?
  if [ "$rc" != "$3" ]; then
    cat log "$TRACE"
    die "got $rc instead of $3 for $1 $2"
  fi
}

run unit ok 0
grep -q 'only-testing:mdocTests' "$TRACE"
if grep -Eq 'mdocUITests|retry-tests' "$TRACE"; then die "unit ran UI or retried"; fi
grep -qx -- '--no-deps ios-release' "$TRACE"
run ui ok 0
grep -q 'only-testing:mdocUITests' "$TRACE"
if grep -Eq 'only-testing:mdocTests|ios-release' "$TRACE"; then die "UI repeated hosted unit work"; fi
run ui mdocUITests 1
run all ok 0 builds
grep -q '|1|.*only-testing:mdocUITests.*-retry-tests-on-failure' "$TRACE"
run all mdocUITests 1
[ "$(grep -cx "simctl delete $ID" "$TRACE")" = 2 ]
run unit '--no-deps ios-release' 1
run unit --fetch 75
run unit ios-core 1
MDOC_IOS_FIRST_TEST_LIMIT=0 run all hang 75
[ "$(grep -cx "simctl delete $ID" "$TRACE")" = 3 ]
run unit empty 75
run unit stale 75
run unit invalid 75
if grep -q 'simctl delete' "$TRACE"; then die "deleted an unknown simulator"; fi
run unit missing 75
if grep -q 'simctl create' "$TRACE"; then die "created a device on the wrong runtime"; fi
echo "ok: queue iOS parts, release build, simulator ownership, Nightly and missing results"
