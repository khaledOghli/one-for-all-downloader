// The one place to change when a new version is out.
// `file` is a full address (a GitHub release asset) or a path next to this page. Leave it null and the card says
// "Coming soon" instead of offering a broken link.
// Installers live in the GitHub release; "latest" follows each new version.
const REL = "https://github.com/khaledOghli/one-for-all-downloader/releases/latest/download/";

window.OFA = {
  version: "0.1.0",
  released: "2 December 2026",
  // Shown on the support page and in the terms. Fill in before publishing.
  contact: "",
  downloads: {
    mac: { file: REL + "OneForAll-Mac-AppleChip.dmg", size: "182 MB", needs: "macOS 12 or newer, Apple chip (M1 and later)" },
    macIntel: { file: REL + "OneForAll-Mac-Intel.dmg", size: "175 MB", needs: "Macs with an Intel chip" },
    windows: { file: REL + "OneForAll-Windows-setup.exe", size: "141 MB", needs: "Windows 10 and 11, 64-bit" },
    linux: { file: REL + "OneForAll-Linux.AppImage", size: "91 MB", needs: "Any 64-bit Linux: Ubuntu, Fedora, Debian, Mint, Arch and more" },
    linuxDeb: { file: REL + "OneForAll-Linux.deb", size: "214 MB" },
    android: { file: REL + "OneForAll-Android.apk", size: "65 MB", needs: "Android 7 or newer" },
    androidOld: { file: REL + "OneForAll-Android-older.apk", size: "58 MB", needs: "phones from before about 2017" },
    // Not in the App Store: installed with AltStore or SideStore from the source next to this page.
    iphone: { file: REL + "OneForAll-iPhone.ipa", size: "17 MB", needs: "iPhone and iPad, iOS 17 or newer, with AltStore or SideStore", source: "https://one-for-all-app.vercel.app/altstore.json" },
    extension: { file: REL + "OneForAll-browser-extension.zip", size: "15 kB", needs: "For Chrome, Edge, Brave and Firefox on a computer" },
  },
};
