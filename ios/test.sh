#!/bin/sh
# Builds the debug host and the app, boots a fresh simulator, waits until it is quiet and runs the app's UI tests against the host.
set -eu
deadline=$(($(date +%s) + ${IOS_TOTAL_LIMIT:-1080}))
quiet_limit=${IOS_SETTLE_LIMIT:-300}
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
printf '{"at":%s,"rate_limits":{"five_hour":{"used_percentage":62,"resets_at":4102444800},"seven_day":{"used_percentage":17,"resets_at":4102444800}}}' "$(date +%s)" >"$root/home/.claude/shellrunner-limits.json"

step "building the app"
xcodegen generate --quiet
project="-project Shellrunner.xcodeproj -scheme Shellrunner"
# shellcheck disable=SC2086
xcodebuild build-for-testing $project -destination 'generic/platform=iOS Simulator' -quiet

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
  trap 'stop_sampler; forget_device' EXIT
  step "made simulator $device ($pick)"
fi
step "booting the simulator"
xcrun simctl boot "$device" 2>/dev/null || true
xcrun simctl bootstatus "$device" >/dev/null
step "the simulator is up; waiting until the load falls under $cpus"
waited=0
while [ "$(load1)" -ge "$cpus" ] && [ $waited -lt "$quiet_limit" ] && [ "$(left)" -gt 300 ]; do
  sleep 10
  waited=$((waited + 10))
done
step "waited ${waited}s, load $(load1) on $cpus processors, $(($(sysctl -n hw.memsize) / 1073741824)) GB memory"
target="$project -destination id=$device"

unset SHELLRUNNER_PANE SHELLRUNNER_BUS CLAUDE_CONFIG_DIR CODEX_HOME
export SHELLRUNNER_DATA="$root/data" SHELLRUNNER_HOME="$root/home" SHELLRUNNER_NO_PROFILE=1 SHELLRUNNER_TRUST_CLAIMED=1
export SHELLRUNNER_REMOTE_BIND=127.0.0.1:47616 SHELLRUNNER_PEERS=127.0.0.1:47699 SHELLRUNNER_USAGE_URL=http://127.0.0.1:1/
export SHELLRUNNER_CODEX_USAGE_URL=http://127.0.0.1:1/
# A second computer in the group, so the app has one to choose.
studio() {
  COMPUTERNAME=studio SHELLRUNNER_DATA="$root/studio/data" SHELLRUNNER_HOME="$root/studio/home" \
    SHELLRUNNER_REMOTE_BIND=127.0.0.1:47699 SHELLRUNNER_PEERS=127.0.0.1:47616 "$host" "$@"
}
pid=
second=
start_hosts() {
  rm -rf "$root/data" "$root/studio" "$root/work"
  mkdir -p "$root/data" "$root/work" "$root/studio/data" "$root/studio/home"
  "$host" host >"$out/host.log" 2>&1 &
  pid=$!
  studio host >"$out/studio.log" 2>&1 &
  second=$!
}
stop_hosts() {
  "$host" quit >/dev/null 2>&1 || true
  studio quit >/dev/null 2>&1 || true
  kill $pid $second 2>/dev/null || true
  [ -z "$pid" ] || wait $pid $second 2>/dev/null || true
}
trap 'stop_sampler; stop_hosts; forget_device; rm -rf "$root"' EXIT

for test in testFromTheFirstStartToLeaving testTheLargestTextSize; do
  stop_hosts
  start_hosts
  invite=$(python3 -I invite.py "$("$host" endpoint)" "$(studio endpoint)" "$root/work")
  xcrun simctl uninstall "$device" dev.shellrunner.ios >/dev/null 2>&1 || true
  result="$out/$test.xcresult"
  rm -rf "$result"
  log="$out/$test.log"
  limit=$(($(left) - 30))
  [ $limit -gt 60 ] || { echo "ios/test.sh: no time left for $test" >&2; exit 1; }
  step "running $test, at most $limit s"
  TEST_RUNNER_PAIR_URL="$invite" TEST_RUNNER_WORK="$root/work" \
    xcodebuild test-without-building $target -only-testing "ShellrunnerUITests/FlowTests/$test" \
      -parallel-testing-enabled NO -test-timeouts-enabled YES -default-test-execution-time-allowance 300 \
      -maximum-test-execution-time-allowance 300 -resultBundlePath "$result" >"$log" 2>&1 &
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
    tail -n 30 "$out/host.log" "$out/studio.log"
    exit 1
  fi
  if [ -n "${KEEP_SHOTS:-}" ]; then
    mkdir -p "$KEEP_SHOTS/$test"
    xcrun xcresulttool export attachments --path "$result" --output-path "$KEEP_SHOTS/$test" >/dev/null 2>&1 || true
  fi
done
