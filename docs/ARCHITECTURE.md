# Architecture

```
ui/               Svelte 5 interface, one code base for desktop and web
crates/core       engine: everything about downloading and converting
crates/server     `ofa`: web server (axum, REST + SSE) and command line
crates/desktop    Tauri 2 app
```

The server and the desktop app are thin. A rule about downloads belongs in
`core`, where it is tested once.

## Life of a download

1. **Resolve** (`service::resolve`). Direct file? Otherwise the site's reader in
   yt-dlp, then its universal reader when that one is broken, then the site's public
   embed player, then gallery-dl for picture posts, then our own page reader. In the
   desktop app a page can also be played in a window; `desktop/src/watch.js` notes
   what its players load. When an extractor
   knows the page but failed, only media the page itself offers counts.
2. **Queue** (`service::run`). SQLite-backed; parallel, per-visitor and scheduled
   limits. Interrupted jobs wait as paused after a restart.
3. **Fetch** (`service::fetch`). Plain files go to the native engine
   (`direct`): up to 32 connections, positional writes, resume across restarts,
   and a validator check on every response so two versions of a file are never
   mixed. The rest goes to yt-dlp with up to three ways: as resolved, fresh over
   one plain connection, and as a single ready-made file.
4. **Finish** (`service::finish`, `convert`). Probe, do the least work that gives
   the requested result, add the cover, then verify the output has picture, sound
   and length. A failed check means another attempt, not a broken file.
5. **Deliver.** Names are claimed atomically, so parallel jobs cannot overwrite
   each other.

Network trouble and rate limits retry after 10 s, 1 min and 5 min.

## Time, order and copied links

- `service.rs`: a job waits as `Queued` (sorted by `rank`, then age) or `Scheduled`.
  Outside the hours only `urgent` jobs and conversions start; with a slow speed set,
  everything runs but the limiter and new yt-dlp runs get that speed.
- Jobs added together may share a `Batch`. When the last one is final, `complete` writes
  the `.m3u8` and adds one more job that joins the files.
- `catch.rs`: a copied text counts only if it is a link to a host in `sites.txt` or to a
  media file, and has nothing in it that looks like a sign-in or one-time link. That is
  decided from the text; no request is made for anything else. Lists never start by
  themselves.
- `watched.rs`: a file is taken once its size stopped changing.
- `desktop/background.rs`: menu bar, key combination, clipboard, `oneforall://`. Such an
  address only ever shows a link. Addresses inside the network are filled in, not opened.

## Converting

- `convert.rs` decides the least work. `create.rs` makes what is not a conversion.
- Reversing needs every picture in memory, so it is done in two-second pieces from the
  end, joined without re-encoding. Repeats reuse the same pieces.
- Files that are alike are joined without re-encoding and checked for length; others go
  through filters, at most 40 at a time.
- A newer codec that did not save space is tried again at three fifths of the source.
- Pictures are recognised by their first bytes and read with that one decoder, so a
  playlist called `.png` cannot open other files.
- Noise removal values were measured: 20 dB less hiss, speech unchanged.

## Phone apps

They share no code with the desktop app and need none of it at run time.

- `mobile/android`: Kotlin and Compose. youtubedl-android brings Python, yt-dlp and
  ffmpeg. Its ffmpeg cannot start on phones with 16 KB memory pages; there the app asks
  for H.264 and AAC and joins them with Android's own MediaMuxer.
- `mobile/ios`: SwiftUI with Python inside (`App/Engine`). JavaScriptCore answers
  YouTube's JavaScript challenges. There is no ffmpeg: AVFoundation joins picture and
  sound, and `TransportStream.swift` turns MPEG streams into MP4 without re-encoding.
- MP3 on phones is made by LAME (`mobile/lame`): a JNI library on Android, a framework
  on iOS, fed by the phone's own decoders. Streaming, so length does not matter.
- Planned downloads: on Android an inexact alarm plus a JobScheduler job, restored after
  a reboot; up to ten minutes late, more while the phone sleeps. On iOS a notification at
  the time, and whatever background time iOS grants.
- Converting: ffmpeg on Android, or its own decoders where ffmpeg cannot start;
  AVFoundation on iOS, with the app on screen.
- A share extension on iOS may use too little memory for the engine, so it leaves the
  link in the App Group and opens the app. If iOS does not let it, the link waits there.
  The action "Download with One for All" (Android: "Download now") starts at once in the usual
  quality. On iOS it has no App Group: the link rides in oneforall://now?link=… and is lost if
  iOS does not open the app.
- Files go to the app's folder in Files, to Photos, and to a folder the person chose.
  On Android to Download/One for All or a folder the person chose.
- Once a day the engine is refreshed. On iOS the new yt-dlp is checked against the
  SHA-256 PyPI gives over HTTPS, which protects against damage, not against PyPI itself.

Choosing a folder on the computer: `GET /api/folders` lists folders for the in-app
chooser of the web app. Phones and public servers are refused.

## Security

- Local server: loopback only, checks Host (DNS rebinding), Origin and
  Sec-Fetch-Site, and requires a custom header for changes.
- Public server: private addresses are refused at resolution time, and yt-dlp,
  gallery-dl and ffmpeg go through a filtering proxy, so redirects, manifests and
  DNS tricks cannot reach internal hosts. Each visitor has an isolated queue, with
  limits on rate, size, count and disk. Files expire.
- Arguments are never put through a shell; URLs follow `--`; names are sanitised.
- Phones: off by default. A 256-bit key in the QR code's address fragment is traded for
  an HttpOnly cookie. Only numeric private addresses are answered. Phones cannot name
  files or folders on the computer or change settings. Plain HTTP, so only for trusted
  networks.
- The converter opens real media formats only, so an uploaded playlist cannot make it
  read other files.
- Helper programs are pinned by SHA-256 in `crates/core/tools.json`. Newer yt-dlp and
  gallery-dl must match the checksum their makers publish.
- The sign-in window shows the host in its title. Its pages cannot call the app; they
  can only ask it to look up the address they are on. Cookies and lookups made with
  them are stored readable by this user only.
- Credentials in proxy URLs travel by environment, not in process lists.
- Desktop: strict CSP, no shell or file-system permission for the page. Files that
  could run code are shown in their folder instead of being opened.
- No DRM circumvention, and no CAPTCHA or bot-check bypass.
