#!/bin/bash
# Builds the iPhone app for the website: an unsigned OneForAll-iPhone.ipa. People install it
# with AltStore or SideStore, which sign it with their own Apple Account; no developer
# account of ours is involved. The app is not in the App Store (see docs/STORES.md).
#   ./ipa.sh  ->  $TMPDIR/ofa-ipa/OneForAll-iPhone.ipa, for the GitHub release next to the other installers
set -euo pipefail
cd "$(dirname "$0")"
work="${TMPDIR:-/tmp}/ofa-ipa"; rm -rf "$work"; mkdir -p "$work/Payload"
build=$(date -u +%Y%m%d%H%M)
xcodebuild archive -project OneForAll.xcodeproj -scheme OneForAll -configuration Release \
  -destination "generic/platform=iOS" -archivePath "$work/OneForAll.xcarchive" \
  CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO CODE_SIGN_IDENTITY="" \
  CURRENT_PROJECT_VERSION="$build" -quiet
app="$work/Payload/OneForAll.app"
cp -R "$work/OneForAll.xcarchive/Products/Applications/OneForAll.app" "$work/Payload/"
# Signed for no one, inside out, so the app declares the folder it shares with its share
# button; AltStore and SideStore read that and sign it again for the person's Apple Account.
find "$app" -depth \( -name "*.framework" -o -name "*.dylib" -o -name "*.so" \) -print0 | xargs -0 codesign -f -s - --timestamp=none
codesign -f -s - --timestamp=none --entitlements Share/Share.entitlements "$app/PlugIns/Share.appex"
codesign -f -s - --timestamp=none "$app/PlugIns/Action.appex"
codesign -f -s - --timestamp=none --entitlements App/App.entitlements "$app"
out="$work/OneForAll-iPhone.ipa"
(cd "$work" && zip -qry "$out" Payload)
echo "$out: $(du -h "$out" | cut -f1), build $build"
