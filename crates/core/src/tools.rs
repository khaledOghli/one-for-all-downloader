//! Finds, installs and updates the open-source helpers: yt-dlp (site support),
//! ffmpeg (merging and converting), a JavaScript runtime for yt-dlp, and
//! gallery-dl (picture posts).
//!
//! The desktop installer carries all of them. Anything missing is fetched on
//! first start, and yt-dlp is kept current because sites change every week.

use crate::{Error, Result, process};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Tool {
    YtDlp,
    Ffmpeg,
    Js,
    /// Optional: picture posts and albums on social sites.
    GalleryDl,
}

impl Tool {
    pub const ALL: [Self; 4] = [Self::YtDlp, Self::Ffmpeg, Self::Js, Self::GalleryDl];

    fn names(self) -> &'static [&'static str] {
        match self {
            Self::YtDlp => &["yt-dlp"],
            Self::Ffmpeg => &["ffmpeg"],
            Self::Js => &["deno", "node"],
            Self::GalleryDl => &["gallery-dl"],
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::YtDlp => "yt-dlp",
            Self::Ffmpeg => "ffmpeg",
            Self::Js => "Deno",
            Self::GalleryDl => "gallery-dl",
        }
    }

    fn env(self) -> &'static str {
        match self {
            Self::YtDlp => "OFA_YTDLP",
            Self::Ffmpeg => "OFA_FFMPEG",
            Self::Js => "OFA_JS",
            Self::GalleryDl => "OFA_GALLERYDL",
        }
    }

    /// Follows sites that keep changing, so a newer one is worth having.
    fn ages(self) -> bool {
        matches!(self, Self::YtDlp | Self::GalleryDl)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolStatus {
    pub tool: Tool,
    pub name: String,
    pub path: Option<PathBuf>,
    pub version: Option<String>,
    /// We can download it ourselves on this platform.
    pub installable: bool,
    /// Ours to replace, and a newer one may exist.
    pub updatable: bool,
    /// It came with the app.
    pub bundled: bool,
}

/// One published download. `tools.json` holds the exact versions each release
/// of the app was tested with.
#[derive(Debug, Clone, Deserialize)]
pub struct Pin {
    pub tool: Tool,
    pub url: String,
    pub sha256: String,
    /// Files to take. One file and no archive: the download is renamed to it.
    /// None: the whole archive is a folder that belongs together.
    pub take: Vec<String>,
}

static PINS: LazyLock<HashMap<String, Vec<Pin>>> = LazyLock::new(|| serde_json::from_str(include_str!("../tools.json")).unwrap_or_default());

/// "macos-aarch64" and so on.
pub fn platform() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

pub fn pins(platform: &str) -> &'static [Pin] {
    PINS.get(platform).map_or(&[], Vec::as_slice)
}

fn exe(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

#[derive(Debug, Clone)]
pub struct Tools {
    dir: PathBuf,
    bundled: Option<PathBuf>,
    /// One download at a time, however many places ask for it.
    installing: Arc<tokio::sync::Mutex<()>>,
    /// Asking takes seconds, and the answer only changes with the file.
    versions: Arc<Mutex<HashMap<(PathBuf, SystemTime), String>>>,
}

/// The folder the installer put the helpers in.
fn bundled() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    let dir = exe.parent()?;
    let up = dir.parent()?;
    [dir.join("tools"), up.join("Resources/tools"), up.join("lib/One for All/tools")].into_iter().find(|d| d.is_dir())
}

/// Where the current yt-dlp folder is noted, so it can be swapped in one step
/// while the old one is still in use.
const CURRENT: &str = "yt-dlp.current";

impl Tools {
    pub fn new(data_dir: &Path) -> Self {
        Self { dir: data_dir.join("bin"), bundled: bundled(), installing: Arc::default(), versions: Arc::default() }
    }

    /// Whether the ffmpeg in use has this encoder or filter. Builds differ a
    /// lot: Homebrew's has no WebP, Vorbis, AV1 stills or text drawing.
    /// Asked once per file; if it cannot be asked, the answer is yes.
    pub async fn ffmpeg_can(&self, name: &str) -> bool {
        type Lists = HashMap<(PathBuf, SystemTime), Arc<str>>;
        static KNOWN: LazyLock<Mutex<Lists>> = LazyLock::new(Mutex::default);
        let Some(path) = self.find(Tool::Ffmpeg) else { return false };
        let key = (path.clone(), path.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH));
        let cached = KNOWN.lock().unwrap_or_else(PoisonError::into_inner).get(&key).cloned();
        let list = match cached {
            Some(l) => l,
            None => {
                let mut all = String::new();
                for what in ["-encoders", "-filters"] {
                    if let Ok(o) = process::command(&path).args(["-hide_banner", what]).output().await {
                        all.push_str(&String::from_utf8_lossy(&o.stdout));
                    }
                }
                if all.is_empty() {
                    return true;
                }
                let l: Arc<str> = all.into();
                KNOWN.lock().unwrap_or_else(PoisonError::into_inner).insert(key, l.clone());
                l
            }
        };
        // " V....D libx264  ..." and " TSC drawtext  V->V ...": the name is second.
        list.lines().any(|l| l.split_whitespace().nth(1) == Some(name))
    }

    /// Ignores whatever the installer brought.
    #[cfg(test)]
    fn bare(data_dir: &Path) -> Self {
        Self { bundled: None, ..Self::new(data_dir) }
    }

    fn in_folder(dir: &Path, tool: Tool, name: &str) -> Option<PathBuf> {
        if tool == Tool::YtDlp {
            let folder = std::fs::read_to_string(dir.join(CURRENT)).ok().map(|h| folder_for(h.trim()));
            let p = dir.join(folder.as_deref().unwrap_or("yt-dlp")).join(exe(name));
            if p.is_file() {
                return Some(p);
            }
        }
        Some(dir.join(exe(name))).filter(|p| p.is_file())
    }

    pub fn find(&self, tool: Tool) -> Option<PathBuf> {
        if let Some(p) = std::env::var_os(tool.env()).map(PathBuf::from).filter(|p| p.is_file()) {
            return Some(p);
        }
        // The command line works in a throwaway folder but shares installed tools.
        let mut dirs = vec![self.dir.clone(), crate::paths::data_dir().join("bin")];
        dirs.extend(self.bundled.clone());
        dirs.extend(std::env::var_os("PATH").iter().flat_map(std::env::split_paths).filter(|d| d.is_absolute()));
        // Apps started from Finder or a launcher get a bare PATH.
        if cfg!(unix) {
            dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from));
        }
        tool.names().iter().find_map(|n| dirs.iter().find_map(|d| Self::in_folder(d, tool, n)))
    }

    pub fn require(&self, tool: Tool) -> Result<PathBuf> {
        self.find(tool).ok_or(Error::MissingTool(tool.label()))
    }

    async fn version(&self, path: &Path, tool: Tool) -> Option<String> {
        let key = (path.to_path_buf(), path.metadata().and_then(|m| m.modified()).ok()?);
        let known = || self.versions.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(v) = known().get(&key) {
            return Some(v.clone());
        }
        let v = version(path, tool).await?;
        known().insert(key, v.clone());
        Some(v)
    }

    /// The authorities this system trusts, else the list yt-dlp comes with.
    pub fn certificates(&self) -> Option<PathBuf> {
        const SYSTEM: [&str; 4] =
            ["/etc/ssl/cert.pem", "/etc/ssl/certs/ca-certificates.crt", "/etc/pki/tls/certs/ca-bundle.crt", "/etc/ssl/ca-bundle.pem"];
        let own = || self.find(Tool::YtDlp)?.parent().map(|d| d.join("_internal/certifi/cacert.pem"));
        SYSTEM.iter().map(PathBuf::from).find(|p| p.is_file()).or_else(|| own().filter(|p| p.is_file()))
    }

    /// Ones that can be fetched but are not there yet.
    pub fn missing(&self) -> Vec<Tool> {
        Tool::ALL.into_iter().filter(|t| self.find(*t).is_none() && installable(*t)).collect()
    }

    pub async fn status(&self) -> Vec<ToolStatus> {
        futures_util::future::join_all(Tool::ALL.map(|tool| async move {
            let path = self.find(tool);
            let version = match &path {
                Some(p) => self.version(p, tool).await,
                None => None,
            };
            let name = path
                .as_ref()
                .filter(|_| tool == Tool::Js)
                .and_then(|p| p.file_stem())
                .map_or_else(|| tool.label().to_string(), |s| s.to_string_lossy().into_owned());
            let bundled = path.as_ref().is_some_and(|p| self.bundled.as_ref().is_some_and(|b| p.starts_with(b)));
            let ours = bundled || path.as_ref().is_some_and(|p| p.starts_with(&self.dir));
            ToolStatus { tool, name, installable: installable(tool), updatable: ours && tool.ages(), bundled, version, path }
        }))
        .await
    }

    /// Fetches the newest yt-dlp and gallery-dl, and the tested version of the rest.
    pub async fn install(&self, client: &reqwest::Client, tool: Tool, report: impl Fn(u8)) -> Result<()> {
        let _turn = self.installing.lock().await;
        let mut pins: Vec<Pin> = pins(&platform()).iter().filter(|p| p.tool == tool).cloned().collect();
        if pins.is_empty() {
            return Err(Error::invalid(format!("Install {} with your system's package manager, then check again", tool.label())));
        }
        if tool.ages() {
            match latest(client, &pins[0]).await {
                Ok(p) => pins[0] = p,
                Err(e) => tracing::warn!("using the tested {} instead of the newest: {e}", tool.label()),
            }
        }
        let count = pins.len();
        for (i, pin) in pins.iter().enumerate() {
            self.install_pin(client, pin, |p| report(u8::try_from((i * 100 + usize::from(p)) / count).unwrap_or(100))).await?;
        }
        Ok(())
    }

    /// Swaps in a newer yt-dlp if there is one. Returns whether it did.
    pub async fn refresh(&self, client: &reqwest::Client) -> Result<bool> {
        let Some(path) = self.find(Tool::YtDlp) else { return Ok(false) };
        let mine = path.starts_with(&self.dir);
        if !mine && !self.bundled.as_ref().is_some_and(|b| path.starts_with(b)) {
            return Ok(false); // a package manager looks after it
        }
        let Some(pin) = pins(&platform()).iter().find(|p| p.tool == Tool::YtDlp) else { return Ok(false) };
        let newest = latest(client, pin).await?;
        let have = if mine { tokio::fs::read_to_string(self.dir.join(CURRENT)).await.unwrap_or_default() } else { pin.sha256.clone() };
        if have.trim() == newest.sha256 {
            return Ok(false);
        }
        let _turn = self.installing.lock().await;
        self.install_pin(client, &newest, |_| ()).await?;
        Ok(true)
    }

    /// Removes yt-dlp folders nothing has used for a while.
    pub fn tidy(&self) {
        let current = std::fs::read_to_string(self.dir.join(CURRENT)).map(|h| folder_for(h.trim())).unwrap_or_default();
        for e in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a > Duration::from_secs(86_400));
            if old && name.starts_with("yt-dlp-") && name != current {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }

    async fn install_pin(&self, client: &reqwest::Client, pin: &Pin, report: impl Fn(u8)) -> Result<()> {
        tokio::fs::create_dir_all(&self.dir).await?;
        let tmp = self.dir.join(format!(".{}", uuid::Uuid::new_v4()));
        let unpacked = tmp.with_extension("d");
        let result = async {
            download(client, pin, &tmp, report).await?;
            let (pin, tmp, dir, unpacked) = (pin.clone(), tmp.clone(), self.dir.clone(), unpacked.clone());
            tokio::task::spawn_blocking(move || {
                if !pin.take.is_empty() {
                    return place(&pin, &tmp, &dir);
                }
                unpack_folder(&tmp, &unpacked)?;
                let target = dir.join(folder_for(&pin.sha256));
                if !target.is_dir() {
                    std::fs::rename(&unpacked, &target)?;
                }
                let note = dir.join(format!(".{}", uuid::Uuid::new_v4()));
                std::fs::write(&note, &pin.sha256)?;
                Ok(std::fs::rename(&note, dir.join(CURRENT))?)
            })
            .await
            .map_err(std::io::Error::other)?
        }
        .await;
        let _ = tokio::fs::remove_file(&tmp).await;
        let _ = tokio::fs::remove_dir_all(&unpacked).await;
        result
    }
}

/// Fills `dir` with everything an installer for `platform` ships.
pub async fn bundle(client: &reqwest::Client, platform: &str, dir: &Path, cache: &Path) -> Result<Vec<Pin>> {
    let all = pins(platform);
    if all.is_empty() {
        return Err(Error::invalid(format!("There are no helpers listed for {platform}")));
    }
    tokio::fs::create_dir_all(cache).await?;
    tokio::fs::create_dir_all(dir).await?;
    for pin in all {
        let file = cache.join(&pin.sha256);
        if sha256_of(&file).await.ok().as_deref() != Some(&pin.sha256) {
            let part = cache.join(format!("{}.part", pin.sha256));
            download(client, pin, &part, |_| ()).await?;
            tokio::fs::rename(&part, &file).await?;
        }
        if pin.take.is_empty() {
            let folder = dir.join("yt-dlp");
            let _ = tokio::fs::remove_dir_all(&folder).await;
            unpack_folder(&file, &folder)?;
        } else {
            let copy = dir.join(".copy");
            tokio::fs::copy(&file, &copy).await?;
            let placed = place(pin, &copy, dir);
            let _ = tokio::fs::remove_file(&copy).await;
            placed?;
        }
    }
    Ok(all.to_vec())
}

fn installable(tool: Tool) -> bool {
    pins(&platform()).iter().any(|p| p.tool == tool)
}

fn folder_for(sha: &str) -> String {
    format!("yt-dlp-{}", sha.get(..16).filter(|s| s.bytes().all(|b| b.is_ascii_hexdigit())).unwrap_or("none"))
}

/// The newest release of what `pin` points at, with its published checksum.
async fn latest(client: &reqwest::Client, pin: &Pin) -> Result<Pin> {
    let file = pin.url.rsplit('/').next().unwrap_or_default();
    let repo = pin.url.strip_prefix("https://github.com/").map(|u| u.splitn(3, '/').take(2).collect::<Vec<_>>().join("/")).unwrap_or_default();
    let get = async |url: String| -> Result<String> {
        let r = client.get(url).timeout(Duration::from_secs(30)).send().await?;
        Ok(r.error_for_status()?.text().await?)
    };
    let (url, sha256) = if pin.tool == Tool::YtDlp {
        let base = format!("https://github.com/{repo}/releases/latest/download");
        (format!("{base}/{file}"), checksum_for(&get(format!("{base}/SHA2-256SUMS")).await?, file))
    } else {
        let release: serde_json::Value = serde_json::from_str(&get(format!("https://api.github.com/repos/{repo}/releases/latest")).await?)?;
        let asset = release["assets"].as_array().and_then(|a| a.iter().find(|a| a["name"] == file));
        let sha = asset.and_then(|a| a["digest"].as_str()).and_then(|d| d.strip_prefix("sha256:")).filter(|h| is_sha256(h));
        let tag = release["tag_name"].as_str().unwrap_or_default();
        (format!("https://github.com/{repo}/releases/download/{tag}/{file}"), sha.map(str::to_string))
    };
    let sha256 = sha256.ok_or_else(|| Error::invalid(format!("No published checksum for {file}")))?;
    Ok(Pin { url, sha256, ..pin.clone() })
}

async fn download(client: &reqwest::Client, pin: &Pin, to: &Path, report: impl Fn(u8)) -> Result<()> {
    let mut out = tokio::fs::File::create(to).await?;
    let mut hash = Sha256::new();
    let r = client.get(&pin.url).send().await?.error_for_status()?;
    let total = r.content_length().unwrap_or(0).max(1);
    let (mut got, mut shown) = (0u64, u8::MAX);
    let mut stream = r.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        hash.update(&chunk);
        tokio::io::AsyncWriteExt::write_all(&mut out, &chunk).await?;
        got += chunk.len() as u64;
        let percent = u8::try_from((got * 100 / total).min(100)).unwrap_or(100);
        if percent != shown {
            shown = percent;
            report(percent);
        }
    }
    out.sync_all().await?;
    if hex::encode(hash.finalize()) != pin.sha256 {
        drop(out);
        let _ = tokio::fs::remove_file(to).await;
        let file = pin.url.rsplit('/').next().unwrap_or_default();
        return Err(Error::invalid(format!("{file} did not match its published checksum, so it was not installed")));
    }
    Ok(())
}

async fn sha256_of(file: &Path) -> Result<String> {
    let file = file.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let mut hash = Sha256::new();
        std::io::copy(&mut std::fs::File::open(file)?, &mut hash)?;
        Ok(hex::encode(hash.finalize()))
    })
    .await
    .map_err(std::io::Error::other)?
}

fn put_executable(from: &Path, to: &Path) -> Result<()> {
    make_executable(from)?;
    Ok(std::fs::rename(from, to)?)
}

fn make_executable(_path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(_path, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

fn bad_archive(e: zip::result::ZipError) -> Error {
    Error::invalid(format!("The archive could not be read: {e}"))
}

/// Puts the wanted files in `dir`. From an archive it takes only those, by base
/// name, so paths inside it cannot escape.
fn place(pin: &Pin, from: &Path, dir: &Path) -> Result<()> {
    if !pin.url.ends_with(".zip") {
        return put_executable(from, &dir.join(&pin.take[0]));
    }
    let mut zip = zip::ZipArchive::new(std::fs::File::open(from)?).map_err(bad_archive)?;
    for name in &pin.take {
        let index = (0..zip.len())
            .find(|i| zip.name_for_index(*i).is_some_and(|n| n.rsplit('/').next() == Some(name)))
            .ok_or_else(|| Error::invalid(format!("{name} is missing from the archive")))?;
        let mut entry = zip.by_index(index).map_err(bad_archive)?.take(512 << 20);
        let tmp = dir.join(format!(".{}", uuid::Uuid::new_v4()));
        std::io::copy(&mut entry, &mut std::fs::File::create(&tmp)?)?;
        put_executable(&tmp, &dir.join(name))?;
    }
    Ok(())
}

/// Unpacks yt-dlp with everything it needs and gives its program a plain name.
fn unpack_folder(archive: &Path, to: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(archive)?).map_err(bad_archive)?;
    let mut left: u64 = 1 << 30;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(bad_archive)?;
        let Some(inside) = entry.enclosed_name().filter(|_| !entry.is_symlink()) else {
            return Err(Error::invalid("The archive holds something unexpected"));
        };
        let mut path = to.join(&inside);
        if entry.is_dir() {
            std::fs::create_dir_all(&path)?;
            continue;
        }
        let name = inside.to_string_lossy();
        let main = !name.contains(['/', '\\']) && name.starts_with("yt-dlp");
        if main {
            path = to.join(if name.ends_with(".exe") { "yt-dlp.exe" } else { "yt-dlp" });
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let wrote = std::io::copy(&mut (&mut entry).take(left + 1), &mut std::fs::File::create(&path)?)?;
        left = left.checked_sub(wrote).ok_or_else(|| Error::invalid("The archive is larger than it should be"))?;
        if main || entry.unix_mode().is_some_and(|m| m & 0o111 != 0) {
            make_executable(&path)?;
        }
    }
    Ok(())
}

fn is_sha256(h: &str) -> bool {
    h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())
}

fn checksum_for(sums: &str, file: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let mut parts = l.split_whitespace();
        let (hash, name) = (parts.next()?, parts.next()?.trim_start_matches('*'));
        (name.rsplit('/').next() == Some(file) && is_sha256(hash)).then(|| hash.to_ascii_lowercase())
    })
}

async fn version(path: &Path, tool: Tool) -> Option<String> {
    let mut cmd = process::command(path);
    cmd.arg(if tool == Tool::Ffmpeg { "-version" } else { "--version" });
    // The first run after installing is slow: the system scans every file once.
    let (ok, out, _) = process::capture(cmd, Duration::from_secs(90), 64 * 1024).await.ok()?;
    let text = String::from_utf8_lossy(&out);
    let first = text.lines().next().filter(|_| ok)?;
    let v = match tool {
        Tool::Ffmpeg | Tool::Js => {
            first.split_whitespace().find(|w| w.trim_start_matches(['n', 'v']).starts_with(|c: char| c.is_ascii_digit())).unwrap_or(first)
        }
        Tool::YtDlp | Tool::GalleryDl => first,
    };
    Some(v.trim_start_matches('v').split("-http").next().unwrap_or(v).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, routing::get};
    use std::io::Write;

    async fn serve(body: Vec<u8>) -> String {
        let app = Router::new().route("/{file}", get(move || async move { body }));
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(l, app).await });
        format!("http://{addr}")
    }

    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, body) in files {
            z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(body).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    fn pin(base: &str, file: &str, body: &[u8], take: &[&str]) -> Pin {
        let sha256 = hex::encode(Sha256::digest(body));
        Pin { tool: Tool::YtDlp, url: format!("{base}/{file}"), sha256, take: take.iter().map(ToString::to_string).collect() }
    }

    #[tokio::test]
    async fn installs_only_when_checksum_matches() {
        let body = b"#!/bin/sh\necho 1.0\n";
        let base = serve(body.to_vec()).await;
        for ok in [true, false] {
            let d = tempfile::tempdir().unwrap();
            let t = Tools::bare(d.path());
            let mut p = pin(&base, "tool", body, &["tool"]);
            if !ok {
                p.sha256 = "0".repeat(64);
            }
            assert_eq!(t.install_pin(&reqwest::Client::new(), &p, |_| ()).await.is_ok(), ok);
            assert_eq!(std::fs::read_dir(d.path().join("bin")).unwrap().count(), usize::from(ok), "nothing may be left behind after a failure");
        }
    }

    #[tokio::test]
    async fn a_newer_folder_replaces_the_old_one() {
        let d = tempfile::tempdir().unwrap();
        let t = Tools::bare(d.path());
        let name = exe("yt-dlp");
        let mut seen = Vec::new();
        for version in [b"one", b"two"] {
            let body = zip_of(&[("yt-dlp_any", version), ("_internal/lib", b"x")]);
            let base = serve(body.clone()).await;
            t.install_pin(&reqwest::Client::new(), &pin(&base, "y.zip", &body, &[]), |_| ()).await.unwrap();
            if cfg!(windows) {
                continue;
            }
            let p = Tools::in_folder(&t.dir, Tool::YtDlp, "yt-dlp").unwrap();
            assert_eq!(std::fs::read(&p).unwrap(), version);
            assert!(p.ends_with(&name) && p.parent().unwrap().join("_internal/lib").is_file());
            seen.push(p);
        }
        assert!(seen.iter().all(|p| p.is_file()), "one that is running must not be deleted under it");
    }

    #[test]
    fn archives_cannot_write_elsewhere() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("a.zip");
        std::fs::write(&file, zip_of(&[("../escaped", b"x")])).unwrap();
        let _ = unpack_folder(&file, &d.path().join("in/deep"));
        assert!(!d.path().join("in/escaped").exists() && !d.path().join("escaped").exists());
    }

    #[test]
    fn every_platform_lists_the_required_helpers() {
        for p in ["macos-aarch64", "macos-x86_64", "linux-x86_64", "linux-aarch64", "windows-x86_64", "windows-aarch64"] {
            for t in [Tool::YtDlp, Tool::Ffmpeg, Tool::Js] {
                assert!(pins(p).iter().any(|x| x.tool == t), "{p} {t:?}");
            }
            assert!(pins(p).iter().all(|x| is_sha256(&x.sha256) && x.url.starts_with("https://")), "{p}");
            let probe: Vec<_> = pins(p).iter().flat_map(|x| &x.take).filter(|n| n.starts_with("ffprobe")).collect();
            assert_eq!(probe.len(), 1, "{p}");
        }
    }

    #[test]
    fn checksum_lines() {
        let h = "a".repeat(64);
        assert_eq!(checksum_for(&format!("{h} *x.zip"), "x.zip"), Some(h.clone()));
        assert_eq!(checksum_for(&format!("{h}  other.zip"), "x.zip"), None);
        assert_eq!(checksum_for("nothex x.zip", "x.zip"), None);
    }
}
