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
    // No App Store version: the iPhone uses the computer app from Safari.
    iphone: { file: null, page: "support.html#iphone", label: "Use it on iPhone", meta: "Runs in Safari, from One for All on your computer", needs: "iPhone and iPad, through Safari" },
    extension: { file: REL + "OneForAll-browser-extension.zip", size: "15 kB", needs: "For Chrome, Edge, Brave and Firefox on a computer" },
  },
};
