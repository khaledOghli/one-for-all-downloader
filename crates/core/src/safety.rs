//! Whether a downloaded file is what it says, and how careful to be with it. The rules are
//! written out for people in docs/SAFETY.md; the phone apps follow the same ones.

use crate::error::ErrorCode;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    #[default]
    Safe,
    Careful,
    Danger,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Safety {
    pub level: Level,
    /// In plain words, the most serious first.
    pub reasons: Vec<String>,
    /// What the content really is, when it could be told: "ZIP", "Windows program"…
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub sha256: String,
}

impl Safety {
    fn add(&mut self, level: Level, why: impl Into<String>) {
        let why = why.into();
        if !self.reasons.contains(&why) {
            self.reasons.push(why);
        }
        self.level = self.level.max(level);
        self.reasons.sort_by_key(|r| std::cmp::Reverse(serious(r)));
    }

    /// Something worth knowing that changes nothing.
    fn note(&mut self, why: impl Into<String>) {
        let why = why.into();
        if !self.reasons.contains(&why) {
            self.reasons.push(why);
        }
    }

    /// The first line people read.
    pub fn summary(&self) -> String {
        let head = match self.level {
            Level::Safe => "Looks safe",
            Level::Careful => "Be careful",
            Level::Danger => "Dangerous",
        };
        match self.reasons.first() {
            Some(r) if self.level != Level::Safe => format!("{head}: {r}"),
            _ => head.to_string(),
        }
    }
}

const DANGER_WORDS: &[&str] = &["pretends", "really a", "invisible", "outside its folder", "zip bomb", "virus"];

/// Dangerous reasons go first.
fn serious(r: &str) -> u8 {
    u8::from(DANGER_WORDS.iter().any(|w| r.contains(w)))
}

/// Run, install or change a system when opened.
#[rustfmt::skip]
const PROGRAMS: &[&str] = &[
    "exe", "msi", "msix", "msixbundle", "appx", "appxbundle", "bat", "cmd", "com", "scr", "pif", "cpl", "vbs", "vbe", "js", "jse",
    "wsf", "wsh", "hta", "ps1", "psm1", "reg", "lnk", "jar", "dll", "sys", "dmg", "pkg", "mpkg", "app", "command", "sh", "run",
    "apk", "xapk", "apks", "aab", "ipa", "deb", "rpm", "appimage", "iso", "img", "vhd", "vhdx",
];
const MACROS: &[&str] = &["docm", "xlsm", "pptm", "dotm", "xltm"];
const ARCHIVES: &[&str] = &["zip", "rar", "7z", "tar", "gz", "tgz", "xz", "bz2", "zst", "cab"];
/// What people open without a second thought, so a program behind it is a disguise.
#[rustfmt::skip]
const HARMLESS: &[&str] = &[
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "rtf", "csv", "odt", "jpg", "jpeg", "png", "gif", "bmp", "webp",
    "heic", "svg", "mp4", "mov", "mkv", "avi", "webm", "mp3", "m4a", "wav", "flac", "ogg", "zip", "rar", "7z", "html", "htm",
];
const PROGRAM_KINDS: &[&str] = &["Windows program", "Linux program", "Mac program"];
const ZIP_BOMB: u64 = 1 << 30;

fn ext(name: &str) -> String {
    name.rsplit_once('.').map(|(_, e)| e.trim().to_ascii_lowercase()).unwrap_or_default()
}

fn hides(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}')
}

/// "invoice.pdf.exe": the harmless-looking part and the real one.
fn double(name: &str) -> Option<(String, String)> {
    let lower = name.to_lowercase();
    let mut parts = lower.rsplit('.');
    let last = parts.next()?.trim().to_string();
    let before = parts.next()?.trim().to_string();
    parts.next()?;
    (PROGRAMS.contains(&last.as_str()) && HARMLESS.contains(&before.as_str())).then_some((before, last))
}

/// Rules 1 to 5: what the name and the way it came tell, before anything is saved.
pub fn by_name(name: &str, https: bool) -> Safety {
    let mut s = Safety::default();
    let e = ext(name);
    if name.chars().any(hides) {
        s.add(Level::Danger, "The name hides its real type with invisible characters.");
    }
    if let Some((looks, is)) = double(name) {
        s.add(Level::Danger, format!("It pretends to be a .{looks} but is a .{is} program."));
    } else if PROGRAMS.contains(&e.as_str()) {
        s.add(Level::Careful, "It is a program or installer. Only open it if you trust where it came from.");
    } else if MACROS.contains(&e.as_str()) {
        s.add(Level::Careful, "This kind of Office file can hold macros. Only allow them if you trust where it came from.");
    }
    if !https && (PROGRAMS.contains(&e.as_str()) || ARCHIVES.contains(&e.as_str())) {
        s.add(Level::Careful, "It came without encryption (http), so it could have been changed on the way.");
    }
    s
}

/// What the first bytes say the file really is.
pub fn sniff(head: &[u8]) -> Option<&'static str> {
    let at = |i: usize, sig: &[u8]| head.get(i..i + sig.len()) == Some(sig);
    let be32 = |i: usize| head.get(i..i + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    Some(match () {
        () if at(0, b"MZ") => "Windows program",
        () if at(0, b"\x7fELF") => "Linux program",
        () if [&[0xFE, 0xED, 0xFA, 0xCE][..], &[0xFE, 0xED, 0xFA, 0xCF], &[0xCE, 0xFA, 0xED, 0xFE], &[0xCF, 0xFA, 0xED, 0xFE]]
            .iter()
            .any(|s| at(0, s)) =>
        {
            "Mac program"
        }
        // The same start is a Java class, whose next number is its version (45 and up).
        () if at(0, &[0xCA, 0xFE, 0xBA, 0xBE]) && be32(4).is_some_and(|n| n < 40) => "Mac program",
        () if at(0, b"#!") => "Script",
        () if at(0, b"PK\x03\x04") || at(0, b"PK\x05\x06") => "ZIP",
        () if at(0, b"Rar!\x1a\x07") => "RAR",
        () if at(0, b"7z\xbc\xaf\x27\x1c") => "7Z",
        () if at(0, &[0x1F, 0x8B]) => "GZIP",
        () if at(0, b"\xfd7zXZ\x00") => "XZ",
        () if at(0, b"BZh") => "BZIP2",
        () if at(0, b"%PDF") => "PDF",
        () if at(0, b"\x89PNG") => "PNG",
        () if at(0, &[0xFF, 0xD8, 0xFF]) => "JPEG",
        () if at(0, b"GIF8") => "GIF",
        () if at(0, b"RIFF") && at(8, b"WEBP") => "WEBP",
        () if at(0, b"RIFF") && at(8, b"WAVE") => "WAV",
        () if at(0, b"RIFF") && at(8, b"AVI ") => "AVI",
        () if at(4, b"ftyp") => "MP4",
        () if at(0, &[0x1A, 0x45, 0xDF, 0xA3]) => "MKV",
        () if at(0, b"ID3") || (head.len() > 1 && head[0] == 0xFF && head[1] & 0xE0 == 0xE0) => "MP3",
        () if at(0, b"OggS") => "OGG",
        () if at(0, b"fLaC") => "FLAC",
        () if at(0, &[0xD0, 0xCF, 0x11, 0xE0]) => "Office or Windows installer",
        () if at(0, b"xar!") => "Mac installer",
        () if page(head) => "Web page",
        () => return None,
    })
}

fn page(head: &[u8]) -> bool {
    let text = String::from_utf8_lossy(&head[..head.len().min(512)]).trim_start_matches('\u{feff}').trim_start().to_ascii_lowercase();
    text.starts_with("<!doctype html") || text.starts_with("<html") || (text.starts_with('<') && text.contains("<head"))
}

/// Rules 6 to 9 and 11: looks inside the file that arrived. A web page where a file was
/// expected is an error, not a file.
pub fn inspect(path: &Path, name: &str, https: bool) -> Result<Safety> {
    let mut s = by_name(name, https);
    let mut f = File::open(path)?;
    let len = f.metadata()?.len();
    if len == 0 {
        return Err(Error::download(ErrorCode::Unavailable, "The site sent an empty file"));
    }
    let mut head = vec![0; 512];
    let n = read_up_to(&mut f, &mut head)?;
    head.truncate(n);
    let mut kind = sniff(&head);
    if kind.is_none() && len > 0x8006 {
        let mut cd = [0; 5];
        f.seek(SeekFrom::Start(0x8001))?;
        if read_up_to(&mut f, &mut cd)? == 5 && &cd == b"CD001" {
            kind = Some("Disc image");
        }
    }
    let e = ext(name);
    if kind == Some("Web page") && !matches!(e.as_str(), "html" | "htm" | "xhtml" | "xml" | "svg") {
        return Err(Error::download(
            ErrorCode::Unavailable,
            "The site sent a web page instead of the file. It may need signing in, or the link has expired.",
        ));
    }
    if let Some(k) = kind {
        s.kind = k.to_string();
        if PROGRAM_KINDS.contains(&k) && !PROGRAMS.contains(&e.as_str()) {
            // A name that says nothing (.bin, .dat) hides nothing: the contents decide.
            if e.is_empty() || ["bin", "dat", "data"].contains(&e.as_str()) {
                s.add(Level::Careful, format!("It is a {}. Only open it if you trust where it came from.", k.to_lowercase()));
            } else {
                s.add(Level::Danger, format!("It is named .{e} but is really a {}.", k.to_lowercase()));
            }
        }
        if k == "Script" && !PROGRAMS.contains(&e.as_str()) {
            s.add(Level::Careful, "It is a script that can run commands. Only run it if you trust where it came from.");
        }
        match k {
            "ZIP" => zip(&mut f, len, &mut s)?,
            "RAR" | "7Z" => s.note(format!("What is inside a {k} file is not looked at here.")),
            _ => {}
        }
    }
    f.seek(SeekFrom::Start(0))?;
    let mut hash = Sha256::new();
    std::io::copy(&mut f, &mut hash)?;
    s.sha256 = hex::encode(hash.finalize());
    Ok(s)
}

fn read_up_to(f: &mut File, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match f.read(&mut buf[n..])? {
            0 => break,
            m => n += m,
        }
    }
    Ok(n)
}

fn u16_at(b: &[u8], i: usize) -> u64 {
    b.get(i..i + 2).map_or(0, |x| u64::from(u16::from_le_bytes([x[0], x[1]])))
}
fn u32_at(b: &[u8], i: usize) -> u64 {
    b.get(i..i + 4).map_or(0, |x| u64::from(u32::from_le_bytes([x[0], x[1], x[2], x[3]])))
}
fn u64_at(b: &[u8], i: usize) -> u64 {
    b.get(i..i + 8).map_or(0, |x| u64::from_le_bytes(x.try_into().unwrap_or([0; 8])))
}

/// Reads a zip's list of files without unpacking anything (rule 8).
fn zip(f: &mut File, len: u64, s: &mut Safety) -> Result<()> {
    let unreadable = |s: &mut Safety| s.add(Level::Careful, "Its list of files could not be read, so what is inside was not checked.");
    let tail_len = len.min(65_557);
    let mut tail = vec![0; usize::try_from(tail_len).unwrap_or(0)];
    f.seek(SeekFrom::Start(len - tail_len))?;
    read_up_to(f, &mut tail)?;
    let Some(pos) = tail.windows(4).rposition(|w| w == b"PK\x05\x06") else {
        unreadable(s);
        return Ok(());
    };
    let (mut count, mut size, mut offset) = (u16_at(&tail, pos + 10), u32_at(&tail, pos + 12), u32_at(&tail, pos + 16));
    // Over 65535 files or 4 GB, the real numbers are in a second, larger record.
    if (count == 0xFFFF || size == 0xFFFF_FFFF || offset == 0xFFFF_FFFF) && pos >= 20 && &tail[pos - 20..pos - 16] == b"PK\x06\x07" {
        let mut z = vec![0; 56];
        f.seek(SeekFrom::Start(u64_at(&tail, pos - 12)))?;
        if read_up_to(f, &mut z)? == 56 && &z[..4] == b"PK\x06\x06" {
            (count, size, offset) = (u64_at(&z, 32), u64_at(&z, 40), u64_at(&z, 48));
        }
    }
    if size > 64 << 20 || offset.saturating_add(size) > len {
        unreadable(s);
        return Ok(());
    }
    let mut cd = vec![0; usize::try_from(size).unwrap_or(0)];
    f.seek(SeekFrom::Start(offset))?;
    read_up_to(f, &mut cd)?;

    let (mut i, mut seen, mut unpacked) = (0usize, 0u64, 0u64);
    let (mut locked, mut programs) = (false, Vec::new());
    while seen < count && cd.get(i..i + 4) == Some(b"PK\x01\x02") {
        let flags = u16_at(&cd, i + 8);
        let (mut packed_size, mut full) = (u32_at(&cd, i + 20), u32_at(&cd, i + 24));
        let (n, x, c) = (u16_at(&cd, i + 28) as usize, u16_at(&cd, i + 30) as usize, u16_at(&cd, i + 32) as usize);
        let Some(raw) = cd.get(i + 46..i + 46 + n) else { break };
        let name = String::from_utf8_lossy(raw).into_owned();
        // Sizes over 4 GB sit in an extra field.
        let mut j = i + 46 + n;
        while j + 4 <= i + 46 + n + x {
            let (id, l) = (u16_at(&cd, j), u16_at(&cd, j + 2) as usize);
            if id == 1 {
                let mut k = j + 4;
                if full == 0xFFFF_FFFF {
                    full = u64_at(&cd, k);
                    k += 8;
                }
                if packed_size == 0xFFFF_FFFF {
                    packed_size = u64_at(&cd, k);
                }
            }
            j += 4 + l;
        }
        let _ = packed_size;
        unpacked = unpacked.saturating_add(full);
        locked |= flags & 1 == 1;
        let clean = name.replace('\\', "/");
        if clean.starts_with('/') || clean.split('/').any(|p| p == "..") || clean.get(1..2) == Some(":") {
            s.add(Level::Danger, format!("It tries to put a file outside its folder ({name})."));
        }
        let file = clean.rsplit('/').next().unwrap_or_default();
        if file.chars().any(hides) {
            s.add(Level::Danger, "A file inside hides its real type with invisible characters.");
        }
        if let Some((looks, is)) = double(file) {
            s.add(Level::Danger, format!("A file inside pretends to be a .{looks} but is a .{is} program ({file})."));
        } else if PROGRAMS.contains(&ext(file).as_str()) && !clean.ends_with('/') {
            programs.push(file.to_string());
        }
        i += 46 + n + x + c;
        seen += 1;
    }
    if unpacked > ZIP_BOMB && unpacked / len.max(1) > 100 {
        s.add(Level::Danger, format!("It unpacks to {} GB from only {} MB: a zip bomb, made to fill the disk.", unpacked >> 30, len >> 20));
    }
    if locked {
        s.add(Level::Careful, "It is locked with a password, so what is inside cannot be checked.");
    }
    if !programs.is_empty() {
        let more = if programs.len() > 3 { format!(" and {} more", programs.len() - 3) } else { String::new() };
        let names = programs.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
        s.add(Level::Careful, format!("It holds programs ({names}{more}). Only run them if you trust where it came from."));
    }
    Ok(())
}

/// Rule 10: tells the system the file came from the internet, so it checks it when opened
/// (Gatekeeper and XProtect on a Mac, SmartScreen and Defender on Windows).
pub async fn mark_downloaded(path: &Path, url: &str) {
    #[cfg(target_os = "macos")]
    {
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let value = format!("0081;{secs:08x};One for All;");
        let _ = tokio::process::Command::new("/usr/bin/xattr").arg("-w").arg("com.apple.quarantine").arg(value).arg(path).output().await;
        let _ = url;
    }
    #[cfg(windows)]
    {
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        let host = url.split(['\r', '\n']).next().unwrap_or_default();
        let _ = tokio::fs::write(std::path::PathBuf::from(stream), format!("[ZoneTransfer]\r\nZoneId=3\r\nHostUrl={host}\r\n")).await;
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = (path, url);
    }
}

/// Rule 10: the system's own virus scanner, where one can be asked. `Some` names a threat.
pub async fn scan(path: &Path) -> Option<String> {
    #[cfg(windows)]
    {
        let base = std::env::var_os("ProgramFiles").map_or_else(|| std::path::PathBuf::from(r"C:\Program Files"), std::path::PathBuf::from);
        let tool = base.join("Windows Defender").join("MpCmdRun.exe");
        if tool.is_file() {
            let run = tokio::process::Command::new(tool).args(["-Scan", "-ScanType", "3", "-DisableRemediation", "-File"]).arg(path).output();
            if let Ok(Ok(out)) = tokio::time::timeout(std::time::Duration::from_secs(180), run).await
                && out.status.code() == Some(2)
            {
                let text = String::from_utf8_lossy(&out.stdout);
                let name = text.lines().find_map(|l| l.trim().strip_prefix("Threat").map(|t| t.trim_start_matches([' ', ':']).trim().to_string()));
                return Some(name.filter(|n| !n.is_empty()).unwrap_or_else(|| "a threat".into()));
            }
        }
    }
    #[cfg(unix)]
    if let Some(found) = clam(path).await {
        return Some(found);
    }
    let _ = path;
    None
}

/// ClamAV, where it is installed: on Linux, and on a Mac that has it from Homebrew. A program
/// opened from the Finder gets no PATH from the shell, so the usual places are tried by name.
#[cfg(unix)]
async fn clam(path: &Path) -> Option<String> {
    let tool = ["/opt/homebrew/bin/clamscan", "/usr/local/bin/clamscan", "/usr/bin/clamscan"]
        .into_iter()
        .map(std::path::PathBuf::from)
        .find(|p| p.is_file())?;
    let run = tokio::process::Command::new(tool).args(["--no-summary", "--infected", "--"]).arg(path).output();
    let out = tokio::time::timeout(std::time::Duration::from_secs(300), run).await.ok()?.ok()?;
    // 1 is "found something"; 2 is an error, such as no virus list yet, and says nothing.
    if out.status.code() != Some(1) {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let name = text.lines().find_map(|l| l.rsplit_once(": ").map(|(_, t)| t.trim_end_matches(" FOUND").to_string()));
    Some(name.unwrap_or_else(|| "a threat".into()))
}

/// What the scanner found, as a reason.
pub fn threat(s: &mut Safety, name: &str) {
    s.add(Level::Danger, format!("Your virus scanner found {name} in it."));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn file(name: &str, bytes: &[u8]) -> (std::path::PathBuf, Safety) {
        let dir = std::env::temp_dir().join(format!("ofa-safety-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        let s = inspect(&p, name, true).unwrap();
        (dir, s)
    }

    /// A zip in its plainest form (stored, no compression), with chosen sizes and flags.
    fn zip_of(entries: &[(&str, u32, u16)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, full, flags) in entries {
            let at = u32::try_from(out.len()).unwrap();
            out.extend(b"PK\x03\x04");
            out.extend([20, 0]);
            out.extend(flags.to_le_bytes());
            out.extend([0; 10]);
            out.extend(1u32.to_le_bytes());
            out.extend(full.to_le_bytes());
            out.extend(u16::try_from(name.len()).unwrap().to_le_bytes());
            out.extend([0, 0]);
            out.extend(name.as_bytes());
            out.push(b'x');
            central.extend(b"PK\x01\x02");
            central.extend([20, 0, 20, 0]);
            central.extend(flags.to_le_bytes());
            central.extend([0; 10]);
            central.extend(1u32.to_le_bytes());
            central.extend(full.to_le_bytes());
            central.extend(u16::try_from(name.len()).unwrap().to_le_bytes());
            central.extend([0; 12]);
            central.extend(at.to_le_bytes());
            central.extend(name.as_bytes());
        }
        let offset = u32::try_from(out.len()).unwrap();
        out.extend(&central);
        out.extend(b"PK\x05\x06");
        out.extend([0; 4]);
        let n = u16::try_from(entries.len()).unwrap();
        out.extend(n.to_le_bytes());
        out.extend(n.to_le_bytes());
        out.extend(u32::try_from(central.len()).unwrap().to_le_bytes());
        out.extend(offset.to_le_bytes());
        out.extend([0, 0]);
        out
    }

    #[test]
    fn names() {
        assert_eq!(by_name("holiday.mp4", true).level, Level::Safe);
        assert_eq!(by_name("setup.exe", true).level, Level::Careful);
        assert_eq!(by_name("game.apk", true).level, Level::Careful);
        assert_eq!(by_name("report.xlsm", true).level, Level::Careful);
        assert_eq!(by_name("invoice.pdf.exe", true).level, Level::Danger);
        assert_eq!(by_name("song.MP3.scr", true).level, Level::Danger);
        assert_eq!(by_name("photo\u{202e}gpj.exe", true).level, Level::Danger);
        assert_eq!(by_name("tool.v2.1.exe", true).level, Level::Careful, "version numbers are no disguise");
        assert_eq!(by_name("big.zip", false).level, Level::Careful, "an archive over http");
        assert_eq!(by_name("film.mp4", false).level, Level::Safe);
    }

    #[test]
    fn content() {
        let (d, s) = file("photo.jpg", b"MZ\x90\x00 this is a program");
        assert_eq!(s.level, Level::Danger);
        assert!(s.reasons[0].contains("named .jpg but is really a windows program"), "{:?}", s.reasons);
        std::fs::remove_dir_all(d).unwrap();
        let (d, s) = file("setup.exe", b"MZ\x90\x00");
        assert_eq!((s.level, s.kind.as_str()), (Level::Careful, "Windows program"));
        assert_eq!(s.sha256.len(), 64);
        std::fs::remove_dir_all(d).unwrap();
        let (d, s) = file("real.png", b"\x89PNG\r\n\x1a\n....");
        assert_eq!((s.level, s.kind.as_str()), (Level::Safe, "PNG"));
        std::fs::remove_dir_all(d).unwrap();
        let (d, s) = file("tool", b"\x7fELF\x02\x01");
        assert_eq!(s.level, Level::Careful);
        std::fs::remove_dir_all(d).unwrap();
        let (d, s) = file("game.rar", b"Rar!\x1a\x07\x01\x00");
        assert_eq!(s.level, Level::Safe);
        assert!(s.reasons[0].contains("not looked at"));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_page_is_no_file() {
        let dir = std::env::temp_dir().join(format!("ofa-page-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("game.zip");
        std::fs::File::create(&p).unwrap().write_all(b"\n  <!DOCTYPE html><html><head><title>Sign in</title>").unwrap();
        assert!(inspect(&p, "game.zip", true).unwrap_err().to_string().contains("web page"));
        std::fs::write(&p, b"").unwrap();
        assert!(inspect(&p, "game.zip", true).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn zips() {
        let (d, s) = file("photos.zip", &zip_of(&[("a.jpg", 10, 0), ("b/c.png", 10, 0)]));
        assert_eq!((s.level, s.reasons.len()), (Level::Safe, 0), "{:?}", s.reasons);
        std::fs::remove_dir_all(d).unwrap();
        let (d, s) = file("game.zip", &zip_of(&[("game/setup.exe", 10, 0), ("game/data.pak", 10, 0)]));
        assert_eq!(s.level, Level::Careful);
        assert!(s.reasons[0].contains("setup.exe"));
        std::fs::remove_dir_all(d).unwrap();
        let (d, s) = file("locked.zip", &zip_of(&[("a.txt", 10, 1)]));
        assert!(s.level == Level::Careful && s.reasons[0].contains("password"));
        std::fs::remove_dir_all(d).unwrap();
        let (d, s) = file("evil.zip", &zip_of(&[("../../.bashrc", 10, 0)]));
        assert!(s.level == Level::Danger && s.reasons[0].contains("outside its folder"));
        std::fs::remove_dir_all(d).unwrap();
        let (d, s) = file("docs.zip", &zip_of(&[("docs/invoice.pdf.exe", 10, 0)]));
        assert_eq!(s.level, Level::Danger);
        std::fs::remove_dir_all(d).unwrap();
        let (d, s) = file("bomb.zip", &zip_of(&[("a", u32::MAX - 1, 0), ("b", u32::MAX - 1, 0)]));
        assert!(s.level == Level::Danger && s.reasons.iter().any(|r| r.contains("zip bomb")), "{:?}", s.reasons);
        std::fs::remove_dir_all(d).unwrap();
        let (d, s) = file("broken.zip", b"PK\x03\x04 cut short");
        assert!(s.reasons[0].contains("could not be read"));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_bin_file_is_judged_by_what_is_in_it() {
        let (d, s) = file("100MB.bin", &[0u8; 64]);
        assert_eq!(s.level, Level::Safe, "{:?}", s.reasons);
        std::fs::remove_dir_all(d).unwrap();
        let (d, s) = file("tool.bin", b"\x7fELF\x02\x01 a program");
        assert_eq!(s.level, Level::Careful, "{:?}", s.reasons);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn summary_leads_with_the_worst() {
        let mut s = by_name("x.zip", false);
        s.add(Level::Danger, "It is named .zip but is really a windows program.");
        assert!(s.summary().starts_with("Dangerous: It is named"));
        assert_eq!(Safety::default().summary(), "Looks safe");
    }

    /// Only where ClamAV and its virus list are installed (the Linux check in CI, or a Mac with
    /// Homebrew's clamav): the standard harmless test file must be found.
    #[tokio::test]
    async fn the_scanner_finds_the_test_virus() {
        if !["/opt/homebrew/bin/clamscan", "/usr/local/bin/clamscan", "/usr/bin/clamscan"].iter().any(|p| Path::new(p).is_file()) {
            return;
        }
        // Put together here, so that this source file itself is not taken for a virus.
        let eicar = ["X5O!P%@AP[4\\PZX54(P^)7CC)7}$", "EICAR-STANDARD-ANTIVIRUS-TEST-FILE!$H+H*"].concat();
        let dir = std::env::temp_dir().join(format!("ofa-scan-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("eicar.com");
        std::fs::write(&f, eicar).unwrap();
        let found = scan(&f).await;
        std::fs::remove_dir_all(&dir).unwrap();
        if std::env::var_os("OFA_EXPECT_SCANNER").is_some() {
            assert!(found.as_deref().is_some_and(|n| n.contains("Eicar")), "{found:?}");
        }
    }
}
