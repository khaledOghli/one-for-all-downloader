# Is this file safe?

Any link that is a file, not a page or a video (zip, rar, 7z, games, installers, apps,
documents, disk images), is downloaded as it is: on the desktop with up to 16
connections at once, on phones with up to 6, and in every case able to go on after a
pause or a lost connection. Every such file is then checked, on the device itself. No
file and no link is sent anywhere for that.

No check can promise that a file is harmless. This one catches the usual tricks, says
plainly what it found, and leaves the decision to you, except when a file is clearly
disguised.

## The three answers

- **Looks safe:** nothing suspicious found.
- **Be careful:** it is fine for what it is, but what it is can harm a device: a program,
  an installer, a script, an archive that holds programs or is locked with a password.
  Only open it if you trust where it came from.
- **Dangerous:** the file pretends to be something it is not, or is built to cause harm.
  It is **not saved** until you choose "Save anyway". It stays in the app's own folder
  until then, so nothing has to be downloaded twice.

## What is looked at

From the name and the site's answer, before anything is saved:

1. **Hidden characters** in the name that reverse or hide text (U+202A to U+202E, U+2066 to
   U+2069, U+200E, U+200F): dangerous. "photo‮gpj.exe" shows as "photoexe.jpg".
2. **Two extensions** where the last one runs and the one before looks harmless
   ("invoice.pdf.exe", "song.mp3.scr"): dangerous.
3. **Programs, installers and scripts** by extension (exe, msi, msix, appx, bat, cmd, com,
   scr, pif, cpl, vbs, vbe, js, jse, wsf, wsh, hta, ps1, psm1, reg, lnk, jar, dll, sys,
   dmg, pkg, mpkg, app, command, sh, run, apk, xapk, apks, aab, ipa, deb, rpm,
   appimage, iso, img, vhd, vhdx): be careful.
4. **Office files with macros** (docm, xlsm, pptm, dotm, xltm): be careful.
5. **Plain http:** a program or archive that came without encryption could have been
   changed on the way: be careful.

From the content, after it arrived (the first bytes say what a file really is):

6. **Disguised programs:** the name says picture, video, sound, document or archive, but
   the content is a Windows (MZ), Linux (ELF) or Mac (Mach-O) program, or a script
   ("#!"): dangerous.
7. **A web page instead of the file** (often a sign-in or "file not found" page): the
   download is reported as not working, not saved as a broken file.
8. **Zip and everything built on it** (apk, jar, docx, xlsx, epub...): its list of files is
   read without unpacking anything.
   - Names that climb out of the folder ("../", "/etc/", "C:\"): dangerous.
   - More than 100 times smaller than its unpacked size and over 1 GB unpacked
     (a "zip bomb"): dangerous.
   - Hidden characters or disguised double extensions inside: dangerous.
   - Locked with a password: be careful (its contents cannot be checked).
   - Holds programs or scripts: be careful, naming up to three of them.
9. **Rar and 7z:** recognised, but their contents are not read here; that is said.
10. **The system's own virus check**, where there is one:
    - Windows: the file is marked as coming from the internet (Mark of the Web), so
      SmartScreen and Defender check it on opening, and Microsoft Defender scans it right
      away when it is installed. A threat found makes it dangerous.
    - Mac: the file is marked as downloaded (quarantine), so Gatekeeper and XProtect check
      it on opening.
    - Linux: ClamAV scans it when `clamscan` is installed.
    - Android: Play Protect checks apps when they are installed.
    - iPhone: programs from files cannot run there; that is said for programs.

11. **Fingerprint:** the SHA-256 of every file is shown. "Look it up" opens VirusTotal's
    page for that fingerprint in the browser, only when you tap it. Only the fingerprint is
    sent, never the file, and VirusTotal answers only for files someone already checked.

## Where it is written

`crates/core/src/safety.rs` (desktop, web), `mobile/android/.../Safety.kt` and
`mobile/ios/App/Safety.swift`. Each has tests for every rule above.
