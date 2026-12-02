# Programs that come with One for All

They are separate programs, unchanged, started by the app. Exact files and
checksums are in `crates/core/tools.json`.

| Program | Version | License | Source code |
|---|---|---|---|
| [yt-dlp](https://github.com/yt-dlp/yt-dlp) | 2026.11.23 | Unlicense. The packaged build contains GPL-3.0-or-later parts; see `tools/yt-dlp/_internal/THIRD_PARTY_LICENSES.txt` | https://github.com/yt-dlp/yt-dlp/tree/2026.11.23 |
| [FFmpeg](https://ffmpeg.org) | 9.1 | GPL-3.0-or-later | https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz, and the build recipes at https://git.martin-riedl.de/ffmpeg/build-script (macOS, Linux) and https://www.gyan.dev/ffmpeg/builds/ (Windows) |
| [gallery-dl](https://github.com/mikf/gallery-dl) | 2026.12.01 build | GPL-2.0 | https://github.com/mikf/gallery-dl and https://github.com/gdl-org/builds |
| [Deno](https://deno.com) | 2.9.8 | MIT | https://github.com/denoland/deno/tree/v2.9.8 |

The license texts are in the `licenses` folder. If you pass this app on, you
have to keep them with it and be able to provide the source code of the GPL
programs above.

## Inside the Android app

| Part | Version | License | Source code |
|---|---|---|---|
| [youtubedl-android](https://github.com/yausername/youtubedl-android) (library and ffmpeg, with Python, yt-dlp and FFmpeg inside) | 0.18.1 | GPL-3.0 | https://github.com/yausername/youtubedl-android/tree/0.18.1 |
| AndroidX, Compose, Kotlin | see `mobile/android/app/build.gradle.kts` | Apache-2.0 | https://github.com/androidx/androidx |

| [LAME](https://lame.sourceforge.io) | 3.100 | LGPL-2.0-or-later | `mobile/lame`, unchanged but for `config.h` |

The whole Android app is therefore GPL-3.0 (`mobile/android/LICENSE`).

## Inside the iPhone app

Exact files and checksums are in `mobile/ios/fetch-engine.sh`.

| Part | Version | License | Source code |
|---|---|---|---|
| [Python](https://www.python.org), built by [BeeWare](https://github.com/beeware/Python-Apple-support) with OpenSSL, libFFI, XZ, bzip2 and zstd | 3.14-b14 | PSF-2.0 and those of its parts | https://github.com/beeware/Python-Apple-support |
| [yt-dlp](https://github.com/yt-dlp/yt-dlp), the plain Python package | 2026.11.23 | Unlicense | https://github.com/yt-dlp/yt-dlp/tree/2026.11.23 |
| [yt-dlp-ejs](https://github.com/yt-dlp/ejs) | 0.8.0 | Unlicense, with MIT and ISC parts | https://github.com/yt-dlp/ejs |
| [certifi](https://github.com/certifi/python-certifi) | 2026.11.20 | MPL-2.0 | https://github.com/certifi/python-certifi |
| [LAME](https://lame.sourceforge.io), as a framework of its own | 3.100 | LGPL-2.0-or-later | `mobile/lame`, unchanged but for `config.h` |

## Elsewhere

`crates/core/src/sites.txt` is a list of host names taken from yt-dlp (Unlicense).
