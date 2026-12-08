# One for All

Save video, audio, pictures and files from almost any website, and convert them.
One Rust engine as a desktop app, a web app and a command line, and phone apps that
work on their own.

## What it does

- **Any link.** About 1,900 sites, plus whatever a page plays, plus plain files. Paste
  one or a hundred, drop a list, press the bookmark or the [browser extension](docs/EXTENSION.md),
  press a key combination in any app, or let it collect every link you copy.
- **Your time.** Now, tonight, at a date, one a day, or only at certain hours (or slowly
  at the others). Queue order, pause all, quit, sleep or shut down when done. Stays in the
  menu bar with its window closed.
- **Playlists and channels.** Pick 1-10, 15, 20-, the newest first, without what you
  have. One file with chapters at the end, or a playlist file. Follow a channel with
  filters for words and length.
- **37 converting tools.** Smaller, for a chat, MP3, ringtone, audiobook, cut, split,
  join, take out silence, black bars or the voice, clean speech, reels with blurred
  edges, slow motion, backwards, boomerang, GIF, pictures, overview page, slide show,
  PDF, subtitles as text. Folders that convert whatever lands in them.
- **Compress that measures.** Each video gets the compression it can take: a few
  moments from across it are encoded and scored with VMAF, the measure streaming
  services use, until the level you chose is just met. To fit a size, it tries the
  likely resolutions and keeps the one that looks best at that size, then lands on
  the size in two passes. H.265 by default, AV1 or H.264 if you like, or the
  graphics chip for speed. It refuses rather than making a "smaller" file larger.
- **Your phone.** Android and iPhone apps that do it on their own, from the Share menu.

## Run it

People who install the desktop app need nothing else: yt-dlp, ffmpeg, Deno and
gallery-dl come with it. The web app and command line fetch them on first use.
Every file is checked against a pinned SHA-256 (`crates/core/tools.json`), and
yt-dlp keeps itself current. See [THIRD-PARTY.md](THIRD-PARTY.md) for licenses.

```bash
cd ui && npm install && npm run build
```

Web app on this computer (http://localhost:4870):

```bash
cargo run --release -p ofa-server -- serve --open
```

Desktop installer, with everything inside (`CI=true` skips the Finder window
layout, which needs permission to control Finder):

```bash
cd ui && CI=true npm run app
```

Command line:

```bash
ofa get https://example.com/video            # best quality, plays everywhere
ofa get -q 1080 -o ~/Movies <link> <link>
ofa get --audio mp3 <link>
ofa get --page <link>                        # everything on the page
ofa get --items 1-5,9,-2 --join -a mp3 <playlist>   # some of it, one file with chapters
ofa get --text <link>                        # what is said, as text
ofa get --at 01:30 - < links.txt             # tonight, links from a file
ofa convert --to pdf *.jpg                   # also mp4, gif, webp, m4b, txt …
ofa convert --compress talk.mov               # smaller, measured to look the same
ofa convert --compress strong --max-mb 25 a.mp4   # also light, smallest; --av1, --fast
ofa get --compress --max-mb 16 <link>        # download, then fit a chat
ofa convert --small --split 10 talk.mov      # plain H.265, ten-minute parts
ofa convert *.webm
ofa info <link>
ofa tools --install
```

## Phone apps

Both download on the phone itself. No computer, server or account. In any app or
browser: Share, One for All, choose a quality.

Android 7 and newer (needs JDK 17 and the Android SDK):

```bash
cd mobile/android && ./gradlew :app:assembleRelease
```

iPhone, iOS 17 and newer (needs Xcode). Open the project, choose your own team under
Signing for both targets, and run it on your iPhone. If `dev.oneforall.app` is taken,
change it in `generate.py` together with the App Group and run `python3 generate.py`.

```bash
cd mobile/ios && ./fetch-engine.sh && open OneForAll.xcodeproj
```

The Android app is GPL-3.0, because it contains youtubedl-android. The rest is MIT.

## From a phone's browser

In the same network as the desktop app: Settings, Phone in the desktop app, or

```bash
cargo run --release -p ofa-server -- serve --phone
```

Public web server: `docker compose up`, behind a reverse proxy with HTTPS that sets
`X-Forwarded-For`. Read the security notes in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)
first. Operating a public downloader has legal consequences in many countries.

## Develop

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cd ui && npm run check && npm test
```

Website with downloads, privacy policy, terms and help: `site/` (`python3 site/make.py`
after changing `docs/PRIVACY.md`, `TERMS.md` or `SUPPORT.md`). Stores: [docs/STORES.md](docs/STORES.md).

[How it works](docs/ARCHITECTURE.md), [what was tested](docs/TESTS.md),
[what we learned from SnapDownloader](docs/ANALYSIS.md).

Free: MIT license, no account, no ads, no tracking, no limits.

A new version of every app, on the website: `./release.sh 1.1.0` (`--try` to only build it).
The apps see it within a day. How it works: [docs/STORES.md](docs/STORES.md).

Save only what you have the right to keep.
