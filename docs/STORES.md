# App stores and publishing

What Apple, Google and the other places ask for, what is already done, and what only the
owner can do. Written in December 2026; the consoles change their forms often, so check
each item there before submitting.

## Decided 8 December 2026: not in the stores

Apple rejected iPhone 1.0 (build 202612030835) on 7 December 2026 under Guideline 5.6 (features
"intentionally hidden during the review process"): the app saves from video and social sites,
while the listing, screenshots and review notes showed only free files. Neither store allows that
kind of downloading (see below), and a store version without those sites was not wanted, so the
app left both stores the next day:

- **App Store:** removed from sale (Pricing and Availability, Remove App From Sale): not
  available in any of the 175 countries. The rejected version was not resubmitted. Do not
  resubmit a version that does the same: a second 5.6 rejection puts the developer account at
  risk.
- **Google Play:** unpublished (Test and release, Advanced settings, App availability). The app
  record, the closed test and the "One for All testers" group still exist; Play offers to delete
  the app, which was not done.
- **Kept:** the website downloads (Android APK, desktop) and the browser extension.
- **iPhone instead:** an AltStore source on the website (`site/altstore.json`). People install
  AltStore or SideStore once and get One for All and its updates from there; it is signed with
  their own Apple Account, so our developer account is not involved. `./release.sh` builds
  the .ipa (`mobile/ios/ipa.sh`), puts it into the source (`mobile/ios/altsource.py`) and into
  the GitHub release. This build updates its engine once a day again, like the Android app.
- **Not on the landing page (8 December 2026):** the iPhone card, button and help were taken off
  the website; iPhone visitors are pointed at the computer and Android versions. The source
  stays at `site/altstore.json`, unlisted, so whoever added it keeps getting updates.

The sections below are the record of what was done for the stores.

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

### A new version, for everyone: `./release.sh 1.1.0`

One command on this Mac makes a new version of every app and puts it on the website:

1. Writes the version into `VERSION` (the one number every app uses), the desktop app, the
   extension and the Xcode project; commits it.
2. Makes a draft GitHub release and pushes the tag `v1.1.0`: `.github/workflows/release.yml`
   builds `OneForAll-Mac-AppleChip.dmg`, `OneForAll-Mac-Intel.dmg`,
   `OneForAll-Windows-setup.exe`, `OneForAll-Linux.deb` and `OneForAll-Linux.AppImage` into it.
3. Meanwhile, here: `OneForAll-Android.apk` (64-bit phones), `OneForAll-Android-older.apk`
   (32-bit), `OneForAll-iPhone.ipa` (`mobile/ios/ipa.sh`) and
   `OneForAll-browser-extension.zip`. The APKs keep this Mac's signing key, so updates install
   over the version people have; the version code follows the version (1.2.3 is 10203).
4. Publishes the release once all nine files are in it. The site links to
   `releases/latest/download/<name>`, so every download button switches at that moment.
5. Runs `site/release.py` (version, date and real sizes on the landing page, and
   `site/latest.json`) and `mobile/ios/altsource.py` (the AltStore source), and pushes:
   Vercel deploys, and the script waits until the website shows the new version.

The apps read `latest.json` once a day and show "Version 1.1.0 is out" with a button to the
download page (desktop, Android, iPhone; the Google Play build leaves this to Play). AltStore
also offers the update by itself from the source. `./release.sh 1.1.0 --try` builds everything
here and stops, with nothing pushed or published and every file as it was.

If a computer installer fails on GitHub, the script stops before publishing and says which
file is missing. Rebuild one system with `gh workflow run Build -f tag=v1.1.0 -f only=Linux`,
then `gh release edit v1.1.0 --draft=false --latest` and `python3 site/release.py 1.1.0`.
The AppImage leaves out the helpers (its packer cannot handle yt-dlp's own libraries); the app
downloads them on first start.

The free plan includes 100 GB of traffic a month for the pages; the installers come from
GitHub, which does not count against it.

Any other static host works too (GitHub Pages, Netlify, Cloudflare Pages). The installers
are too large for GitHub Pages (100 MB per file): keep them in the GitHub release.

## Google Play: checklist

Where it stands (3 December 2026): app **One for All: Downloader** created (package
`dev.oneforall.app`, free, app ID 4974367814372759643, category Tools); default store listing
saved with all text and graphics; "Closed testing - Alpha" has draft release 1.0 (1) with the
bundle (version code 1, signed with the upload key, `PLAY = true`) and 178 countries. App content
done: privacy policy, ads (none), app access (no sign-in), target audience (18+), data safety
(nothing collected or shared), advertising ID (not used), government, financial and health (no).
Foreground service declaration saved (data sync: network processing "Other" and media
transcoding, video https://www.youtube.com/watch?v=q_vYYKNNKTQ, unlisted); trader status
confirmed (yes, as the account); content rating done (All Other App Types, every answer No:
rated for all ages, PEGI 3); store contact email and website
https://one-for-all-app.vercel.app saved; tester email list "Testers" (the developer only,
feedback to the developer email). All 16 changes sent for review in Publishing overview on
3 December 2026 and published the same day: "Closed testing - Alpha" is Active with 1.0 (1).
Later the same day the testers became the Google Group "One for All testers"
(oneforall-testers@googlegroups.com: anyone can join and find it, only the owner posts or sees the
members). Testers join the group at https://groups.google.com/g/oneforall-testers, then the test at
https://play.google.com/apps/testing/dev.oneforall.app. Still open for production: at least 12
testers opted in for 14 days.

Account (Play Console, personal account "KhaledOghli")
- [x] Developer account paid; identity verified on 26 November 2026.
- [ ] Trader status: declare by 1 February 2027 (a trader's address and phone are shown to
      people in the EU).
- [ ] Personal accounts made after November 2023: a closed test with at least 12 testers who
      stay opted in for 14 days in a row, before production can be requested.

The app
- [x] Google Play build: `./gradlew :app:bundleRelease -Pplay` (Java 17+, for example
      `JAVA_HOME="/Applications/Android Studio.app/Contents/jbr/Contents/Home"`), gives
      `app/build/outputs/bundle/release/app-release.aab`. Each later upload needs a higher
      number: `-PversionCode=2`, 3, ...
- [x] No code fetched by the app itself (Play's Device and Network Abuse policy): with `-Pplay`
      the daily engine update is off; the engine is updated with each app update. The APK on
      the website still updates itself.
- [x] Target SDK 36 (Play asks for 35 from August 2025, 36 from August 2026).
- [x] Upload key: `~/.oneforall/android-upload.p12` with its passwords in
      `~/.oneforall/android-upload.properties`, outside the repository; only `-Pplay` builds use
      it (the website APK keeps the key its users already have). Certificate SHA-256
      `B6:6A:74:5A:4B:40:25:43:FB:BA:1D:D8:0D:DF:D7:67:7D:48:96:55:F7:83:A7:B4:D1:B3:01:B3:83:90:B3:AF`.
      Keep a copy of both files somewhere safe. Let Google keep the app signing key (Play App
      Signing, the default); a lost upload key can then be replaced through Play support.
- [x] 16 KB memory pages: every program file in the bundle is aligned, which is what Play
      checks. Still open, as a feature and not for Play: five WebP libraries inside the ffmpeg
      package (in `libffmpeg.zip.so`, a zip Play does not look into) are not, so on 16 KB phones
      ffmpeg cannot start; the app joins H.264 and AAC itself and makes MP3s with LAME, but 4K
      (VP9/AV1) and "make smaller" need ffmpeg. Fix: rebuild libwebp 1.6.0 (NDK r27, API 24,
      `-DWEBP_ENABLE_SWAP_16BIT_CSP=ON`, `-Wl,-z,max-page-size=16384`) and put the five files
      into `libffmpeg.zip.so`.

Store listing (files in `mobile/android/store/`)
- [x] App name, short description (80), full description (4,000): drafts below.
- [x] Icon 512 x 512: `play-icon.png` (from `play-icon.svg`, full square; Play rounds it).
- [x] Feature graphic 1024 x 500: `feature-graphic.png` (from `feature-graphic.svg`, the
      iPhone header art).
- [x] Phone screenshots, 1080 x 1920, from the Play build on an Android 15 emulator, with
      Blender's open movies, a Blender PDF and the free 7-Zip installer: `phone/`.
- [x] 10-inch tablet screenshots, 1600 x 2560: `tablet/` (also fine for the 7-inch slot).
      Taken on two emulators made for it and removed after: Android 15 (google_apis_playstore),
      1080 x 1920 at 420 dpi and 1600 x 2560 at 320 dpi, with the system UI demo mode for a
      clean status bar (9:41, full battery). Play refuses screenshots longer than twice their
      width, so not a 20:9 phone.
- [x] Foreground service demo video: `foreground-service-demo.mp4` (1080 x 1920, 1:57), from
      the Play build on a scratch Android 15 emulator, removed after. A video download keeps
      going with its notification after leaving the app, then a conversion to 480p in "Convert
      and edit" does the same (that part at double speed).
- [ ] Category: Tools. Contact email (required), website, privacy policy URL.

App content (Policy, App content in the Play Console)
- [x] Privacy policy: the URL above (saved in Play Console).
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
- **Mac:** done. The installers are signed with the Developer ID certificate (part of the
  99-dollar program; only the Account Holder can make one) and notarized by Apple, so they
  open without a warning. `crates/desktop/mac.sh` does it on the release Mac, where the
  certificate's key and the notary password are kept; GitHub builds no Mac installers.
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
