#!/bin/bash
# A new version of every app, in one step:
#
#   ./release.sh 1.1.0            builds, publishes and puts it on the website
#   ./release.sh 1.1.0 --try      builds everything here and stops: nothing is pushed or published
#
# 1. Puts the version in every app (VERSION, desktop, phone apps, extension) and commits it.
# 2. Pushes it with the tag v1.1.0 to a draft release: GitHub builds the Windows and Linux
#    installers into it (.github/workflows/release.yml).
# 3. Meanwhile, on this Mac: the Mac installers, signed and notarized (crates/desktop/mac.sh),
#    the Android APKs, the iPhone IPA and the browser extension.
# 4. When all nine files are in the draft, publishes it. The website's download links follow
#    "latest", so they switch to it at that moment.
# 5. Puts the new version, date and sizes on the website with the AltStore source and latest.json,
#    which the apps read once a day to show "Version 1.1.0 is out". Vercel deploys it on push.
#
# Needs: this Mac (the Developer ID, the Android key and the iPhone build live here), gh signed
# in, Xcode, and Android Studio. Takes about 40 minutes.
set -euo pipefail
cd "$(dirname "$0")"
root=$PWD

version=${1:-}
try=false; [ "${2:-}" = "--try" ] && try=true
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Usage: ./release.sh 1.2.3 [--try]"; exit 1; }
tag="v$version"
now=$(cat VERSION)
say() { printf '\n\033[1m%s\033[0m\n' "$*"; }
fail() { printf '\n\033[31m%s\033[0m\n' "$*"; exit 1; }

say "One for All $now -> $version"
newer=$(python3 -c "import sys; a, b = ([int(x) for x in v.split('.')] for v in sys.argv[1:]); print(int(a > b))" "$version" "$now")
[ "$newer" = 1 ] || fail "$version is not newer than $now."
if ! $try; then
  [ -z "$(git status --porcelain)" ] || fail "Commit or put away the changes first: git status"
  [ "$(git branch --show-current)" = main ] || fail "Release from main."
  git fetch -q origin main
  [ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] || fail "main is not the same as on GitHub: pull or push first."
  git rev-parse -q --verify "refs/tags/$tag" >/dev/null && fail "The tag $tag exists already."
  gh auth status >/dev/null 2>&1 || fail "Sign in to GitHub first: gh auth login"
fi
export JAVA_HOME=${JAVA_HOME:-"/Applications/Android Studio.app/Contents/jbr/Contents/Home"}
export ANDROID_HOME=${ANDROID_HOME:-"$HOME/Library/Android/sdk"}

work="${TMPDIR:-/tmp}/ofa-release-$version"; rm -rf "$work"; mkdir -p "$work/kept"
numbered="VERSION Cargo.toml Cargo.lock crates/desktop/tauri.conf.json extension/manifest.json ui/package.json ui/package-lock.json mobile/ios/OneForAll.xcodeproj/project.pbxproj"
if $try; then
  # A try leaves the files as they were, whatever happens.
  tar -cf "$work/kept/files.tar" $numbered
  trap 'tar -xf "$work/kept/files.tar"' EXIT
fi

say "1. The version in every app"
echo "$version" > VERSION
python3 - "$version" <<'EOF'
import json, re, sys
v = sys.argv[1]
def edit(path, fn):
    with open(path) as f: s = f.read()
    with open(path, "w") as f: f.write(fn(s))
edit("Cargo.toml", lambda s: re.sub(r'(\[workspace\.package\]\nversion = ")[^"]*"', r'\g<1>' + v + '"', s, count=1))
edit("crates/desktop/tauri.conf.json", lambda s: re.sub(r'("version": ")[^"]*"', r'\g<1>' + v + '"', s, count=1))
edit("extension/manifest.json", lambda s: re.sub(r'("version": ")[^"]*"', r'\g<1>' + v + '"', s, count=1))
EOF
(cd ui && npm version "$version" --no-git-tag-version --allow-same-version >/dev/null)
cargo update --workspace --offline -q
python3 mobile/ios/generate.py
$try || { git add $numbered && git commit -q -m "Version $version"; }

if ! $try; then
  say "2. Draft release $tag; GitHub builds the Windows and Linux installers"
  git push -q origin main
  gh release create "$tag" --draft --target "$(git rev-parse HEAD)" --title "One for All $version" --generate-notes >/dev/null
  git tag "$tag" && git push -q origin "$tag"
fi

say "3. Mac, Android, iPhone and the browser extension, here"
crates/desktop/mac.sh "$work"
(cd mobile/android && ./gradlew -q :app:assembleRelease)
apk=mobile/android/app/build/outputs/apk/release
cp "$apk/app-arm64-v8a-release.apk" "$work/OneForAll-Android.apk"
cp "$apk/app-armeabi-v7a-release.apk" "$work/OneForAll-Android-older.apk"
mobile/ios/ipa.sh
cp "${TMPDIR:-/tmp}/ofa-ipa/OneForAll-iPhone.ipa" "$work/"
(cd extension && zip -qrX "$work/OneForAll-browser-extension.zip" manifest.json background.js popup.html popup.css popup.js shared.js icons)
ls -lh "$work"/*.*

if $try; then
  say "Tried: everything builds. The files are in $work; nothing was pushed or published."
  exit 0
fi
gh release upload "$tag" "$work"/*.* --clobber

say "4. Waiting for GitHub's Windows and Linux installers"
run=""
for _ in $(seq 1 30); do
  run=$(gh run list --workflow Build --branch "$tag" --limit 1 --json databaseId -q '.[0].databaseId')
  [ -n "$run" ] && break; sleep 10
done
[ -n "$run" ] || fail "GitHub did not start building $tag. Look at the Actions tab, then run: gh release edit $tag --draft=false"
gh run watch "$run" --exit-status --interval 60 >/dev/null || echo "Some builds failed; checking which files are there."
want="OneForAll-Mac-AppleChip.dmg OneForAll-Mac-Intel.dmg OneForAll-Windows-setup.exe OneForAll-Linux.deb OneForAll-Linux.AppImage OneForAll-Android.apk OneForAll-Android-older.apk OneForAll-iPhone.ipa OneForAll-browser-extension.zip"
have=$(gh release view "$tag" --json assets -q '.assets[].name')
missing=$(for f in $want; do grep -qx "$f" <<<"$have" || echo "$f"; done)
[ -z "$missing" ] || fail "Not published, these are missing from the draft: $missing. Rebuild one system with: gh workflow run Build -f tag=$tag -f only=Linux (a Mac one with crates/desktop/mac.sh); then run: gh release edit $tag --draft=false --latest, and site/release.py $version."
gh release edit "$tag" --draft=false --latest >/dev/null
say "Published: https://github.com/khaledOghli/one-for-all-downloader/releases/tag/$tag"

say "5. The website"
python3 site/release.py "$version"
# Read from where it was built: the permissions come from the app next to it.
python3 mobile/ios/altsource.py "${TMPDIR:-/tmp}/ofa-ipa/OneForAll-iPhone.ipa" "$tag"
git add site
git commit -q -m "Website: version $version"
git push -q origin main
for _ in $(seq 1 30); do
  live=$(curl -fsS "https://one-for-all-app.vercel.app/latest.json?$(date +%s)" | python3 -c "import json,sys; print(json.load(sys.stdin)['version'])" 2>/dev/null || true)
  [ "$live" = "$version" ] && break; sleep 20
done
[ "$live" = "$version" ] || fail "The website does not show $version yet. Look at the deployment on vercel.com."
say "Done: version $version is out. The apps show it within a day."
