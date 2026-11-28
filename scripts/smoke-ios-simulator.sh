#!/usr/bin/env bash
# Exercise startup and non-personal preference files; no physical-device claim.
set -euo pipefail

APP="$(find src-tauri/gen/apple/build -type d -name '*.app' -print -quit)"
test -n "$APP" || { echo '::error::Simulator application not found' >&2; exit 1; }
BUNDLE_ID="$(/usr/libexec/PlistBuddy -c 'Print CFBundleIdentifier' "$APP/Info.plist")"
test "$BUNDLE_ID" = 'it.virgostars.mobile' || { echo '::error::Unexpected bundle ID' >&2; exit 1; }

# Reuse a compatible runtime/device type, but create a disposable simulator.
echo 'Selecting an available iPhone simulator configuration.'
CONFIG="$(xcrun simctl list devices available --json | python3 -c '
import json, sys
devices = json.load(sys.stdin)["devices"]
for runtime in sorted(devices, reverse=True):
    if not runtime.startswith("com.apple.CoreSimulator.SimRuntime.iOS-"):
        continue
    for device in devices[runtime]:
        if device.get("isAvailable") and device.get("name", "").startswith("iPhone") and device.get("deviceTypeIdentifier"):
            print(runtime, device["deviceTypeIdentifier"])
            sys.exit(0)
sys.exit("No available iPhone simulator configuration")
')"
read -r RUNTIME DEVICE_TYPE <<< "$CONFIG"
echo 'Creating disposable iPhone simulator.'
DEVICE="$(xcrun simctl create 'VirgoStars temporary CI smoke' "$DEVICE_TYPE" "$RUNTIME")"

cleanup() {
  xcrun simctl shutdown "$DEVICE" >/dev/null 2>&1 || true
  xcrun simctl delete "$DEVICE" >/dev/null 2>&1 || true
}
trap cleanup EXIT
echo 'Booting iPhone simulator.'
xcrun simctl boot "$DEVICE"
echo 'Waiting for iPhone simulator boot.'
xcrun simctl bootstatus "$DEVICE" -b
echo 'Installing and launching preview.'
xcrun simctl install "$DEVICE" "$APP"
LAUNCH="$(xcrun simctl launch "$DEVICE" "$BUNDLE_ID")"
echo "$LAUNCH"
PID="${LAUNCH##*: }"
[[ "$PID" =~ ^[0-9]+$ ]] || { echo '::error::Simulator did not return an application PID' >&2; exit 1; }
for _ in {1..10}; do
  sleep 1
  kill -0 "$PID" 2>/dev/null || { echo '::error::Preview terminated shortly after launch' >&2; exit 1; }
done

# A fresh preview initializes these two bounded sections through native IPC.
echo 'Checking initialization of non-personal preferences.'
DATA_DIR="$(xcrun simctl get_app_container "$DEVICE" "$BUNDLE_ID" data)"
UI_FILE=''
CHART_FILE=''
for _ in {1..60}; do
  UI_FILE="$(find "$DATA_DIR" -name ui-preferences-v1.json -type f -print -quit)"
  CHART_FILE="$(find "$DATA_DIR" -name chart-settings-v1.json -type f -print -quit)"
  [[ -n "$UI_FILE" && -n "$CHART_FILE" ]] && break
  kill -0 "$PID" 2>/dev/null || { echo '::error::Preview terminated before preferences initialized' >&2; exit 1; }
  sleep 1
done
[[ -n "$UI_FILE" && -n "$CHART_FILE" ]] || { echo '::error::Native preference files were not initialized' >&2; exit 1; }
python3 - "$UI_FILE" "$CHART_FILE" <<'PY'
import json, sys
with open(sys.argv[1], encoding="utf-8") as f:
    ui = json.load(f)
with open(sys.argv[2], encoding="utf-8") as f:
    chart = json.load(f)
assert ui["version"] == 1 and set(ui["ui"]) == {"theme", "locale", "houseSystem"}
assert chart["version"] == 1 and set(chart["chart"]) == {"showAspects", "aspects", "points"}
PY
UI_HASH="$(shasum -a 256 "$UI_FILE" | cut -d ' ' -f 1)"
CHART_HASH="$(shasum -a 256 "$CHART_FILE" | cut -d ' ' -f 1)"
echo 'Restarting preview and checking preference persistence.'
xcrun simctl terminate "$DEVICE" "$BUNDLE_ID"
LAUNCH="$(xcrun simctl launch "$DEVICE" "$BUNDLE_ID")"
PID="${LAUNCH##*: }"
[[ "$PID" =~ ^[0-9]+$ ]] || { echo '::error::Simulator did not return a restart PID' >&2; exit 1; }
sleep 10
kill -0 "$PID" 2>/dev/null || { echo '::error::Preview terminated after restart' >&2; exit 1; }
[[ "$(shasum -a 256 "$UI_FILE" | cut -d ' ' -f 1)" == "$UI_HASH" && "$(shasum -a 256 "$CHART_FILE" | cut -d ' ' -f 1)" == "$CHART_HASH" ]] || {
  echo '::error::Native preferences changed unexpectedly after restart' >&2; exit 1;
}
echo 'Simulator preview started twice; non-personal preference files were initialized and survived restart. UI and physical-device behavior were not verified.'
