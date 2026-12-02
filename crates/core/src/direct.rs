//! Native multi-connection HTTP downloader with integrity checks and resume.

use crate::error::ErrorCode;
use crate::model::{FileInfo, Progress};
use crate::paths::safe_file_name;
use crate::{Error, Result};
use futures_util::StreamExt;
use reqwest::header;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use url::Url;

const MIN_PIECE: u64 = 1 << 20;
const MAX_PIECES: u64 = 240;
const WRITE_CHUNK: usize = 256 * 1024;
const RETRIES: u32 = 6;

#[derive(Debug, Clone)]
pub struct Probe {
    pub url: Url,
    pub name: String,
    pub size: Option<u64>,
    pub mime: Option<String>,
    pub ranges: bool,
    /// ETag or Last-Modified, used to notice the file changing under us.
    pub validator: Option<String>,
}

impl Probe {
    pub fn info(&self, original: &str) -> FileInfo {
        FileInfo {
            url: original.to_string(),
            name: self.name.clone(),
            size: self.size,
            mime: self.mime.clone(),
            resumable: self.ranges,
            safety: Some(crate::safety::by_name(&self.name, self.url.scheme() == "https")),
        }
    }

    pub fn is_page(&self) -> bool {
        matches!(self.mime.as_deref(), Some("text/html" | "application/xhtml+xml"))
    }

    /// Streaming manifests look like files but have to go to the extractor.
    pub fn is_manifest(&self) -> bool {
        self.mime.as_deref().is_some_and(|m| {
            let m = m.to_ascii_lowercase();
            m.contains("mpegurl") || m.contains("dash+xml") || m.contains("ms-sstr")
        }) || [".m3u8", ".mpd", ".ism/manifest"].iter().any(|e| self.url.path().to_ascii_lowercase().ends_with(e))
    }
}

fn request(client: &reqwest::Client, url: &Url, referer: Option<&str>) -> reqwest::RequestBuilder {
    let r = client.get(url.clone()).header(header::ACCEPT_ENCODING, "identity");
    match referer {
        Some(referer) => r.header(header::REFERER, referer),
        None => r.header(header::USER_AGENT, crate::net::APP_AGENT),
    }
}

pub async fn probe(client: &reqwest::Client, url: &Url, referer: Option<&str>) -> Result<Probe> {
    let res = request(client, url, referer).header(header::RANGE, "bytes=0-0").send().await?;
    // An empty file cannot satisfy any range.
    let res = if res.status() == 416 { request(client, url, referer).send().await? } else { res };
    check_status(res.status())?;
    let h = res.headers();
    let text = |name: header::HeaderName| h.get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
    let mime = text(header::CONTENT_TYPE).map(|m| m.split(';').next().unwrap_or("").trim().to_ascii_lowercase());
    let range_total = text(header::CONTENT_RANGE).as_deref().and_then(parse_content_range).and_then(|r| r.1);
    let ranges = res.status() == 206 && range_total.is_some();
    let size = if res.status() == 206 { range_total } else { res.content_length() };
    Ok(Probe {
        name: file_name(text(header::CONTENT_DISPOSITION).as_deref(), res.url(), mime.as_deref()),
        size,
        ranges,
        validator: validator(h),
        mime,
        url: res.url().clone(),
    })
}

fn validator(h: &header::HeaderMap) -> Option<String> {
    let text = |n| h.get(n).and_then(|v: &header::HeaderValue| v.to_str().ok()).map(str::to_string);
    text(header::ETAG).filter(|e| !e.starts_with("W/")).or_else(|| text(header::LAST_MODIFIED))
}

fn check_status(status: reqwest::StatusCode) -> Result<()> {
    let (code, message) = match status.as_u16() {
        200..=299 => return Ok(()),
        401 | 403 => (ErrorCode::LoginRequired, "The server refused access to this file"),
        404 | 410 => (ErrorCode::Unavailable, "The file is no longer there"),
        429 => (ErrorCode::RateLimited, "The server is asking us to slow down"),
        451 => (ErrorCode::GeoBlocked, "The file is blocked in this region"),
        _ => (ErrorCode::Network, "The server could not deliver the file"),
    };
    Err(Error::download(code, format!("{message} (HTTP {})", status.as_u16())))
}

/// `bytes 0-99/1000` → (0, Some(1000)).
fn parse_content_range(v: &str) -> Option<(u64, Option<u64>)> {
    let (range, total) = v.strip_prefix("bytes ")?.split_once('/')?;
    let start = range.split_once('-')?.0.parse().ok()?;
    Some((start, total.parse().ok()))
}

fn file_name(disposition: Option<&str>, url: &Url, mime: Option<&str>) -> String {
    let from_header = disposition.and_then(|d| {
        let params: Vec<_> = d.split(';').skip(1).filter_map(|p| p.trim().split_once('=')).collect();
        let get = |k: &str| params.iter().find(|(n, _)| n.trim().eq_ignore_ascii_case(k)).map(|(_, v)| v.trim().trim_matches('"'));
        get("filename*").and_then(|v| v.split_once("''")).map(|(_, v)| percent_decode(v)).or_else(|| get("filename").map(str::to_string))
    });
    let from_path = || {
        url.path_segments()
            .and_then(|mut s| s.next_back())
            .filter(|s| !s.is_empty())
            .map(percent_decode)
            .unwrap_or_else(|| url.host_str().unwrap_or("download").to_string())
    };
    let name = safe_file_name(&from_header.filter(|n| !n.is_empty()).unwrap_or_else(from_path));
    match (Path::new(&name).extension(), mime.and_then(extension_for)) {
        (None, Some(ext)) => format!("{name}.{ext}"),
        _ => name,
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten();
        match hex.and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn extension_for(mime: &str) -> Option<&'static str> {
    Some(match mime {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/avif" => "avif",
        "image/svg+xml" => "svg",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "video/quicktime" => "mov",
        "audio/mpeg" => "mp3",
        "audio/mp4" => "m4a",
        "audio/ogg" => "ogg",
        "audio/wav" | "audio/x-wav" => "wav",
        "application/pdf" => "pdf",
        "application/zip" => "zip",
        "application/json" => "json",
        "text/plain" => "txt",
        _ => return None,
    })
}

/// Token bucket shared by every native download.
#[derive(Debug, Default)]
pub struct Limiter {
    rate: AtomicU64,
    next_free: Mutex<Option<Instant>>,
}

impl Limiter {
    pub fn set(&self, bytes_per_second: u64) {
        self.rate.store(bytes_per_second, Ordering::Relaxed);
    }

    pub fn get(&self) -> u64 {
        self.rate.load(Ordering::Relaxed)
    }

    async fn take(&self, bytes: usize) {
        let rate = self.rate.load(Ordering::Relaxed);
        if rate == 0 {
            return;
        }
        let wait = {
            let mut slot = self.next_free.lock().unwrap_or_else(PoisonError::into_inner);
            let now = Instant::now();
            let start = slot.map_or(now, |t| t.max(now));
            *slot = Some(start + Duration::from_secs_f64(bytes as f64 / rate as f64));
            start - now
        };
        tokio::time::sleep(wait).await;
    }
}

pub struct Task<'a> {
    pub client: reqwest::Client,
    pub probe: Probe,
    pub referer: Option<String>,
    pub dir: &'a Path,
    pub connections: usize,
    pub max_size: Option<u64>,
    pub limiter: Arc<Limiter>,
    pub cancel: CancellationToken,
}

#[derive(Serialize, Deserialize)]
struct State {
    size: u64,
    piece: u64,
    validator: Option<String>,
    done: String,
}

struct Shared {
    client: reqwest::Client,
    url: Url,
    referer: Option<String>,
    validator: Option<String>,
    file: Arc<std::fs::File>,
    size: u64,
    piece: u64,
    queue: Mutex<VecDeque<u64>>,
    map: Mutex<Vec<u8>>,
    downloaded: AtomicU64,
    limiter: Arc<Limiter>,
}

impl Shared {
    fn len_of(&self, i: u64) -> u64 {
        self.piece.min(self.size - i * self.piece)
    }
    fn mark(&self, i: u64, c: u8) {
        self.map.lock().unwrap_or_else(PoisonError::into_inner)[i as usize] = c;
    }
    fn map_string(&self) -> String {
        String::from_utf8_lossy(&self.map.lock().unwrap_or_else(PoisonError::into_inner)).into_owned()
    }
}

/// Downloads into `task.dir` and returns the finished file.
pub async fn download(task: Task<'_>, mut report: impl FnMut(Progress)) -> Result<PathBuf> {
    if let (Some(max), Some(size)) = (task.max_size, task.probe.size)
        && size > max
    {
        return Err(Error::download(ErrorCode::TooLarge, "The file is larger than this server allows"));
    }
    tokio::fs::create_dir_all(task.dir).await?;
    let path = task.dir.join(&task.probe.name);
    match task.probe.size {
        Some(size) if task.probe.ranges && size > 0 => segmented(&task, size, &path, &mut report).await?,
        _ => single(&task, &path, &mut report).await?,
    }
    Ok(path)
}

async fn segmented(task: &Task<'_>, size: u64, path: &Path, report: &mut impl FnMut(Progress)) -> Result<()> {
    let part = task.dir.join("file.part");
    let state_path = task.dir.join("state.json");
    let piece = MIN_PIECE.max(size.div_ceil(MAX_PIECES));
    let count = size.div_ceil(piece);

    // Without a validator we cannot tell whether the remote file changed.
    let saved = tokio::fs::read(&state_path).await.ok().and_then(|b| serde_json::from_slice::<State>(&b).ok()).filter(|s| {
        s.size == size && s.piece == piece && s.done.len() as u64 == count && s.validator.is_some() && s.validator == task.probe.validator
    });
    let part_ok = tokio::fs::metadata(&part).await.is_ok_and(|m| m.len() == size);
    let map: Vec<u8> = match saved {
        Some(s) if part_ok => s.done.bytes().map(|b| if b == b'#' { b'#' } else { b'.' }).collect(),
        _ => vec![b'.'; count as usize],
    };
    let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&part)?;
    file.set_len(size)?;

    let pending: VecDeque<u64> = (0..count).filter(|i| map[*i as usize] != b'#').collect();
    let shared = Arc::new(Shared {
        client: task.client.clone(),
        url: task.probe.url.clone(),
        referer: task.referer.clone(),
        validator: task.probe.validator.clone(),
        file: Arc::new(file),
        size,
        piece,
        downloaded: AtomicU64::new(0),
        queue: Mutex::new(pending),
        map: Mutex::new(map),
        limiter: task.limiter.clone(),
    });
    let stored: u64 =
        (0..count).filter(|i| shared.map.lock().unwrap_or_else(PoisonError::into_inner)[*i as usize] == b'#').map(|i| shared.len_of(i)).sum();
    shared.downloaded.store(stored, Ordering::Relaxed);

    let mut workers = JoinSet::new();
    for _ in 0..task.connections.clamp(1, 32).min(count as usize) {
        workers.spawn(worker(shared.clone()));
    }

    let mut meter = Meter::new(stored);
    let mut tick = tokio::time::interval(Duration::from_millis(250));
    let mut ticks = 0u32;
    let outcome = loop {
        tokio::select! {
            () = task.cancel.cancelled() => break Err(Error::Canceled),
            done = workers.join_next() => match done {
                None => break Ok(()),
                Some(Ok(Ok(()))) => {}
                Some(Ok(Err(e))) => break Err(e),
                Some(Err(e)) => break Err(Error::Io(std::io::Error::other(e))),
            },
            _ = tick.tick() => {
                ticks += 1;
                let got = shared.downloaded.load(Ordering::Relaxed);
                report(meter.progress(got, Some(size), Some(shared.map_string())));
                if ticks.is_multiple_of(8) {
                    save_state(&state_path, &shared).await;
                }
            }
        }
    };
    workers.shutdown().await;
    if let Err(e) = outcome {
        save_state(&state_path, &shared).await;
        return Err(e);
    }
    let file = shared.file.clone();
    tokio::task::spawn_blocking(move || file.sync_all()).await.map_err(std::io::Error::other)??;
    tokio::fs::rename(&part, path).await?;
    let _ = tokio::fs::remove_file(&state_path).await;
    report(meter.progress(size, Some(size), Some(shared.map_string())));
    Ok(())
}

async fn save_state(path: &Path, s: &Shared) {
    let state = State { size: s.size, piece: s.piece, validator: s.validator.clone(), done: s.map_string() };
    if let Ok(json) = serde_json::to_vec(&state)
        && let Err(e) = tokio::fs::write(path, json).await
    {
        tracing::warn!("could not save resume state: {e}");
    }
}

async fn worker(s: Arc<Shared>) -> Result<()> {
    loop {
        let next = s.queue.lock().unwrap_or_else(PoisonError::into_inner).pop_front();
        let Some(i) = next else { return Ok(()) };
        s.mark(i, b'>');
        let mut offset = 0;
        let mut attempt = 0;
        loop {
            let before = offset;
            match fetch_piece(&s, i, &mut offset).await {
                Ok(()) => break,
                Err(e) => {
                    let permanent = matches!(
                        e.code(),
                        ErrorCode::LoginRequired
                            | ErrorCode::Unavailable
                            | ErrorCode::GeoBlocked
                            | ErrorCode::Unknown
                            | ErrorCode::DiskFull
                            | ErrorCode::Blocked
                    );
                    if offset > before {
                        attempt = 0;
                    }
                    attempt += 1;
                    if permanent || attempt > RETRIES {
                        return Err(e);
                    }
                    let base = if e.code() == ErrorCode::RateLimited { 2000 } else { 400 };
                    tokio::time::sleep(Duration::from_millis(base << attempt.min(5))).await;
                }
            }
        }
        s.mark(i, b'#');
    }
}

async fn fetch_piece(s: &Shared, i: u64, offset: &mut u64) -> Result<()> {
    let len = s.len_of(i);
    let start = i * s.piece + *offset;
    let end = i * s.piece + len - 1;
    let res = request(&s.client, &s.url, s.referer.as_deref()).header(header::RANGE, format!("bytes={start}-{end}")).send().await?;
    check_status(res.status())?;
    let range = res.headers().get(header::CONTENT_RANGE).and_then(|v| v.to_str().ok()).and_then(parse_content_range);
    // Compared here rather than through If-Range: some large sites send ETags
    // that are not valid in that header and then answer with the whole file.
    let same = match (&s.validator, validator(res.headers())) {
        (Some(a), Some(b)) => *a == b,
        _ => true,
    };
    if !same || res.status() != 206 || range != Some((start, Some(s.size))) {
        return Err(Error::download(ErrorCode::Unknown, "The file changed on the server while downloading. Start it again."));
    }

    let mut stream = res.bytes_stream();
    let mut buf = Vec::with_capacity(WRITE_CHUNK + 32 * 1024);
    loop {
        let chunk = stream.next().await.transpose()?;
        let end_of_stream = chunk.is_none();
        if let Some(c) = chunk {
            s.limiter.take(c.len()).await;
            buf.extend_from_slice(&c);
        }
        if *offset + buf.len() as u64 > len {
            return Err(Error::download(ErrorCode::Unknown, "The server sent more data than it promised"));
        }
        if !buf.is_empty() && (end_of_stream || buf.len() >= WRITE_CHUNK) {
            let file = s.file.clone();
            let at = i * s.piece + *offset;
            let n = buf.len() as u64;
            buf = tokio::task::spawn_blocking(move || write_at(&file, &buf, at).map(|()| buf)).await.map_err(std::io::Error::other)??;
            buf.clear();
            *offset += n;
            s.downloaded.fetch_add(n, Ordering::Relaxed);
        }
        if end_of_stream {
            break;
        }
    }
    if *offset < len {
        return Err(Error::download(ErrorCode::Network, "The connection closed early"));
    }
    Ok(())
}

#[cfg(unix)]
fn write_at(f: &std::fs::File, buf: &[u8], at: u64) -> std::io::Result<()> {
    std::os::unix::fs::FileExt::write_all_at(f, buf, at)
}

#[cfg(windows)]
fn write_at(f: &std::fs::File, mut buf: &[u8], mut at: u64) -> std::io::Result<()> {
    while !buf.is_empty() {
        let n = std::os::windows::fs::FileExt::seek_write(f, buf, at)?;
        buf = &buf[n..];
        at += n as u64;
    }
    Ok(())
}

async fn single(task: &Task<'_>, path: &Path, report: &mut impl FnMut(Progress)) -> Result<()> {
    use tokio::io::AsyncWriteExt;
    let part = task.dir.join("file.part");
    let mut attempt = 0;
    loop {
        let result: Result<()> = async {
            let res = request(&task.client, &task.probe.url, task.referer.as_deref()).send().await?;
            check_status(res.status())?;
            let total = res.content_length();
            let mut out = tokio::io::BufWriter::new(tokio::fs::File::create(&part).await?);
            let mut stream = res.bytes_stream();
            let mut meter = Meter::new(0);
            let mut got = 0u64;
            let mut last = Instant::now();
            loop {
                let chunk = tokio::select! {
                    () = task.cancel.cancelled() => return Err(Error::Canceled),
                    c = stream.next() => c.transpose()?,
                };
                let Some(chunk) = chunk else { break };
                task.limiter.take(chunk.len()).await;
                got += chunk.len() as u64;
                if task.max_size.is_some_and(|m| got > m) {
                    return Err(Error::download(ErrorCode::TooLarge, "The file is larger than this server allows"));
                }
                out.write_all(&chunk).await?;
                if last.elapsed() > Duration::from_millis(250) {
                    last = Instant::now();
                    report(meter.progress(got, total, None));
                }
            }
            if total.is_some_and(|t| t != got) {
                return Err(Error::download(ErrorCode::Network, "The connection closed early"));
            }
            out.flush().await?;
            out.get_ref().sync_all().await?;
            report(meter.progress(got, Some(got), None));
            Ok(())
        }
        .await;
        match result {
            Ok(()) => break,
            Err(e) if e.code() == ErrorCode::Network && attempt < 3 => {
                attempt += 1;
                tokio::select! {
                    () = task.cancel.cancelled() => return Err(Error::Canceled),
                    () = tokio::time::sleep(Duration::from_millis(500 << attempt)) => {}
                }
            }
            Err(e) => return Err(e),
        }
    }
    tokio::fs::rename(&part, path).await?;
    Ok(())
}

/// Smoothed transfer speed.
struct Meter {
    last: Instant,
    bytes: u64,
    speed: Option<f64>,
}

impl Meter {
    fn new(bytes: u64) -> Self {
        Self { last: Instant::now(), bytes, speed: None }
    }

    fn progress(&mut self, downloaded: u64, total: Option<u64>, pieces: Option<String>) -> Progress {
        let dt = self.last.elapsed().as_secs_f64();
        if dt > 0.05 {
            let now = downloaded.saturating_sub(self.bytes) as f64 / dt;
            self.speed = Some(self.speed.map_or(now, |s| s * 0.75 + now * 0.25));
            self.last = Instant::now();
            self.bytes = downloaded;
        }
        let eta = match (self.speed, total) {
            (Some(s), Some(t)) if s > 1.0 => Some((t.saturating_sub(downloaded) as f64 / s).ceil() as u64),
            _ => None,
        };
        Progress { downloaded, total, speed: self.speed, eta, step: None, pieces, live: false }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_headers_and_paths() {
        let u = Url::parse("https://x.com/a/My%20File.pdf?x=1").unwrap();
        assert_eq!(file_name(None, &u, None), "My File.pdf");
        assert_eq!(file_name(Some("attachment; filename=\"b.zip\""), &u, None), "b.zip");
        assert_eq!(file_name(Some("attachment; filename=x; filename*=UTF-8''%E2%82%AC.txt"), &u, None), "€.txt");
        assert!(!file_name(Some("attachment; filename=\"../../../etc/passwd\""), &u, None).contains('/'));
        let u = Url::parse("https://x.com/photo/12345").unwrap();
        assert_eq!(file_name(None, &u, Some("image/jpeg")), "12345.jpg");
    }

    #[test]
    fn a_linked_file_is_asked_for_by_name_and_a_found_one_as_its_page() {
        let (c, u) = (reqwest::Client::new(), Url::parse("https://x.com/a.pdf").unwrap());
        let plain = request(&c, &u, None).build().unwrap();
        assert_eq!(plain.headers()[header::USER_AGENT], crate::net::APP_AGENT);
        let found = request(&c, &u, Some("https://x.com/page")).build().unwrap();
        assert!(found.headers().get(header::USER_AGENT).is_none(), "keeps the client's browser name");
        assert_eq!(found.headers()[header::REFERER], "https://x.com/page");
    }

    #[test]
    fn content_range() {
        assert_eq!(parse_content_range("bytes 5-9/100"), Some((5, Some(100))));
        assert_eq!(parse_content_range("bytes 5-9/*"), Some((5, None)));
        assert_eq!(parse_content_range("items 5-9/100"), None);
    }
}
