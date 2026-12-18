#!/bin/bash
# The Mac installers, signed with our Developer ID and notarized by Apple, so they open on any
# Mac without a warning:
#
#   crates/desktop/mac.sh OUT              both: OUT/OneForAll-Mac-AppleChip.dmg and -Intel.dmg
#   crates/desktop/mac.sh OUT aarch64      only one of them (aarch64 or x86_64)
#
# release.sh runs it. Needs, on this Mac:
# - the certificate "Developer ID Application: Khaled Oghli (63Q2PQM6WV)" in the keychain,
#   with its private key (a copy is in ~/Documents/OneForAll-signing);
# - the notary password, saved once with
#   xcrun notarytool store-credentials oneforall-notary --apple-id <Apple ID> --team-id 63Q2PQM6WV
set -euo pipefail
cd "$(dirname "$0")/../.."
root=$PWD
out=${1:?Usage: crates/desktop/mac.sh OUT [aarch64|x86_64]}
mkdir -p "$out"; out=$(cd "$out" && pwd)
chips=${2:-"aarch64 x86_64"}
identity=${OFA_MAC_IDENTITY:-"Developer ID Application: Khaled Oghli (63Q2PQM6WV)"}
profile=${OFA_NOTARY_PROFILE:-oneforall-notary}
tools=crates/desktop/tools
say() { printf '\n\033[1m%s\033[0m\n' "$*"; }
fail() { printf '\n\033[31m%s\033[0m\n' "$*"; exit 1; }

security find-identity -v -p codesigning | grep -qF "\"$identity\"" ||
  fail "The certificate \"$identity\" is not in the keychain."
xcrun notarytool history --keychain-profile "$profile" >/dev/null 2>&1 ||
  fail "No notary password saved as \"$profile\": see the top of $0."

sign() { codesign --force --timestamp --options runtime --sign "$identity" "$@"; }

# Every program and library in tools/ gets our signature, the hardened runtime and a timestamp:
# Apple notarizes nothing less. Libraries first, then the programs that load them.
sign_helpers() {
  local f kind
  # yt-dlp's zip holds Python.framework three times over, as copies instead of links, which
  # codesign cannot sign. Nothing loads it: Python itself is _internal/Python next to it.
  [ -f "$tools/yt-dlp/_internal/Python" ] && rm -rf "$tools/yt-dlp/_internal/Python.framework"
  while IFS= read -r -d '' f; do
    kind=$(file -b "$f")
    [[ $kind == *Mach-O* && $kind != *executable* ]] && sign "$f"
  done < <(find "$tools" -type f -print0)
  while IFS= read -r -d '' f; do
    kind=$(file -b "$f")
    [[ $kind == *Mach-O*executable* ]] || continue
    if [ -n "$(codesign -d --entitlements - "$f" 2>/dev/null)" ]; then
      sign --preserve-metadata=entitlements "$f"            # deno: keeps what its makers gave it
    elif [[ $(basename "$f") == yt-dlp || $(basename "$f") == gallery-dl ]]; then
      sign --entitlements crates/desktop/helpers.entitlements "$f"
    else
      sign "$f"
    fi
  done < <(find "$tools" -type f -print0)
}

for chip in $chips; do
  case $chip in aarch64) name=AppleChip ;; x86_64) name=Intel ;; *) fail "Unknown chip $chip" ;; esac
  target=$chip-apple-darwin
  say "Mac ($name): helpers"
  rustup target add "$target" >/dev/null 2>&1 || true
  rm -rf "$tools"
  cargo run -q --release -p ofa-server -- tools --bundle "$tools" --target "macos-$chip"
  sign_helpers

  say "Mac ($name): app and disk image"
  # The helpers are in place already, so the build only makes the page.
  config=$(python3 -c 'import json, sys; print(json.dumps({
      "build": {"beforeBuildCommand": {"script": "npm run build", "cwd": "../../ui"}},
      "bundle": {"macOS": {"signingIdentity": sys.argv[1], "hardenedRuntime": True}}}))' "$identity")
  rm -rf "target/$target/release/bundle"
  (cd ui && CI=true npm run -s app -- --target "$target" --bundles app,dmg --config "$config")
  app=$(ls -d "target/$target/release/bundle/macos/"*.app)
  dmg=$(ls "target/$target/release/bundle/dmg/"*.dmg)
  codesign --verify --deep --strict "$app" || fail "The app's signature does not check out."
  sign "$dmg"

  say "Mac ($name): Apple checks it (a few minutes)"
  result=$(xcrun notarytool submit "$dmg" --keychain-profile "$profile" --wait --output-format json)
  status=$(python3 -c 'import json, sys; print(json.loads(sys.argv[1]).get("status", ""))' "$result")
  if [ "$status" != Accepted ]; then
    id=$(python3 -c 'import json, sys; print(json.loads(sys.argv[1]).get("id", ""))' "$result")
    [ -n "$id" ] && xcrun notarytool log "$id" --keychain-profile "$profile" || true
    fail "Apple did not accept the $name disk image: $status"
  fi
  xcrun stapler staple -q "$dmg"
  spctl --assess --type open --context context:primary-signature "$dmg" ||
    fail "macOS would still warn about the $name disk image."
  cp "$dmg" "$out/OneForAll-Mac-$name.dmg"
  echo "$out/OneForAll-Mac-$name.dmg"
done
