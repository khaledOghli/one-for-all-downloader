#!/bin/bash
# App Store screenshots: runs Shots/StoreShots.swift on a 6.9-inch iPhone and a 13-inch iPad
# (simulators of their own, created if missing) and puts the pictures in ./screenshots,
# plus 6.3-inch copies of the iPhone ones.
set -euo pipefail
cd "$(dirname "$0")"
out="$PWD/screenshots"; work="${TMPDIR:-/tmp}/ofa-shots"
rm -rf "$work" "$out"; mkdir -p "$out"
runtime=$(xcrun simctl list runtimes -j | python3 -c "import json,sys; print([r['identifier'] for r in json.load(sys.stdin)['runtimes'] if r['platform']=='iOS' and r['isAvailable']][-1])")
device() { # name, device type
  local id; id=$(xcrun simctl list devices -j | python3 -c "import json,sys; print(next((d['udid'] for ds in json.load(sys.stdin)['devices'].values() for d in ds if d['name']=='$1' and d['isAvailable']), ''))")
  [ -n "$id" ] || id=$(xcrun simctl create "$1" "$2" "$runtime")
  echo "$id"
}
for pair in "OFA Store iPhone:com.apple.CoreSimulator.SimDeviceType.iPhone-17-Pro-Max:iphone-6.9" "OFA Store iPad:com.apple.CoreSimulator.SimDeviceType.iPad-Pro-13-inch-M5-12GB:ipad-13"; do
  IFS=: read -r name type label <<< "$pair"
  id=$(device "$name" "$type")
  xcrun simctl boot "$id" 2>/dev/null || true
  xcrun simctl bootstatus "$id" -b >/dev/null
  xcrun simctl uninstall "$id" dev.oneforall.app 2>/dev/null || true
  xcrun simctl status_bar "$id" override --time 9:41 --dataNetwork wifi --wifiMode active --wifiBars 3 --cellularMode active --cellularBars 4 --batteryState charged --batteryLevel 100
  xcrun simctl privacy "$id" grant photos-add dev.oneforall.app 2>/dev/null || true
  xcodebuild test -project OneForAll.xcodeproj -scheme Shots -destination "id=$id" -derivedDataPath "$work/dd" -resultBundlePath "$work/$label.xcresult" -quiet ARCHS=arm64 ONLY_ACTIVE_ARCH=YES
  xcrun xcresulttool export attachments --path "$work/$label.xcresult" --output-path "$work/$label"
  python3 - "$work/$label" "$out" "$label" <<'PY'
import json, shutil, sys, os
src, out, label = sys.argv[1:]
for test in json.load(open(os.path.join(src, "manifest.json"))):
    for a in test["attachments"]:
        shutil.copy(os.path.join(src, a["exportedFileName"]), os.path.join(out, f"{label}-{a['suggestedHumanReadableName'].split('_')[0]}.png"))
PY
  xcrun simctl status_bar "$id" clear
done
# App Store Connect asks for the 6.3-inch size (1206 x 2622); it has the 6.9-inch shape, so scale.
for f in "$out"/iphone-6.9-*.png; do sips -z 2622 1206 "$f" --out "${f/iphone-6.9-/iphone-6.3-}" >/dev/null; done
ls -1 "$out"
