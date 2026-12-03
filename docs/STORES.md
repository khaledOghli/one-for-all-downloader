# App stores and publishing

What Apple, Google and the other places ask for, what is already done, and what only the
owner can do. Written in December 2026; the consoles change their forms often, so check
each item there before submitting.

## The problem first: store rules about downloading

Both big stores reject apps whose purpose is saving video from sites that do not allow it:

- **Apple, App Review Guidelines 5.2.3:** apps should not facilitate illegal file sharing or
  include the ability to save or download media from third-party sources (for example
  YouTube, SoundCloud, Vimeo) without explicit authorization from those sources.
- **Google Play, Intellectual Property policy and the YouTube Terms of Service:** apps that let
  people download YouTube videos, or other content without permission, are removed.

One for All is built around exactly that, so a store submission is very likely to be rejected,
whatever its quality. A version that only saves plain files (documents, archives, pictures)
from links could pass, but it would no longer be this app. The plan that works:

- **Website first:** `site/` is a ready landing page with a download for each system, the
  privacy policy, terms of use and help. It is the home page and the support page the stores
  would ask for anyway.
- **Android:** the APK from the website. F-Droid lists apps of this kind (see below).
- **iPhone:** only in the EU, through an alternative marketplace; elsewhere no public way.
- **Mac, Windows, Linux:** no store needed. Signing (below) removes the warnings.

## Pages the stores ask for: ready

| Asked for | Where |
|---|---|
| Privacy policy URL | `site/privacy.html`, made from `docs/PRIVACY.md` (the apps show the same text) |
| Terms of use / EULA | `site/terms.html`, made from `docs/TERMS.md` |
| Support URL | `site/support.html`, made from `docs/SUPPORT.md` |
| Marketing / website URL | `site/index.html` |
| Support email | **missing:** put it in `site/downloads.js` (`contact`), then run `python3 site/make.py` |

**Live at https://one-for-all-app.vercel.app** (Vercel project `one-for-all-app`, free plan,
no own domain). Vercel is connected to this GitHub repository and builds the `site` folder:
every push to `main` updates the website by itself.

Installers live in the GitHub release, under fixed names, and the site links to
`releases/latest/download/<name>`, so a new release needs no change to the site:

- Built by `.github/workflows/release.yml` when a tag such as `v0.2.0` is pushed (or by hand:
  `gh workflow run Build -f tag=v0.2.0`): `OneForAll-Mac-AppleChip.dmg`,
  `OneForAll-Mac-Intel.dmg`, `OneForAll-Windows-setup.exe`, `OneForAll-Linux.deb`,
  `OneForAll-Linux.AppImage`. The AppImage leaves out the helpers (its packer cannot handle
  yt-dlp's own libraries); the app downloads them on first start. To rebuild one system:
  `gh workflow run Build -f tag=v0.1.0 -f only=Linux`.
- Uploaded by hand (`gh release upload`): `OneForAll-Android.apk`,
  `OneForAll-Android-older.apk`, `OneForAll-browser-extension.zip`.

The free plan includes 100 GB of traffic a month for the pages; the installers come from
GitHub, which does not count against it.

Any other static host works too (GitHub Pages, Netlify, Cloudflare Pages). The installers
are too large for GitHub Pages (100 MB per file): keep them in the GitHub release.

## Google Play: checklist

Account
- [ ] Google Play developer account: 25 US dollars once, with identity verification (an
      organisation also needs a D-U-N-S number).
- [ ] Personal accounts made after November 2023: a closed test with at least 12 testers who
      stay opted in for 14 days in a row, before production can be requested.

The app
- [x] Android App Bundle: `./gradlew :app:bundleRelease`.
- [x] Target SDK 36 (Play asks for 35 from August 2025, 36 from August 2026).
- [ ] Upload key: make one and put it in `signingConfigs`; the release is now signed with the
      debug key. Turn on Play App Signing.
- [~] 16 KB memory pages (asked since November 2025): every library in the APK is aligned,
      except five WebP libraries inside the ffmpeg package of youtubedl-android 0.18.1. On
      16 KB phones ffmpeg then cannot start; the app joins H.264 and AAC itself and makes MP3s
      with LAME, but 4K (VP9/AV1) and "make smaller" need ffmpeg. Fix: rebuild libwebp 1.6.0
      with `-Wl,-z,max-page-size=16384` and put the five files into `libffmpeg.zip.so`.

Store listing
- [ ] App name (30 characters), short description (80), full description (4,000): drafts below.
- [ ] Icon 512 × 512 PNG: export `docs/app-icon.svg`.
- [ ] Feature graphic 1024 × 500.
- [ ] 2 to 8 phone screenshots; 7- and 10-inch tablet screenshots to be shown to tablets.
- [ ] Category: Tools. Contact email (required), website, privacy policy URL.

App content (Policy, App content in the Play Console)
- [ ] Privacy policy: the URL above.
- [ ] Ads: contains no ads.
- [ ] App access: everything works without signing in.
- [ ] Content rating: fill in the questionnaire (Utility / Tools category).
- [ ] Target audience: 18 and over, so the Families policy does not apply.
- [ ] Data safety: no data collected, no data shared. Reason: nothing reaches the developer;
      links go only to the site the person chose, at their request; engine updates contain
      nothing about the person. Data in transit is encrypted (HTTPS). No account to delete.
- [ ] Foreground service: `dataSync`, "downloads and conversions the person starts, shown in a
      notification"; Play asks for a short video of it.
- [x] Photos and videos permissions: none asked for; saving goes through MediaStore, so no
      declaration is needed.
- [ ] Notifications, boot completed, wake lock: no declaration, but keep them in the listing
      text ("tells you when a download is finished", "starts planned downloads").

## Apple App Store: where it stands (3 December 2026, in review)

App Store Connect: **One for All: Downloader** (Apple ID 6842326514, bundle `dev.oneforall.app`,
SKU `oneforall-ios`), version 1.0. Decided: the full app with honest text; not offered in
the EU (no trader declaration) or China mainland (needs government filings).

Done
- [x] Developer Program (team 63Q2PQM6WV, individual, renews October 2027).
- [x] App record, name, subtitle "Save video, music & any file", category Utilities and
      Productivity.
- [x] Promotional text, description, keywords, support and marketing URLs, copyright.
- [x] App Review notes with free test links, no sign-in, contact from the developer account.
- [x] Price free; 147 countries (all but the 27 EU countries and China mainland).
- [x] The app runs only code it shipped with: the daily engine update is gone from the
      iPhone app (Guideline 2.5.2). Its engine is updated with each App Store version.
- [x] Privacy manifests, `ITSAppUsesNonExemptEncryption` false, usage texts.
- [x] Screenshots: `mobile/ios/shots.sh` makes them in the real app (6.9-inch iPhone and
      13-inch iPad, plus 6.3-inch copies, the size App Store Connect requires), with
      Blender's open movies and free files only. Five per device are uploaded.
- [x] Product page header (5244 x 2950): drawn from `mobile/ios/store-header.svg`.
- [x] App previews (22 s, real app, silent stereo track): `mobile/ios/record.sh` records the
      screenshot test on both simulators, `mobile/ios/preview.sh` cuts them to 886 x 1920
      (iPhone) and 1200 x 1600 (iPad).
- [x] Build 202612030736 uploaded with `TEAM=<team id> mobile/ios/upload.sh` and picked
      on the version page. iPad needs all four orientations or the upload is refused.
- [x] App Privacy: Privacy Policy URL `https://one-for-all-app.vercel.app/privacy`.

- [x] Content Rights: has the necessary rights to its third-party content.
- [x] Age rating: 16+ (Brazil and Korea show their own equivalents), from Unrestricted
      Web Access; everything else none.
- [x] App Privacy published: Data Not Collected.
- [x] Submitted to App Review on 3 December 2026. Build 202612030736 came back as Invalid
      Binary (ITMS-91061: no privacy manifest in `_ssl` and `_hashlib`, which contain OpenSSL);
      fixed with `mobile/ios/OpenSSL.xcprivacy`, build 202612030835 resubmitted. Released
      automatically when approved. Apple says a review takes up to 48 hours.

Note: a failed save on App Information ("English (U.S.) could not be deleted") cleared the
categories once; after any error there, reload the page and check Category is still
Utilities / Productivity.

Risk: Guideline 5.2.3 (saving media from third-party sources without authorization). If
Apple refuses, the reply names the guideline; answer in App Review, or make a version for
the store that saves files only.

Later, before each update
- [ ] Build with the current Xcode and iOS SDK (Apple raises the minimum each spring).
- [ ] New screenshots with `mobile/ios/shots.sh` when the screens change.

## Outside the stores

- **Android, direct APK:** works today; people allow installing once. Google is rolling out
  developer verification for all apps on certified Android phones, sideloaded ones too
  (first in Brazil, Indonesia, Singapore and Thailand, then worldwide). Register in the
  Android Developer Console and add the app's package name and signing key before it
  reaches your users' countries, or installs there will be blocked.
- **F-Droid:** lists downloaders of this kind. It builds from source and needs a free license
  (the Android app is GPL-3.0) and no tracking; prebuilt binaries inside dependencies are
  looked at closely.
- **Mac:** a Developer ID certificate (part of the 99-dollar program) and notarization
  (`xcrun notarytool`) make the installer open without a warning. Without it, people press
  Open Anyway in System Settings, Privacy & Security, once.
- **Windows:** a code signing certificate (or Azure Trusted Signing) stops the SmartScreen
  warning. The Microsoft Store has rules about content rights like the others.
- **iPhone in the EU:** alternative marketplaces such as AltStore PAL; Apple still notarizes
  the app and its alternative terms apply.

## Listing text drafts

Name: **One for All: Downloader**

Short description (80): Save video, music and any file from a link. Free, no account, no ads.

Full description:

> Paste a link and keep the video, the sound or the file. One for All saves from almost any
> site and any web address: videos, music, documents, archives, pictures.
>
> - Choose the quality, or only the sound as MP3 or M4A.
> - Every file is checked on your phone before you open it.
> - Pause a large download and continue later, where it stopped.
> - Start downloads now, tonight or at a time you pick.
> - Share a link from any app straight to One for All.
>
> Free. No account, no ads, no tracking. Nothing you download passes through our servers.
>
> Save only what you have the right to keep.

Keywords (Apple, 100): downloader,save video,mp3,mp4,file downloader,download manager,convert

## What is done in the apps

Both phones:
- Privacy policy inside the app (Settings), the same text as `docs/PRIVACY.md`; a test fails
  if a copy differs. The web and desktop app show it at `#/privacy`.
- No accounts, analytics, ads or tracking code; nothing to declare as collected.
- Each permission is asked for only when needed, with a reason in plain words.
- Delete asks the system's own question before removing anything from Photos or the gallery.
- A launch screen in the brand colours.

Android:
- Target SDK 36, edge-to-edge, Android's splash screen API.
- Downloads run as a `dataSync` foreground service with a visible notification, started only by
  the person.
- `bundleRelease` makes the app bundle Play wants; each phone downloads only its own part
  (about 65 MB for arm64).
