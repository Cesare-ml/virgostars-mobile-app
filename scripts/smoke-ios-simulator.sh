#!/usr/bin/env bash
# Check process launch only; this does not validate UI or real-device behavior.
set -euo pipefail

APP="$(find src-tauri/gen/apple/build -type d -name '*.app' -print -quit)"
test -n "$APP" || { echo '::error::Simulator application not found' >&2; exit 1; }
BUNDLE_ID="$(/usr/libexec/PlistBuddy -c 'Print CFBundleIdentifier' "$APP/Info.plist")"
test "$BUNDLE_ID" = 'it.virgostars.mobile' || { echo '::error::Unexpected bundle ID' >&2; exit 1; }

# Use only an available, stopped iPhone; do not interfere with an existing session.
DEVICE="$(xcrun simctl list devices available --json | python3 -c '
import json, sys
devices = json.load(sys.stdin)["devices"]
for runtime in sorted(devices, reverse=True):
    if not runtime.startswith("com.apple.CoreSimulator.SimRuntime.iOS-"):
        continue
    for device in devices[runtime]:
        if device.get("isAvailable") and device.get("state") == "Shutdown" and device.get("name", "").startswith("iPhone"):
            print(device["udid"])
            sys.exit(0)
sys.exit("No available stopped iPhone simulator")
')"

cleanup() {
  xcrun simctl shutdown "$DEVICE" >/dev/null 2>&1 || true
}
trap cleanup EXIT
xcrun simctl boot "$DEVICE"
xcrun simctl bootstatus "$DEVICE" -b
xcrun simctl install "$DEVICE" "$APP"
LAUNCH="$(xcrun simctl launch "$DEVICE" "$BUNDLE_ID")"
echo "$LAUNCH"
PID="${LAUNCH##*: }"
[[ "$PID" =~ ^[0-9]+$ ]] || { echo '::error::Simulator did not return an application PID' >&2; exit 1; }
for _ in {1..10}; do
  sleep 1
  kill -0 "$PID" 2>/dev/null || { echo '::error::Preview terminated shortly after launch' >&2; exit 1; }
done
echo 'Simulator preview launched and remained running for 10 seconds. UI and device behavior were not verified.'
