#!/bin/sh
# Builds the debug host, starts it with its own folders and runs the app's UI tests against it.
set -eu
limit=${IOS_TEST_LIMIT:-800}
cd "$(dirname "$0")"
cargo build --manifest-path ../src-tauri/Cargo.toml
host="$PWD/../src-tauri/target/debug/shellrunner"
root=$(mktemp -d /tmp/sr-ui.XXXXXX)
out=${IOS_OUT:-$root}
mkdir -p "$out"
watch_load() {
  while :; do
    line="load $(date +%T) $(uptime | sed 's/.*load averages*: //') swap $(sysctl -n vm.swapusage | awk '{print $6}') disk $(df -h / | awk 'NR==2{print $4}') free $(memory_pressure -Q 2>/dev/null | awk '/free percentage/{print $NF}') top $(ps -Ao %cpu=,rss=,comm= -r | head -3 | awk '{n=split($3,p,"/"); printf "%s%% %dM %s; ", $1, $2/1024, p[n]}')"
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
xcodegen generate --quiet
device=${IOS_DEVICE:-$(xcrun simctl list devices available | grep -m1 -E '^ +iPhone' | grep -oE '[0-9A-F-]{36}')}
xcrun simctl boot "$device" 2>/dev/null || true
xcrun simctl bootstatus "$device" >/dev/null
xcrun simctl uninstall "$device" dev.shellrunner.ios 2>/dev/null || true
xcrun simctl keychain "$device" reset
target="-project Shellrunner.xcodeproj -scheme Shellrunner -destination id=$device"
# shellcheck disable=SC2086
xcodebuild build-for-testing $target -quiet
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
trap 'stop_sampler; stop_hosts; rm -rf "$root"' EXIT

# Once at the normal text size, once at the largest.
for size in "" UICTContentSizeCategoryAccessibilityXXXL; do
  stop_hosts
  start_hosts
  invite=$(python3 -I invite.py "$("$host" endpoint)" "$(studio endpoint)" "$root/work")
  rm -rf "$out/result.xcresult"
  xcrun simctl uninstall "$device" dev.shellrunner.ios >/dev/null 2>&1 || true
  log="$out/xcodebuild-${size:-normal}.log"
  TEST_RUNNER_PAIR_URL="$invite" TEST_RUNNER_WORK="$root/work" TEST_RUNNER_TEXT_SIZE="$size" \
    xcodebuild test-without-building $target \
      -parallel-testing-enabled NO -test-timeouts-enabled YES -default-test-execution-time-allowance 240 \
      -maximum-test-execution-time-allowance 300 \
      -resultBundlePath "$out/result.xcresult" >"$log" 2>&1 &
  tests=$!
  (sleep "$limit"; echo "ios/test.sh: the tests of text size '${size:-normal}' ran over $limit s" >&2; kill -INT $tests; sleep 30; kill $tests 2>/dev/null) &
  watchdog=$!
  status=0
  wait $tests || status=$?
  pkill -P $watchdog 2>/dev/null || true
  kill $watchdog 2>/dev/null || true
  if [ "$status" != 0 ]; then
    echo "ios/test.sh: text size '${size:-normal}' failed; the last test cases that began:" >&2
    grep -E "Test Case .* started|Test case .* (passed|failed)|failed|error:" "$log" | tail -n 15 >&2 || true
    xcrun xcresulttool get test-results summary --path "$out/result.xcresult" || tail -n 40 "$log"
    tail -n 30 "$out/host.log" "$out/studio.log"
    exit 1
  fi
  if [ -n "${KEEP_SHOTS:-}" ]; then
    mkdir -p "$KEEP_SHOTS/${size:-normal}"
    xcrun xcresulttool export attachments --path "$out/result.xcresult" \
      --output-path "$KEEP_SHOTS/${size:-normal}" >/dev/null 2>&1 || true
  fi
done
