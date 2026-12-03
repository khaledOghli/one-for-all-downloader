#!/bin/bash
# Builds the App Store version and sends it to App Store Connect.
#   TEAM=ABCDE12345 ./upload.sh          (your team ID: developer.apple.com/account)
# Signing is automatic: Xcode must be signed in to the Apple account of that team.
set -euo pipefail
cd "$(dirname "$0")"
: "${TEAM:?Set TEAM to your Apple developer team ID}"
work="${TMPDIR:-/tmp}/ofa-upload"; rm -rf "$work"; mkdir -p "$work"
build=$(date -u +%Y%m%d%H%M)   # every upload needs a new build number
xcodebuild archive -project OneForAll.xcodeproj -scheme OneForAll -configuration Release \
  -destination "generic/platform=iOS" -archivePath "$work/OneForAll.xcarchive" \
  -allowProvisioningUpdates DEVELOPMENT_TEAM="$TEAM" CURRENT_PROJECT_VERSION="$build" -quiet
cat > "$work/export.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>method</key><string>app-store-connect</string>
<key>destination</key><string>upload</string>
<key>teamID</key><string>$TEAM</string>
<key>signingStyle</key><string>automatic</string>
<key>uploadSymbols</key><true/>
<key>manageAppVersionAndBuildNumber</key><false/>
</dict></plist>
PLIST
xcodebuild -exportArchive -archivePath "$work/OneForAll.xcarchive" -exportOptionsPlist "$work/export.plist" \
  -exportPath "$work/export" -allowProvisioningUpdates
echo "Uploaded build $build. It shows in App Store Connect, TestFlight, after Apple has processed it (5-30 minutes)."
