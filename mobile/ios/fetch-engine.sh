#!/bin/sh
# Gets what the iPhone app carries: Python for iOS and the download engine.
# Every file is checked against a pinned SHA-256. Nothing runs that does not match.
set -eu
cd "$(dirname "$0")"
work=$(mktemp -d)
get() { # address, sha256, name
  curl -fsSL -o "$work/$3" "$1"
  echo "$2  $work/$3" | shasum -a 256 -c - >/dev/null || { echo "$3 does not match its checksum" >&2; exit 1; }
}
get https://github.com/beeware/Python-Apple-support/releases/download/3.14-b14/Python-3.14-iOS-support.b14.tar.gz 703ff822529f46edcbcd8b88096b2544f6990f3109ad38b4b4b61bb489a7c1ee python.tgz
mkdir -p "$work/python" Engine/app_packages
tar -xzf "$work/python.tgz" -C "$work/python"
rsync -a --exclude python3.14/test --exclude idlelib --exclude tkinter --exclude turtledemo --exclude ensurepip --exclude pydoc_data "$work/python/Python.xcframework" Engine/
cat > "$work/packages.txt" <<'P'
yt-dlp==2026.11.23 --hash=sha256:e9188e0c559905f7ee05acc1ba0b6fb3f310e7565bf6dea5f62b5300e0775e35
yt-dlp-ejs==0.8.0 --hash=sha256:79300e5fca7f937a1eeede11f0456862c1b41107ce1d726871e0207424f4bdb4
certifi==2026.11.20 --hash=sha256:7422df25243767b9877031a2248cb14d09ddac9beee846f4cef3d5c9191d488f
P
python3 -m pip install --quiet --no-deps --no-compile --only-binary :all: --require-hashes --target Engine/app_packages --upgrade -r "$work/packages.txt"
echo "Ready. Open OneForAll.xcodeproj."
