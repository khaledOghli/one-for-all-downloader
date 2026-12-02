# How SnapDownloader 1.15.43 works, and what we do instead

Static inspection of the macOS DMG and Windows EXE on 2026-12-01. Nothing was
run, and licensing and activation were not examined.

**Clean-room note.** The bundled EULA (clause 5 and the restrictions list)
forbids reverse engineering. This document records behaviour and architecture
only. No code, text, artwork, names or layouts were taken from it. Ask a lawyer
before distributing a competing product if that clause matters where you live.

## What is inside

| | macOS DMG | Windows EXE (NSIS) |
|---|---|---|
| Shell | Electron 8.5.5 / Chrome 80 (2020) | same |
| App code | ~200 kB preload, ~300 kB jQuery UI | same code |
| Site support | yt-dlp, frozen with PyInstaller, renamed | same |
| JavaScript runtime | Deno | Deno |
| Conversion | ffmpeg (GPL build) | ffmpeg |
| Direct files | `easydl`, 5 connections, 2 MB chunks | same |
| Storage | JSON files through `electron-db` | same |
| Mac binaries | Intel only (shell, yt-dlp, ffmpeg, Deno) | n/a |

## How it downloads

1. Runs yt-dlp for metadata, then again for the audio stream, then for the video
   stream, one after the other, without parallel fragments.
2. Passes flags that turn off partial files and continuing, so resume depends on
   suspending the process (`SIGSTOP`, or PsSuspend on Windows). After a restart
   the download starts over.
3. Forces IPv4 and ASCII file names.
4. Skips certificate checks unless the user opts in, and the direct-file agent is
   created with `rejectUnauthorized: false`.
5. On quit, kills helper processes by name.

## How it converts

| Step | Theirs | Here |
|---|---|---|
| Decide what to do | By file extension | By probing the streams |
| Video encode | Software x264, default preset | Graphics chip, falls back to x264 |
| AAC source to M4A | Encoded again | Copied, nothing lost |
| Parts | Whole file first, then cut | Only the part is downloaded |
| Seeking | After the input: decodes from zero | Before the input: jumps there |
| GIF | Default palette | Palette from its own colours |
| Afterwards | Trusts the exit code | Probes the result, tries another way if wrong |

Measured on an M1 Max with the same files and the same native ffmpeg for both
strategies. Their Intel build under Rosetta was not timed.

| Task | Theirs | Ours |
|---|---|---|
| 10 min MP4 to M4A | 9.83 s | 0.11 s |
| 5 s GIF at minute 9 | 2.74 s | 0.45 s (a different dither has been used since) |
| 60 s 1080p VP9 to H.264 | 16.23 s (SSIM 0.986) | 4.22 s (SSIM 0.983) |

## Features and settings

All of theirs, and where ours differs:

| Theirs | Here |
|---|---|
| Helpers inside the installer | same, plus yt-dlp updates itself |
| Built-in browser with sign-in | sign-in window; the address is always shown |
| Trimmer with preview | same, plus named parts |
| Pick chapters, number them, own folder | same |
| Own tags (7 fields) | same 7, for audio and video |
| Links from a text file | same, also by dropping the file |
| Format per playlist item | same |
| Resolution in the name, folder per format, numbering | same |
| Sounds, notifications, keep awake, clear finished, reset | same |
| GIF size, speed, loop | same, with its own palette |
| HTTP, HTTPS and SOCKS proxy | HTTP, HTTPS and SOCKS5 |
| Option to skip certificate checks | left out on purpose |
| App updates itself | not yet: needs a place to publish releases |
| SOCKS4 proxy | not supported |
| n/a | spoken language, loudness, size limit, sponsor cutting, quality ladder, saves any file, web app, command line |

Licensing was not examined. DRM is not touched by either app.
