#!/bin/bash
# Records the store screenshot test (Shots/StoreShots.swift) as screen video on the two
# store simulators. preview.sh then cuts the recordings into App Store app previews.
#   ./record.sh            -> previews/raw-iphone.mov, previews/raw-ipad.mov
set -euo pipefail
cd "$(dirname "$0")"
out="$PWD/previews"; work="${TMPDIR:-/tmp}/ofa-record"
rm -rf "$work"; mkdir -p "$out" "$work"
id_of() { xcrun simctl list devices -j | python3 -c "import json,sys; print(next(d['udid'] for ds in json.load(sys.stdin)['devices'].values() for d in ds if d['name']=='$1' and d['isAvailable']))"; }
for pair in "OFA Store iPhone:iphone" "OFA Store iPad:ipad"; do
  IFS=: read -r name label <<< "$pair"
  id=$(id_of "$name")   # made by shots.sh
  xcrun simctl boot "$id" 2>/dev/null || true
  xcrun simctl bootstatus "$id" -b >/dev/null
  xcrun simctl uninstall "$id" dev.oneforall.app 2>/dev/null || true
  xcrun simctl status_bar "$id" override --time 9:41 --dataNetwork wifi --wifiMode active --wifiBars 3 --cellularMode active --cellularBars 4 --batteryState charged --batteryLevel 100
  args=(-project OneForAll.xcodeproj -scheme Shots -destination "id=$id" -derivedDataPath "$work/dd" ARCHS=arm64 ONLY_ACTIVE_ARCH=YES -quiet)
  xcodebuild build-for-testing "${args[@]}"
  xcrun simctl privacy "$id" grant photos-add dev.oneforall.app 2>/dev/null || true
  xcrun simctl io "$id" recordVideo --codec h264 --force "$out/raw-$label.mov" & rec=$!
  sleep 2
  date +%s > "$out/raw-$label.start"
  xcodebuild test-without-building "${args[@]}" -resultBundlePath "$work/$label.xcresult" || true
  kill -INT $rec; wait $rec || true
  xcrun simctl status_bar "$id" clear
done
ls -la "$out"
