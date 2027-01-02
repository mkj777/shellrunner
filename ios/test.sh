#!/bin/sh
# Builds the debug host and the app, boots a fresh simulator and runs the app's UI tests against the host.
set -eu
deadline=$(($(date +%s) + ${IOS_TOTAL_LIMIT:-1080}))
left() { echo $((deadline - $(date +%s))); }
cd "$(dirname "$0")"
step() { echo "ios/test.sh $(date +%T) $*"; }
step "building the host"
cargo build --manifest-path ../src-tauri/Cargo.toml
host="$PWD/../src-tauri/target/debug/shellrunner"
root=$(mktemp -d /tmp/sr-ui.XXXXXX)
out=${IOS_OUT:-$root}
mkdir -p "$out"
cpus=$(sysctl -n hw.ncpu)
load1() { sysctl -n vm.loadavg | awk '{print int($2)}'; }
# Logs load, memory, disk, the number of simulator processes and the busiest processes every 15 s.
watch_load() {
  while :; do
    ps -Ao %cpu=,rss=,comm= -r >"$root/ps" 2>/dev/null || true
    sim=$(grep -c "RuntimeRoot" "$root/ps" || true)
    top=$(awk 'NR<=4 { cpu=$1; rss=$2; $1=""; $2=""; sub(/^ +/, ""); n=split($0, p, "/"); printf "%s%% %dM %s; ", cpu, rss/1024, p[n] }' "$root/ps")
    line="load $(date +%T) $(sysctl -n vm.loadavg | tr -d '{}') sim $sim swap $(sysctl -n vm.swapusage | awk '{print $6}') disk $(df -h / | awk 'NR==2{print $4}') free $(memory_pressure -Q 2>/dev/null | awk '/free percentage/{print $NF}') top $top"
    echo "$line" | tee -a "$out/load.log"
    sleep 15
  done
}
watch_load &
sampler=$!
stop_sampler() {
  pkill -P $sampler 2>/dev/null || true
  kill $sampler 2>/dev/null || true
}
trap 'stop_sampler' EXIT
mkdir -p "$root/data" "$root/home/.claude" "$root/home/.codex" "$root/work"
echo '{"tokens":{"access_token":"codex-token","account_id":"a"}}' >"$root/home/.codex/auth.json"
printf '{"claudeAiOauth":{"accessToken":"test-token","expiresAt":9999999999999,"subscriptionType":"max"}}' >"$root/home/.claude/.credentials.json"
echo '{}' >"$root/home/.claude/.claude.json"

step "building the app"
xcodegen generate --quiet
project="-project Shellrunner.xcodeproj -scheme Shellrunner"
# shellcheck disable=SC2086
xcodebuild build-for-testing $project -destination 'generic/platform=iOS Simulator' -quiet

unset SHELLRUNNER_PANE SHELLRUNNER_BUS CLAUDE_CONFIG_DIR CODEX_HOME SHELLRUNNER_DATA SHELLRUNNER_HOME
unset GH_TOKEN GITHUB_TOKEN
export SHELLRUNNER_GH=/usr/bin/false
export SHELLRUNNER_NO_PROFILE=1 SHELLRUNNER_TRUST_CLAIMED=1
export SHELLRUNNER_USAGE_URL=http://127.0.0.1:1/ SHELLRUNNER_CODEX_USAGE_URL=http://127.0.0.1:1/
# Runs the host program for one test's group: its own computer, or studio, the second computer the app can choose.
as() {
  case $1 in a) mine=47616 theirs=47699 ;; *) mine=47618 theirs=47697 ;; esac
  folder="$root/$1"
  if [ "$2" = studio ]; then folder="$root/$1/studio" swap=$mine mine=$theirs theirs=$swap; fi
  role=$2
  shift 2
  (
    export COMPUTERNAME=Atlas
    [ "$role" != studio ] || export COMPUTERNAME=studio
    export SHELLRUNNER_DATA="$folder/data" SHELLRUNNER_HOME="$folder/home"
    export SHELLRUNNER_REMOTE_BIND=127.0.0.1:$mine SHELLRUNNER_PEERS=127.0.0.1:$theirs
    exec "$host" "$@"
  )
}
pids=
start_group() {
  mkdir -p "$root/$1/data" "$root/$1/work" "$root/$1/studio/data" "$root/$1/studio/home"
  cp -R "$root/home" "$root/$1/home"
  now=$(date +%s)
  printf '{"at":%s,"rate_limits":{"five_hour":{"used_percentage":62,"resets_at":%s},"seven_day":{"used_percentage":17,"resets_at":%s}}}' "$now" "$((now + 7200))" "$((now + 345600))" >"$root/$1/home/.claude/shellrunner-limits.json"
  if [ "$1" = a ]; then python3 -I UITests/fixtures.py "$root/$1"; fi
  as "$1" host host >"$out/host-$1.log" 2>&1 &
  pids="$pids $!"
  if [ "$1" = a ]; then
    as "$1" studio host >"$out/studio-$1.log" 2>&1 &
    pids="$pids $!"
  fi
  invite "$1"
}
# Prints the link of a new invitation into the group; with "again" the group already exists.
invite() {
  second=
  if [ "$1" = a ]; then second=$(as "$1" studio endpoint); fi
  python3 -I invite.py "$(as "$1" host endpoint)" "$second" "$root/$1/work" ${2:+"$2"} || {
    ps -Ao pid,stat,etime,command | grep "[s]hellrunner" >&2
    ls -l "$(as "$1" host endpoint)" "$(as "$1" studio endpoint)" >&2 || true
    exit 1
  }
}
stop_hosts() {
  for group in a b; do
    as $group host quit
    if [ "$group" = a ]; then as $group studio quit; fi
  done >/dev/null 2>&1 || true
  [ -z "$pids" ] || kill $pids 2>/dev/null || true
}
trap 'stop_sampler; stop_hosts; rm -rf "$root"' EXIT
step "starting the hosts"
start_group a >/dev/null
start_group b >/dev/null

# A new iPhone simulator on the newest runtime the SDK runs, unless IOS_DEVICE names one.
own=
forget_device() {
  [ -z "$own" ] || { xcrun simctl shutdown "$device" 2>/dev/null; xcrun simctl delete "$device" 2>/dev/null; } || true
}
if [ -n "${IOS_DEVICE:-}" ]; then
  device=$IOS_DEVICE
  xcrun simctl uninstall "$device" dev.shellrunner.ios 2>/dev/null || true
  xcrun simctl keychain "$device" reset
else
  sdk=$(xcrun --sdk iphonesimulator --show-sdk-version)
  pick=$(xcrun simctl list runtimes available -j | python3 -I -c '
import json, sys
sdk = tuple(int(n) for n in sys.argv[1].split("."))
runtimes = [r for r in json.load(sys.stdin)["runtimes"] if r["platform"] == "iOS"
            and tuple(int(n) for n in r["version"].split(".")) <= sdk]
runtimes.sort(key=lambda r: (any(t["name"] == "iPhone 17" for t in r["supportedDeviceTypes"]),
                             tuple(int(n) for n in r["version"].split("."))))
for runtime in reversed(runtimes):
    phones = [t for t in runtime["supportedDeviceTypes"] if t["productFamily"] == "iPhone"]
    if phones:
        phone = next((t for t in phones if t["name"] == "iPhone 17"), phones[0])
        print(phone["identifier"], runtime["identifier"])
        break
' "$sdk")
  [ -n "$pick" ] || { echo "ios/test.sh: no iOS runtime up to SDK $sdk with an iPhone" >&2; exit 1; }
  # shellcheck disable=SC2086
  device=$(xcrun simctl create shellrunner-ui-test $pick)
  own=1
  trap 'stop_sampler; stop_hosts; forget_device; rm -rf "$root"' EXIT
  step "made simulator $device ($pick)"
fi
step "booting the simulator"
xcrun simctl boot "$device" 2>/dev/null || true
xcrun simctl bootstatus "$device" >/dev/null
step "the simulator is up, load $(load1) on $cpus processors, $(($(sysctl -n hw.memsize) / 1073741824)) GB memory"
target="$project -destination id=$device"

trap 'stop_sampler; stop_hosts; forget_device; rm -rf "$root"' EXIT

for test in testFromTheFirstStartToLeaving testTheLargestTextSize; do
  case $test in testFromTheFirstStartToLeaving) group=a ;; *) group=b ;; esac
  invite=$(invite $group again)
  xcrun simctl uninstall "$device" dev.shellrunner.ios >/dev/null 2>&1 || true
  result="$out/$test.xcresult"
  rm -rf "$result"
  log="$out/$test.log"
  limit=$(($(left) - 30))
  [ $limit -gt 60 ] || { echo "ios/test.sh: no time left for $test" >&2; exit 1; }
  step "running $test, at most $limit s"
  TEST_RUNNER_PAIR_URL="$invite" \
    xcodebuild test-without-building $target -only-testing "ShellrunnerUITests/FlowTests/$test" \
      -parallel-testing-enabled NO -test-timeouts-enabled YES -default-test-execution-time-allowance 480 \
      -maximum-test-execution-time-allowance 480 -resultBundlePath "$result" >"$log" 2>&1 &
  tests=$!
  (sleep "$limit"; echo "ios/test.sh: $test ran over $limit s" >&2; kill -INT $tests; sleep 30; kill $tests 2>/dev/null) &
  watchdog=$!
  status=0
  wait $tests || status=$?
  pkill -P $watchdog 2>/dev/null || true
  kill $watchdog 2>/dev/null || true
  step "$test ended with $status"
  if [ "$status" != 0 ]; then
    echo "ios/test.sh: $test failed; its last steps:" >&2
    grep -E "^ +t = |Test Case|error:|failed" "$log" | tail -n 25 >&2 || true
    xcrun xcresulttool get test-results summary --path "$result" || tail -n 40 "$log"
    xcrun simctl spawn "$device" log show --last 5m --predicate 'process == "Shellrunner"' --style compact \
      >"$out/app.log" 2>&1 || true
    tail -n 30 "$out/host-$group.log"
    if [ "$group" = a ]; then tail -n 30 "$out/studio-a.log"; fi
    exit 1
  fi
  if [ -n "${KEEP_SHOTS:-}" ]; then
    mkdir -p "$KEEP_SHOTS/$test"
    xcrun xcresulttool export attachments --path "$result" --output-path "$KEEP_SHOTS/$test" >/dev/null 2>&1 || true
  fi
done
