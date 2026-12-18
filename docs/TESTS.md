# What was tested

2026-12-01, macOS 27.2, M1 Max. Everything below ran with the programs that ship
in the installer (yt-dlp 2026.11.23, ffmpeg 9.1, Deno 2.9.8, gallery-dl
2026.12.01) and with `/opt/homebrew` and `/usr/local` blocked, so nothing on the
developer's machine could help.

## Automatic

`cargo test --workspace` and `npm test`: 113 Rust tests (unit, engine against a
hostile local server, conversion with real ffmpeg, API security, file safety) and 9 for the
UI. Android: 31 unit tests. iPhone: 78 tests.

## Formats and features: 40 of 40

144p, 360p, 720p, 1080p, 4K; MP4, MKV, MOV, WebM, AVI, original; MP3, M4A, AAC,
Opus, FLAC, ALAC, WAV, AIFF, WMA, original; bit rate; GIF in two sizes; named
parts; chapters; own tags in MP4, MP3 and FLAC; subtitles inside and beside;
covers inside and beside; loudness; size limit; file name; folders; resolution in
the name; sponsor cutting. Every file was probed.

## Every site with a public test link

yt-dlp lists public test videos for its sites. 987 could be used (no adult, skipped
or playlist-only ones). Many are years old. Each was asked through the whole engine.

- 525 of 987 answered. The first pass, before the universal reader, had 465.
- Of the first pass's failures most were not ours: pages deleted, sites closed,
  sign-in or country limits. 186 looked like readers that no longer match their site.
- 160 of the answering sites with short videos were then really downloaded: 149
  saved. 141 of those hold formats Apple plays; all 141 were decoded to the end. No
  bad file. 155 more were queued; that run was cut short.

## Ways a video is found

| Way | Proved with |
|---|---|
| Plain file | native engine, SHA-256 |
| The site's own reader | the sites above |
| Universal reader, when the site's own is broken | Snapchat, Mx3, South Park and others |
| Public embed player | Vimeo without sign-in, up to 4K |
| Picture posts (gallery-dl), page reader | earlier site runs |
| Plain file when the reader refuses it | Snapchat's odd file type |
| What a page plays in the app's window | Tumblr, Reddit, TED, and a page with the player in another site's frame, a script-built address, no file type and a referer check |
| Sign-in window | a members-only test site |
| Live streams: stop and save | YouTube live, a local one |

The window watcher ran in the real app on the hard page, and in macOS's WebKit with
the shipped script on Tumblr, Reddit, TED and Snapchat.

## Installing

- The app from the DMG starts and downloads with nothing else installed.
- Without the bundled programs it fetched them from the real servers by itself; a
  link pasted meanwhile waited and then worked.
- An out-of-date yt-dlp replaced itself.
- Killed in mid-download and started again: continued where it was.

## In the real window

Sign-in window against a local members-only site: refused before, signed in,
"Download this page", saved, kept over a restart, forgotten on request.

## Phone, web and edits

- Edits (turn, mirror, four shapes, speed 0.25 to 4, volume, mute, drawn-in subtitles)
  and joining files of different size, codec and sound: automatic tests.
- Through the phone doorway, over loopback: strangers and wrong keys refused; paired;
  two files sent, joined, fetched back and decoded by Apple's player; download with
  edits; download with drawn-in subtitles; follow, look, pause, unfollow. Nothing sent
  stays behind.
- A paired phone cannot read or write this computer's files, change settings or use a
  host name. Files sent to the converter that name other files are refused.
- The QR code was decoded by machine to the right address.
- Installable, opens offline, API never cached: checked in Chrome.
- All screens at 375 px: no sideways scrolling.

A real phone was not used: the test Mac's firewall waits for its owner to press Allow.
The desktop Phone and Following screens were not looked at (screen locked).

## Compress, Linux, Windows (2 December 2026)

Two real one-minute 1080p60 clips from YouTube (nature, animation). Quality is VMAF over
the whole result against the clip, not the samples the app measured; every file except
AV1 decoded completely in Apple's player (this Mac has no AV1 decoder).

| Nature clip, 33.6 MB | Size | Quality |
|---|---|---|
| Old "Half the size" (fixed setting) | 19.9 MB | 92.9 |
| Light / Balanced / Strong / Smallest | 31.1 / 20.5 / 11.8 / 7.3 MB | 95.3 / 93.3 / 88.9 / 84.7 |
| Balanced in AV1 / in H.264 | 11.2 / 29.3 MB | 92.7 / 93.6 |
| Fit 8 MB / 3 MB | 8.0 MB at 1080p / 2.9 MB at 720p | 82.8 / 61.3 |

- On the animation the old fixed setting fell to 90.0; Balanced kept 93.8 at 24% smaller.
- Samples predicted the whole within half a point (93.1 measured, 92.8 whole).
- Light declined the animation: 95 needs nearly its own size. The graphics chip needs
  about twice the bitrate of x265, so it declined both website clips, and took a
  phone-like 98.6 MB recording to 22.7 MB at 93.4.
- A download that cannot be made smaller is saved as it came, not larger.
- Linux, in Docker with Rust 1.94 and Debian's ffmpeg 7.1 (no VMAF, so SSIM): every test
  passes and the linter is clean for all crates, the desktop app included. This found a
  slide show that failed on ffmpeg 7.1 (fixed), and that the stated minimum Rust was 1.91
  where the libraries need 1.94 (corrected). The server image runs locked down as in
  `compose.yaml` and downloaded and compressed a real video.
- Windows: the linter is clean for all crates (GNU target; nothing was run on Windows).

## Schedules, copied links, tools (2 December 2026)

- 18 automatic tests look at results rather than count them: brightness of frames played
  backwards, loudness after cleaning, pitch, chapters, sizes, PDF offsets.
- All 37 tools pressed in the web interface in WebKit with real files: 37 saved.
- A job waited for its hours and started 100 s later by itself; a planned one waited too;
  "start now" ran at once.
- Live: YouTube as video, MP3, text, overview page and one picture; two of a playlist
  joined into one MP3 with chapters.
- The Mac app itself: a YouTube link copied with nothing else pressed was saved; a
  password-reset link was ignored; `oneforall://` links arrived, one into the local
  network was not looked up; the key combination registered; an older list opened.
- Extension in Chromium: found a video and a stream, not the segments; handed over odd
  characters intact; forgot them when the page was left. Not tried in Firefox.
- Interface: WebKit at 1440, 1360, 390 and 375 wide, light and dark; no sideways
  scrolling, no page errors; axe found nothing on five screens in both themes.

Not seen: menu bar and countdown dialog (the screen was locked), sleep and shut down
(never run), opening at login.

## Phone apps, on their own

With no One for All server running anywhere.

- Android 15 and 17 emulators: One for All in the share menu; YouTube 1080p, 720p and
  sound, Bluesky, Instagram, Pinterest, SoundCloud, TikTok, X and Facebook saved and
  decoded.
- iPhone simulator, iOS 27: Safari, Share, One for All, quality, the app opens by
  itself, downloads, and the file is in the app's folder, in Photos and in the chosen
  folder. A download cut off by a crash went on by itself at the next start.
- Engine inside the iPhone app: YouTube 1080p, a ten-minute 720p film (38,074 frames),
  Vimeo, X, Bandcamp, Bilibili, Dailymotion, Facebook, Flickr, Imgur, Instagram,
  LinkedIn, Pinterest, SoundCloud, Streamable, TikTok, Bluesky, PeerTube and an HLS test
  stream (38,077 frames) decoded to the end. A stream remuxed on the Mac by the same
  code was compared picture by picture with ffmpeg: identical.
- A Twitch clip was saved and decodes on the Mac but not in the simulator. One of two
  Vimeo links asks for an account.
- The release build for a real iPhone compiles, unsigned.

- Second round (2 December 2026), Android 15 and Android 17 with 16 KB pages: MP3 by
  share on the final APK on both; Vimeo on 17 with sound; planned, killed, rebooted;
  Wi-Fi wait, ranges, skip, all converting recipes (15), sound and M4A and MP3 (17).
  iPhone simulator: 47 tests with decoded results, MP3, schedule from the share menu,
  Shortcuts, Paste row, converting from Photos and Files.
- Not run: 32-bit Android and versions below 15, Android's deep sleep, iOS background
  processing, Siri, Action button, mobile data.

No real phone was used, and neither app was in a store. `fetch-engine.sh` was run in
an empty folder and gave the same engine.

## Pause, lost connection and going on (2 December 2026)

How it works on all three: what arrives is written to a part file in a work folder that
is kept (not in a cache the system may empty), together with the id of the stream being
saved (`.format`). Going on asks for that same stream first, so a site that ranks its
streams differently the next time still continues the part instead of starting over. The
work folder is removed after a success or Stop, and a failed download keeps it two weeks
for Try again. Waiting with no network at all counts as no try; with a network that keeps
failing it tries eight more times over about an hour (desktop) or seven (phones).

Big Buck Bunny on YouTube, real network:

| Where | What happened | Kept, then went on from | Result |
| --- | --- | --- | --- |
| Android 15 emulator, 480p (38 MB) | network off at 87 %, then app killed | 28 MB, "No connection. 28 MB kept." | went on by itself when the network came back: MP4 · 480p · 39 MB |
| Android 15, 1080p | app killed at 36 % while offline | engine log "Resuming download at byte 92923290" | |
| same download | network off at 64 % while running | stopped within 6 s, "174 MB kept"; then "Resuming download at byte 174467933" | MP4 · 1080p · 268 MB |
| Android 17 (16 KB pages, no ffmpeg), 720p | Pause at about 40 % | "Paused at 46 %. 72 MB kept."; "Resuming download at byte 71660116" | MP4 · 720p · 161 MB |
| iPhone 17e simulator, 1080p | network off mid-download | "No connection. 243.1 MB kept." | went on from 243 MB: MP4 · 1080p · 267.8 MB |
| iPhone simulator | app killed at 49.5 MB | went on by itself after opening | finished |
| iPhone simulator | Pause at 95 % | "Paused at 95 %. 172 MB kept." | MP4 · 800p · 192.7 MB |
| iPhone engine, alone | killed at 31.4 MB, then asked for another height | still continued stream 298 from 31.4 MB (pinned) | finished, 94 MB stream |
| Desktop server, 720p, 4 MB/s limit | Pause at 65 MB | `….f298.mp4.part` 65,370,965 bytes, `.format` = `298+258`; went on from 66 MB | 182 MB, H.264 + AAC, 10:34, decodes without errors; work folder empty |

Found and fixed while testing: on the Android emulator, turning the network off sent no
"lost" message, so the engine kept retrying offline for minutes. While something downloads,
the app now also checks the connection every 3 seconds and stops after two misses.

Not tested: a real phone moving between Wi-Fi and mobile data, and a site whose stream
links expire during a pause of many hours (the link is then asked for again, and the part
is used if the site still offers the same stream).

## Any file, and whether it is safe (2 December 2026)

The rules are in [SAFETY.md](SAFETY.md). Every app checks a file after it arrived and before
it is kept; a dangerous one waits in the work folder until "Save anyway", which does not
download it again.

Desktop engine, crafted files from a local server:

| File | Result |
| --- | --- |
| report.pdf | saved, "Looks safe", macOS quarantine mark set |
| photo.jpg (really a Windows program) | not saved: "It is named .jpg but is really a windows program." |
| invoice.pdf.exe | not saved: "It pretends to be a .pdf but is a .exe program." |
| evil.zip (`../../.zshrc` inside) | not saved: "It tries to put a file outside its folder" |
| game.zip (setup.exe inside) | saved, "Be careful": holds programs (setup.exe) |
| fake.zip (a sign-in page) | failed: the site sent a web page instead of the file |
| photo.jpg, then Save anyway | saved from the work folder, no second download, quarantine mark set |
| a ZIP or PDF sent to Convert | refused: "That file is not video or audio this app can read" |

Linux, in a container with ClamAV and its current virus list: the scanner found the EICAR
test file (`OFA_EXPECT_SCANNER=1`). macOS has no scanner an app can call; a Mac with ClamAV
from Homebrew uses it too, and the quarantine mark makes XProtect look when it is opened.
Android and iPhone have no virus scanner an app can call: the rules above are what they do.

Android, real sites: a PDF ("Looks safe"), the 7-Zip installer from GitHub ("Be careful:
program"), F-Droid's APK ("Be careful"), an EICAR zip ("holds programs (eicar.com)").

100 MB file on the Android 17 emulator (16 KB pages): Pause at 75 % ("79 MB kept"), network
off ("No connection. 79 MB kept."), app killed and opened again (went on from 75 %), then
the server answered 429 Too Many Requests. It now waits and tries again by itself for a busy
site (429 or 503, as the site's Retry-After asks); before, that ended the download. Try
again went on from 85 %. The saved file's SHA-256 equals the one downloaded on the Mac
(`29c1b583…`).

Found and fixed: a second link shared while the sheet was still open showed the first link
again (Android now hands the open sheet the new link); saved ZIP and APK files showed a
video sign (now their type); a file named .bin or .dat was called a program by its name
alone (now its contents decide); on tablets and iPads the list now keeps a readable width.

## Folder chooser

Desktop: system dialog. Web: folders listed in the page, looked at on desktop and phone
sizes; refused for phones and on public servers (automatic tests).

## Public server

An endless stream is stopped at the size limit with nothing left running. Five
spellings of private addresses reached this machine 0 times.

## Cannot be saved

Encrypted services (Netflix, Disney+, Prime Video, Spotify and other DRM), deleted or
private videos, and what is not shown in your country. Nothing here breaks DRM,
CAPTCHAs or access limits.

## Not tested

Windows and Linux builds, the Intel Mac build on a real Intel Mac (it is notarized and its
helpers run under Rosetta), Docker, sign-in on real sites,
browser cookies, proxies, file drop, notifications and sounds.

## Rows and words (2 December 2026)

- Desktop: a PDF link that its site refuses (w3.org answers HTTP 403 to the desktop app) used
  to come back after 15 seconds as a "video" with video options. It now says at once that the
  server refused the file. A PDF that its site gives out shows "PDF document · 103 kB" and a
  PDF badge, downloads, and offers no conversion.
- Desktop setup card and progress no longer name the programs inside; "WhatsApp" and the
  search-site names are gone from the text.
- iPhone (simulator) and Android (emulator, Android 15): file rows show a type badge, "Archive ·
  11 MB" / "Program · 1.3 MB", and a one-line verdict ("Be careful ›") that opens the reasons.

## Feature run (2 December 2026, evening)

All automatic tests: 113 Rust, 9 UI, extension, 32 Android, 79 iPhone; clippy and rustfmt clean.

Real links through the command line, each result decoded to the end by ffmpeg:

- Saved: YouTube (best and 360p), Vimeo, X, Instagram reel, Twitch clip, Bluesky,
  Framatube, TED; MP3, M4A, FLAC; a playlist's first two joined into one MP3 with
  chapters; what is said as text; download fitted to 2 MB.
- Not saved, not ours: Rutube (video deleted), Facebook (no public video at that link).
- Fixed: on Framatube "360p" gave sound only, because the unlabelled sound-only format
  sorted as the smallest video. A height limit now asks for a real picture first
  (desktop and Android); the same link now gives 360p H.264 with sound.
- Converting: MP3, GIF, MP4, pictures to PDF, compress (measured), H.265 in one-minute
  parts. WebP needs the ffmpeg that ships with the app (checked: it has libwebp).
- Files: F-Droid APK, 7-Zip installer, the EICAR test zip ("Be careful: it holds
  programs"). Pause at 149 MB of a 308 MB file, resume, finish: SHA-256 equal to the
  publisher's.
- Web queue rows name file kinds ("Archive", "Program") like the phones.
- Android 15 emulator, the release APK: shared a link, saved H.264/AAC MP4. The first
  lookup after installing took about 80 s (the engine updates itself once).

Fixed afterwards: some file servers (fsn1-speed.hetzner.com, w3.org) refused or never
answered the desktop and web app, which called itself Chrome without behaving like it. A link
to a file is now asked for as `OneForAll/0.1.0`, as the Android app already did; files found
inside a page still go out as that page's browser. Both servers now answer, and six others
(Blender, F-Droid, 7-Zip, EICAR, GitHub releases, archive.org) still do.

## Installers (3 December 2026)

Built on GitHub by `.github/workflows/release.yml` and attached to release v0.1.0:
Mac Apple chip and Intel (`.dmg`), Windows (`-setup.exe`), Linux (`.deb` and `.AppImage`).
Each build ran the Rust tests first; all passed. Every website download link answers with the
full file (checked by size). The Linux AppImage was looked inside (app, licenses, launcher, no
helpers). None of the Windows or Linux installers has been opened on a real Windows or Linux
computer yet: do that before telling people they work.

The AppImage first failed: linuxdeploy rewrites every library it finds and stopped at
yt-dlp's own `libreadline` (it wants `libtinfo.so.5`, gone from Ubuntu 24.04). It now leaves
the helpers out, and the app downloads them on first start.
