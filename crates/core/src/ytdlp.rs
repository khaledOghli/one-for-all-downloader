//! Adapter around the yt-dlp executable: building arguments, reading its
//! metadata, and following its progress.

use crate::error::{ErrorCode, classify};
use crate::model::{
    AudioFormat, Chapter, Collection, CollectionSource, Container, Entry, EntryKind, MediaInfo, Options, Output, Progress, Quality, Resolved,
    Subtitle,
};
use crate::tools::{Tool, Tools};
use crate::{Error, Result, process};
use serde_json::Value;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// Everything about the surroundings a run needs, apart from the job itself.
#[derive(Debug, Clone, Default)]
pub struct Env {
    pub proxy: Option<String>,
    pub cookies_from: Option<String>,
    pub connections: usize,
    pub speed_limit: u64,
    pub max_size: Option<u64>,
    pub max_entries: usize,
    /// Added to the file name, to tell the parts of one video apart.
    pub suffix: String,
    /// Converting costs too much here: take the best file that already plays
    /// everywhere, unless a resolution was asked for.
    pub avoid_convert: bool,
    /// How many ways have been tried already. Later ones ask for less.
    pub fallback: u32,
    /// What `resolve` learned, so the site does not have to be asked twice.
    pub info: Option<std::path::PathBuf>,
    pub number_parts: bool,
    /// Read the page like any other, because the reader made for the site is broken.
    pub generic: bool,
    /// The page a stream was found on; many servers only answer to it.
    pub referer: Option<String>,
    /// Sign-ins from the app's own browser window.
    pub cookies: Option<std::sync::Arc<CookieCopy>>,
}

/// yt-dlp writes cookies back when it ends, so every run gets its own copy.
#[derive(Debug)]
pub struct CookieCopy(pub std::path::PathBuf);

impl Drop for CookieCopy {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn base_command(tools: &Tools, env: &Env) -> Result<tokio::process::Command> {
    let mut cmd = process::command(&tools.require(Tool::YtDlp)?);
    cmd.args(["--ignore-config", "--no-colors", "--encoding", "utf-8", "--no-update"]);
    cmd.env("PYTHONIOENCODING", "utf-8");
    // A self-contained ffmpeg does not know where this system keeps its
    // certificates and would refuse every secure connection.
    if std::env::var_os("SSL_CERT_FILE").is_none()
        && let Some(certificates) = tools.certificates()
    {
        cmd.env("SSL_CERT_FILE", certificates);
    }
    if let Some(p) = tools.find(Tool::Ffmpeg) {
        cmd.arg("--ffmpeg-location").arg(p);
    }
    if let Some(p) = tools.find(Tool::Js) {
        let runtime = if p.file_stem().is_some_and(|s| s == "node") { "node:" } else { "deno:" };
        let mut v = OsString::from(runtime);
        v.push(p);
        cmd.arg("--js-runtimes").arg(v);
    }
    if env.generic {
        cmd.arg("--force-generic-extractor");
    }
    set_cookies(&mut cmd, env);
    set_proxy(&mut cmd, env);
    Ok(cmd)
}

pub(crate) fn set_cookies(cmd: &mut tokio::process::Command, env: &Env) {
    if let Some(b) = &env.cookies_from {
        cmd.args(["--cookies-from-browser", b]);
    } else if let Some(c) = &env.cookies {
        cmd.arg("--cookies").arg(&c.0);
    }
}

/// Through the environment, so credentials do not show up in process lists.
pub(crate) fn set_proxy(cmd: &mut tokio::process::Command, env: &Env) {
    if let Some(p) = &env.proxy {
        for k in ["http_proxy", "https_proxy", "HTTP_PROXY", "HTTPS_PROXY", "all_proxy", "ALL_PROXY"] {
            cmd.env(k, p);
        }
        for k in ["no_proxy", "NO_PROXY"] {
            cmd.env_remove(k);
        }
    }
}

pub async fn resolve(tools: &Tools, env: &Env, target: &str, source: CollectionSource) -> Result<(Resolved, Vec<u8>)> {
    let mut cmd = base_command(tools, env)?;
    cmd.args(["-J", "--flat-playlist", "--no-playlist", "--no-warnings", "--socket-timeout", "20"]);
    cmd.args(["--playlist-end", &env.max_entries.max(1).to_string()]);
    cmd.arg("--").arg(target);
    let (ok, out, err) = process::capture(cmd, Duration::from_secs(90), 64 << 20).await?;
    if !ok || out.is_empty() || out.starts_with(b"null") {
        return Err(classify(&err));
    }
    Ok((parse(&serde_json::from_slice(&out)?, target, source)?, out))
}

fn text(v: &Value, key: &str) -> Option<String> {
    v[key].as_str().filter(|s| !s.is_empty()).map(str::to_string)
}

fn thumbnail(v: &Value) -> Option<String> {
    text(v, "thumbnail")
        .or_else(|| v["thumbnails"].as_array().and_then(|t| t.iter().rev().find_map(|t| text(t, "url"))))
        .filter(|u| u.starts_with("http"))
}

fn site(v: &Value) -> String {
    let raw = text(v, "extractor_key").or_else(|| text(v, "extractor")).unwrap_or_default();
    if matches!(raw.as_str(), "" | "Generic" | "generic" | "HTML5MediaEmbed") {
        return text(v, "webpage_url_domain").unwrap_or_else(|| "Web".into());
    }
    let cut = ["Tab", "Search", "Playlist", "User", "Channel"].iter().fold(raw.as_str(), |s, suffix| s.strip_suffix(suffix).unwrap_or(s));
    match cut {
        "Youtube" => "YouTube",
        "TikTok" => "TikTok",
        "Soundcloud" => "SoundCloud",
        "BiliBili" => "Bilibili",
        "ArchiveOrg" => "Internet Archive",
        "" => &raw,
        s => s,
    }
    .to_string()
}

fn parse(v: &Value, target: &str, source: CollectionSource) -> Result<Resolved> {
    let Some(entries) = v["entries"].as_array() else {
        return Ok(Resolved::Media(parse_media(v, target)));
    };
    let entries: Vec<_> = entries.iter().filter(|e| e.is_object()).collect();
    if let [only] = entries[..]
        && only["formats"].is_array()
        && source != CollectionSource::Search
    {
        return Ok(Resolved::Media(parse_media(only, target)));
    }
    let list: Vec<Entry> = entries
        .iter()
        .enumerate()
        .filter_map(|(i, e)| {
            let full = e["formats"].is_array();
            let url =
                if full { text(v, "webpage_url").or_else(|| text(e, "webpage_url")) } else { text(e, "url").or_else(|| text(e, "webpage_url")) }?;
            url.starts_with("http").then(|| Entry {
                title: text(e, "title").unwrap_or_else(|| url.clone()),
                url,
                kind: EntryKind::Media,
                duration: e["duration"].as_f64(),
                thumbnail: thumbnail(e),
                uploader: text(e, "uploader").or_else(|| text(e, "channel")),
                item: full.then_some(i as u32 + 1),
            })
        })
        .collect();
    if list.is_empty() {
        return Err(Error::download(ErrorCode::Unsupported, "Nothing downloadable was found there"));
    }
    Ok(Resolved::Collection(Collection {
        url: target.to_string(),
        title: text(v, "title").unwrap_or_else(|| "Playlist".into()),
        site: site(v),
        source,
        entries: list,
    }))
}

fn parse_media(v: &Value, target: &str) -> MediaInfo {
    let formats: Vec<&Value> = v["formats"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
    let none = |f: &Value, k: &str| f[k].as_str() == Some("none");
    // Storyboards have neither; a missing codec means "unknown", not "absent".
    let is_video = |f: &Value| !none(f, "vcodec") && f["height"].as_u64().is_some_and(|h| h > 0);
    let is_audio = |f: &Value| !none(f, "acodec") && (f["acodec"].is_string() || f["height"].is_null());
    let size = |f: &Value| f["filesize"].as_u64().or_else(|| f["filesize_approx"].as_f64().map(|n| n as u64));
    let best_audio = formats.iter().filter(|f| none(f, "vcodec") && !none(f, "acodec")).filter_map(|f| size(f)).max();

    let mut by_height: BTreeMap<u32, Quality> = BTreeMap::new();
    for f in formats.iter().filter(|f| is_video(f)) {
        // Portrait video is named after its short side, like everywhere else.
        let (h, w) = (f["height"].as_u64().unwrap_or(0), f["width"].as_u64().unwrap_or(u64::MAX));
        let short = h.min(w) as u32;
        let total = size(f).map(|s| if none(f, "acodec") { s + best_audio.unwrap_or(0) } else { s });
        let q = by_height.entry(short).or_insert(Quality { height: short, fps: 0, hdr: false, size: None });
        q.fps = q.fps.max(f["fps"].as_f64().unwrap_or(0.0).round() as u32);
        q.hdr |= f["dynamic_range"].as_str().is_some_and(|d| d != "SDR");
        q.size = q.size.max(total);
    }
    let has_video = !by_height.is_empty()
        || formats.is_empty()
        || formats.iter().any(|f| !none(f, "vcodec") && (f["vcodec"].is_string() || f["video_ext"].as_str().is_some_and(|e| e != "none")));

    let mut subtitles = subs(&v["subtitles"], false);
    let manual: Vec<String> = subtitles.iter().map(|s| s.lang.clone()).collect();
    subtitles.extend(subs(&v["automatic_captions"], true).into_iter().filter(|s| !manual.contains(&s.lang)));
    let mut audio_languages: Vec<String> = formats.iter().filter(|f| is_audio(f)).filter_map(|f| text(f, "language")).collect();
    audio_languages.sort();
    audio_languages.dedup();

    MediaInfo {
        url: target.to_string(),
        title: text(v, "title").unwrap_or_else(|| "Untitled".into()),
        site: site(v),
        uploader: text(v, "uploader").or_else(|| text(v, "channel")),
        duration: v["duration"].as_f64(),
        thumbnail: thumbnail(v),
        live: v["is_live"].as_bool().unwrap_or(false),
        has_video,
        has_audio: formats.is_empty() || formats.iter().any(|f| !none(f, "acodec")),
        qualities: by_height.into_values().rev().collect(),
        subtitles,
        chapters: v["chapters"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| {
                Some(Chapter { title: text(c, "title").unwrap_or_default(), start: c["start_time"].as_f64()?, end: c["end_time"].as_f64()? })
            })
            .collect(),
        audio_languages,
        preview: preview(&formats),
    }
}

/// A small version a browser can play by itself: one file with picture and
/// sound, else a playlist, else a file with only the picture.
fn preview(formats: &[&Value]) -> Option<String> {
    let has = |f: &Value, k: &str, p: &str| f[k].as_str().is_some_and(|c| c.starts_with(p));
    let rank = |f: &Value| {
        let h = f["height"].as_u64().filter(|h| (100..=800).contains(h))?;
        let sound = !matches!(f["acodec"].as_str(), None | Some("none"));
        let picture = has(f, "vcodec", "avc") || has(f, "vcodec", "h264");
        let kind = match f["protocol"].as_str()? {
            "https" | "http" if picture && sound && f["ext"] == "mp4" => 3,
            "m3u8_native" | "m3u8" if picture && sound => 2,
            "https" | "http" if picture && f["ext"] == "mp4" => 1,
            _ => return None,
        };
        Some((kind, h))
    };
    let best = formats.iter().filter_map(|f| Some((rank(f)?, *f))).max_by_key(|(r, _)| *r)?.1;
    text(best, "url").filter(|u| u.starts_with("http"))
}

fn subs(v: &Value, auto: bool) -> Vec<Subtitle> {
    v.as_object()
        .into_iter()
        .flatten()
        .filter(|(lang, _)| *lang != "live_chat")
        .map(|(lang, tracks)| Subtitle { lang: lang.clone(), name: tracks[0]["name"].as_str().unwrap_or(lang).to_string(), auto })
        .collect()
}

const PROGRESS: &str = "download:@P|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s|%(progress.eta)s|%(progress.fragment_index)s|%(progress.fragment_count)s|%(info.format_id)s";
const POSTPROCESS: &str = "postprocess:@S|%(progress.postprocessor)s|%(progress.status)s";

/// Arguments that depend on the job. Pure, so every option can be tested.
pub fn job_args(o: &Options, env: &Env) -> Result<Vec<String>> {
    let mut a: Vec<String> = Vec::new();
    let mut add = |args: &[&str]| a.extend(args.iter().map(|s| (*s).to_string()));

    match &o.output {
        Output::Video { container, max_height, compatible, .. } => {
            // Last resort: one ready-made file instead of separate streams.
            let spoken = language(o)?.map(|l| format!("bv*+ba[language={l}]/b[language={l}]/")).unwrap_or_default();
            // Under a height limit a format of unknown height, often the bare sound,
            // sorts as small enough and wins; ask for a real picture first.
            let pick = match (env.fallback > 1, max_height.is_some()) {
                (true, _) => "b/bv*+ba",
                (false, true) => "bv*[height>0]+ba/b[height>0]/bv*+ba/b",
                (false, false) => "bv*+ba/b",
            };
            add(&["-f", &format!("{spoken}{pick}")]);
            let mut sort = vec![max_height.map_or_else(|| "res".into(), |h| format!("res:{h}"))];
            if *compatible && env.avoid_convert && max_height.is_none() {
                sort.insert(0, "vcodec:h264".into());
            }
            // Tone-mapped copies exist for most HDR video; taking those beats converting.
            if *compatible {
                sort.push("hdr:SDR".into());
            }
            sort.push("fps".into());
            match container {
                _ if *compatible => sort.extend(["vcodec:h264", "acodec:aac"].map(String::from)),
                Container::Mp4 | Container::Mov | Container::Avi => sort.extend(["vcodec:h264", "acodec:aac"].map(String::from)),
                Container::Webm => sort.push("ext:webm:webm".into()),
                Container::Mkv | Container::Original => {}
            }
            add(&["-S", &sort.join(",")]);
            // Streams are only joined here, into a container that takes anything;
            // `convert` does the rest and checks it.
            if *container != Container::Original {
                add(&["--merge-output-format", "mkv"]);
            }
        }
        Output::Audio { format, .. } => {
            // A source that already has the wanted codec needs no second loss.
            let prefer = match format {
                AudioFormat::M4a | AudioFormat::Aac => "ba[acodec^=mp4a]/ba/b",
                AudioFormat::Opus => "ba[acodec=opus]/ba/b",
                _ => "ba/b",
            };
            // More channels would count as "better", but a song in 5.1 is three times
            // the size and players fold it down anyway.
            let spoken = language(o)?.map(|l| format!("ba[language={l}]/")).unwrap_or_default();
            add(&["-S", "channels:2", "-f", &format!("{spoken}{prefer}")]);
        }
        Output::Gif { start, end, width, fps, .. } => {
            if !(1..=50).contains(fps) || !(*width == 0 || (64..=1920).contains(width)) {
                return Err(Error::invalid("A GIF needs 1 to 50 frames per second and a width of 64 to 1920"));
            }
            check_range(*start, *end)?;
            if end - start > 120.0 {
                return Err(Error::invalid("A GIF can be at most two minutes long"));
            }
            add(&["-f", if *width == 0 { "bv*/b" } else { "bv*[height<=1080]/bv*/b" }, "--force-keyframes-at-cuts"]);
            add(&["--download-sections", &section(*start, *end)]);
        }
        Output::Image { width, every, at, sheet, .. } => {
            if !(*width == 0 || (16..=7680).contains(width)) || !(0.0..=3600.0).contains(every) {
                return Err(Error::invalid("Pictures can be 16 to 7680 wide, and one every hour at most"));
            }
            // The picture is all that matters.
            add(&["-f", if *sheet || *every > 0.0 { "bv*[height<=1080]/b/bv*" } else { "bv*[height<=2160]/b/bv*" }]);
            // One picture needs only the seconds around it.
            if !*sheet && *every <= 0.0 {
                check_range(*at, *at + 2.0)?;
                add(&["--download-sections", &section(*at, *at + 2.0), "--force-keyframes-at-cuts"]);
            }
        }
        Output::Text { .. } => {
            add(&["--skip-download", "--write-subs", "--write-auto-subs", "--convert-subs", "srt"]);
            // What was said, in the language it was said in.
            if o.subtitles.is_empty() {
                add(&["--sub-langs", ".*-orig,en,en-US,en-GB"]);
            }
        }
        // The best there is: the smaller copy is made from it here.
        // Of the best resolution, H.264 and AAC: if nothing can be gained, it is
        // kept as it is and still opens in QuickTime.
        Output::Compress { .. } => add(&["-f", "bv*+ba/b", "-S", "res,fps,vcodec:h264,acodec:aac", "--merge-output-format", "mkv"]),
        Output::Pdf => return Err(Error::invalid("A PDF is made from pictures that are already here")),
        Output::File => return Err(Error::invalid("Plain files do not go through yt-dlp")),
    }

    if !matches!(o.output, Output::Gif { .. }) {
        for c in &o.clips {
            check_range(c.start, c.end)?;
            add(&["--download-sections", &section(c.start, c.end)]);
        }
        if !o.clips.is_empty() {
            add(&["--force-keyframes-at-cuts"]);
        }
        if o.split_chapters && o.clips.is_empty() {
            let number = if env.number_parts { "%(section_number)03d " } else { "" };
            add(&["--split-chapters", "-o", &format!("chapter:%(title).120B - {number}%(section_title).80B.%(ext)s")]);
        }
        if !o.subtitles.is_empty() {
            let ok = |l: &String| !l.is_empty() && l.len() <= 40 && l.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c));
            if !o.subtitles.iter().all(ok) {
                return Err(Error::invalid("That subtitle language is not valid"));
            }
            add(&["--sub-langs", &o.subtitles.join(","), "--convert-subs", "srt"]);
            let is_video = matches!(o.output, Output::Video { .. });
            if is_video && (o.embed_subtitles || o.edit.burn_subtitles) {
                add(&["--embed-subs"]);
            } else {
                add(&["--write-subs"]);
            }
            if o.auto_subtitles {
                add(&["--write-auto-subs"]);
            }
        }
        if o.embed_metadata {
            add(&["--embed-metadata"]);
        }
        if (o.embed_thumbnail || o.save_thumbnail) && env.fallback == 0 {
            add(&["--write-thumbnail"]);
        }
        if o.skip_sponsors {
            add(&["--sponsorblock-remove", "sponsor,selfpromo,interaction"]);
        }
    }

    let name = match o.filename.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => crate::paths::safe_name(n).replace('%', "%%"),
        None => "%(title).150B".into(),
    };
    let prefix = o.index.map(|i| format!("{i:03} - ")).unwrap_or_default();
    add(&["-o", &format!("{prefix}{name}{}.%(ext)s", env.suffix.replace('%', "%%"))]);

    match o.item {
        Some(n) => add(&["--yes-playlist", "--playlist-items", &n.to_string()]),
        None => add(&["--no-playlist"]),
    }
    // Later attempts use one plain connection: slower, but less can go wrong.
    let connections = if env.fallback > 0 { 1 } else { env.connections };
    add(&["-N", &connections.clamp(1, 16).to_string()]);
    if env.fallback > 0 {
        add(&["--force-ipv4", "--extractor-retries", "5"]);
    }
    if env.speed_limit > 0 {
        add(&["--limit-rate", &env.speed_limit.to_string()]);
    }
    if let Some(m) = env.max_size {
        add(&["--max-filesize", &m.to_string()]);
    }
    Ok(a)
}

/// The stream an interrupted download was saving, while a part of it is still there.
fn kept_format(work: &Path) -> Option<String> {
    let started = std::fs::read_dir(work.join("tmp")).into_iter().flatten().flatten().any(|e| e.path().is_file());
    let text = std::fs::read_to_string(work.join(".format")).ok().filter(|_| started)?;
    let last = text.lines().map(str::trim).rfind(|l| !l.is_empty())?;
    last.chars().all(|c| c.is_ascii_alphanumeric() || "+-_.".contains(c)).then(|| last.to_string())
}

/// Asks for that stream first and for the usual choice when the site no longer has it.
pub fn pin_format(args: &mut [String], was: &str) {
    if let Some(i) = args.iter().position(|a| a == "-f")
        && let Some(v) = args.get_mut(i + 1)
    {
        *v = format!("{was}/{v}");
    }
}

/// The spoken language asked for, checked because it becomes part of a filter.
fn language(o: &Options) -> Result<Option<&str>> {
    match o.audio_language.as_deref().filter(|l| !l.is_empty()) {
        Some(l) if l.len() > 20 || !l.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c)) => {
            Err(Error::invalid("That audio language is not valid"))
        }
        l => Ok(l),
    }
}

fn section(start: f64, end: f64) -> String {
    format!("*{start:.3}-{end:.3}")
}

fn check_range(start: f64, end: f64) -> Result<()> {
    if start.is_finite() && end.is_finite() && start >= 0.0 && end > start {
        Ok(())
    } else {
        Err(Error::invalid("The end time must come after the start time"))
    }
}

/// Downloads into `work/out`, keeping resumable parts in `work/tmp`. Returns how
/// long the media should be, if the site says so.
pub async fn download(
    tools: &Tools,
    env: &Env,
    url: &str,
    o: &Options,
    work: &Path,
    cancel: &CancellationToken,
    report: impl FnMut(Progress, bool) + Send,
) -> Result<Option<f64>> {
    let mut cmd = base_command(tools, env)?;
    let mut args = job_args(o, env)?;
    // Going on after a stop: the same stream as before, so its part is used. Later
    // attempts are about a stream that did not work, so they choose afresh.
    let pin = work.join(".format");
    match kept_format(work) {
        Some(was) if env.fallback == 0 => pin_format(&mut args, &was),
        Some(_) => {}
        None => {
            let _ = std::fs::remove_file(&pin);
        }
    }
    cmd.args(args);
    cmd.arg("--print-to-file").arg("before_dl:%(format_id)s").arg(&pin);
    if let Some(r) = &env.referer {
        cmd.arg("--add-headers").arg(format!("Referer:{r}"));
    }
    cmd.args(["--newline", "--progress", "--no-quiet", "--no-simulate", "--progress-template", PROGRESS, "--progress-template", POSTPROCESS]);
    cmd.args(["--print", "before_dl:@T|%(filesize,filesize_approx|NA)s|%(duration|NA)s|%(is_live|NA)s"]);
    cmd.args(["--retries", "10", "--fragment-retries", "10", "--socket-timeout", "30", "--abort-on-unavailable-fragments"]);
    cmd.arg("-P").arg(os("home:", &work.join("out"))).arg("-P").arg(os("temp:", &work.join("tmp")));
    match &env.info {
        Some(info) if env.fallback == 0 && o.item.is_none() && !env.generic => {
            cmd.arg("--load-info-json").arg(info);
        }
        _ => {
            cmd.arg("--").arg(url);
        }
    }

    let state = std::sync::Mutex::new((Tracker::default(), report, false));
    let lock = || state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let (ok, err) = {
        let work_tmp = work.join("tmp");
        let full = cancel.child_token();
        let mut run = std::pin::pin!(process::run(cmd, &full, |line| {
            let (tracker, report, too_large) = &mut *lock();
            *too_large |= line.contains("larger than max-filesize");
            if let Some((p, processing)) = tracker.line(line) {
                report(p, processing);
            }
        }));
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        let mut before = 0;
        loop {
            tokio::select! {
                done = &mut run => match done {
                    Err(Error::Canceled) if lock().2 => return Err(too_large()),
                    done => break done?,
                },
                _ = tick.tick() => {
                    let live = lock().0.live;
                    if !live && env.max_size.is_none() {
                        continue;
                    }
                    let size = size_of(&work_tmp).await;
                    // yt-dlp cannot know the size of a stream, and a live one never ends.
                    if env.max_size.is_some_and(|m| size > m) {
                        lock().2 = true;
                        full.cancel();
                    }
                    if !live {
                        continue;
                    }
                    // Nothing is said while a live stream is recorded, but the file grows.
                    let speed = Some(size.saturating_sub(before) as f64);
                    before = size;
                    lock().1(Progress { downloaded: size, speed, live: true, ..Progress::default() }, false);
                }
            }
        }
    };
    let (tracker, _, over) = state.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner);
    if over {
        return Err(too_large());
    }
    if ok { Ok(tracker.duration) } else { Err(classify(&err)) }
}

fn too_large() -> Error {
    Error::download(ErrorCode::TooLarge, "The file is larger than this server allows")
}

/// Everything below a folder of folders.
pub(crate) async fn size_of_all(dir: &Path) -> u64 {
    let mut total = 0;
    if let Ok(mut entries) = tokio::fs::read_dir(dir).await {
        while let Ok(Some(e)) = entries.next_entry().await {
            total += size_of(&e.path()).await;
        }
    }
    total
}

async fn size_of(dir: &Path) -> u64 {
    let mut total = 0;
    if let Ok(mut entries) = tokio::fs::read_dir(dir).await {
        while let Ok(Some(e)) = entries.next_entry().await {
            total += e.metadata().await.map_or(0, |m| m.len());
        }
    }
    total
}

fn os(prefix: &str, p: &Path) -> OsString {
    let mut s = OsString::from(prefix);
    s.push(p);
    s
}

/// Video and audio usually arrive as separate streams; this adds them up so the
/// bar does not jump back to zero halfway.
#[derive(Default)]
struct Tracker {
    expected: Option<u64>,
    finished: u64,
    stream: String,
    current: u64,
    started: bool,
    duration: Option<f64>,
    live: bool,
}

impl Tracker {
    fn line(&mut self, line: &str) -> Option<(Progress, bool)> {
        let mut parts = line.trim().split('|');
        match parts.next()? {
            "@T" => {
                self.expected = num(parts.next()).map(|n| n as u64);
                self.duration = num(parts.next()).or(self.duration);
                self.live |= parts.next().is_some_and(|l| l.trim() == "True");
                None
            }
            "@P" => {
                self.started = true;
                let f: Vec<Option<f64>> = (0..7).map(|_| num(parts.next())).collect();
                let stream = parts.next().unwrap_or_default();
                if stream != self.stream {
                    self.finished += self.current;
                    self.stream = stream.to_string();
                }
                self.current = f[0].unwrap_or(0.0) as u64;
                let stream_total = f[1].or(f[2]).map(|n| n as u64);
                let downloaded = self.finished + self.current;
                let total = match (self.expected, stream_total) {
                    (Some(e), Some(t)) => Some(e.max(self.finished + t)),
                    (Some(e), None) => Some(e),
                    (None, t) => t.map(|t| t + self.finished),
                }
                .filter(|t| *t > 0)
                .map(|t| t.max(downloaded));
                let eta = match (total, f[3]) {
                    (Some(t), Some(s)) if s > 1.0 => Some(((t - downloaded) as f64 / s).ceil() as u64),
                    _ => f[4].map(|e| e as u64),
                };
                let pieces = match (f[5], f[6]) {
                    (Some(i), Some(n)) if n >= 2.0 => Some(piece_map(i as usize, n as usize)),
                    _ => None,
                };
                Some((Progress { downloaded, total, speed: f[3], eta, step: None, pieces, live: self.live }, false))
            }
            "@S" => {
                let name = parts.next()?;
                // Runs before anything is downloaded, so it is not a sign of being nearly done.
                if !self.started && matches!(name, "ThumbnailsConvertor" | "SponsorBlock" | "MetadataParser" | "MoveFiles") {
                    return None;
                }
                (parts.next() == Some("started")).then(|| {
                    let downloaded = self.finished + self.current;
                    let p = Progress { downloaded, total: Some(downloaded), step: Some(step_name(name).into()), live: false, ..Progress::default() };
                    (p, true)
                })
            }
            _ => None,
        }
    }
}

fn num(s: Option<&str>) -> Option<f64> {
    s?.trim().parse().ok().filter(|n: &f64| n.is_finite())
}

fn piece_map(done: usize, count: usize) -> String {
    let cells = count.min(120);
    let filled = (done.min(count) * cells) / count;
    (0..cells)
        .map(|i| {
            if i < filled {
                '#'
            } else if i == filled {
                '>'
            } else {
                '.'
            }
        })
        .collect()
}

fn step_name(pp: &str) -> &'static str {
    match pp {
        "Merger" => "Joining video and audio",
        "ExtractAudio" => "Converting audio",
        "VideoRemuxer" => "Changing container",
        "VideoConvertor" => "Converting video",
        "Metadata" => "Adding details",
        "EmbedThumbnail" | "ThumbnailsConvertor" => "Adding cover",
        "EmbedSubtitle" | "SubtitlesConvertor" => "Adding subtitles",
        "SplitChapters" => "Splitting chapters",
        "ModifyChapters" | "SponsorBlock" => "Removing sponsor segments",
        _ => "Finishing",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Clip;
    use crate::model::Codec;
    use serde_json::json;

    fn args(o: &Options) -> String {
        job_args(o, &Env { connections: 4, ..Env::default() }).unwrap().join(" ")
    }

    #[test]
    fn going_on_asks_for_the_same_stream() {
        let mut a = job_args(&Options::default(), &Env::default()).unwrap();
        let before = a[a.iter().position(|x| x == "-f").unwrap() + 1].clone();
        pin_format(&mut a, "137+140");
        assert_eq!(a[a.iter().position(|x| x == "-f").unwrap() + 1], format!("137+140/{before}"));

        let dir = std::env::temp_dir().join(format!("ofa-pin-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("tmp")).unwrap();
        std::fs::write(dir.join(".format"), "18\n137+140\n").unwrap();
        // Nothing arrived yet: nothing to go on from.
        assert_eq!(kept_format(&dir), None);
        std::fs::write(dir.join("tmp").join("v.f137.mp4.part"), b"x").unwrap();
        assert_eq!(kept_format(&dir).as_deref(), Some("137+140"));
        std::fs::write(dir.join(".format"), "137 --exec x\n").unwrap();
        assert_eq!(kept_format(&dir), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn video_options() {
        let a = args(&Options {
            output: Output::Video { container: Container::Mp4, max_height: Some(1080), compatible: false, codec: Codec::Auto },
            ..Options::default()
        });
        assert!(a.contains("-S res:1080,fps,vcodec:h264,acodec:aac") && a.contains("--merge-output-format mkv"), "{a}");
        // A cap must not let an unlabelled sound-only format pass as the smallest video.
        assert!(a.contains("-f bv*[height>0]+ba/b[height>0]/bv*+ba/b"), "{a}");
        let a = args(&Options {
            output: Output::Video { container: Container::Mkv, max_height: None, compatible: true, codec: Codec::Auto },
            ..Options::default()
        });
        assert!(a.contains("-S res,hdr:SDR,fps,vcodec:h264,acodec:aac"), "{a}");
    }

    #[test]
    fn audio_takes_the_matching_codec_and_fallbacks_ask_for_less() {
        let o = Options { output: Output::Audio { format: AudioFormat::M4a, bitrate: None }, ..Options::default() };
        assert!(args(&o).contains("ba[acodec^=mp4a]/ba/b"));
        let last = job_args(&Options { embed_thumbnail: true, ..Options::default() }, &Env { connections: 8, fallback: 2, ..Env::default() })
            .unwrap()
            .join(" ");
        assert!(last.contains("-f b/bv*+ba") && last.contains("-N 1") && !last.contains("thumbnail"), "{last}");
    }

    #[test]
    fn clips_and_names() {
        let a = args(&Options {
            clips: vec![Clip { start: 1.0, end: 2.5, name: None }, Clip { start: 3.0, end: 4.0, name: None }],
            filename: Some("../100% mine".into()),
            index: Some(7),
            ..Options::default()
        });
        assert!(a.contains("*1.000-2.500") && a.contains("--force-keyframes-at-cuts"), "{a}");
        assert!(a.contains("007 - _100%% mine.%(ext)s"), "{a}");
    }

    #[test]
    fn rejects_bad_input() {
        let bad = [
            Options { clips: vec![Clip { start: 5.0, end: 1.0, name: None }], ..Options::default() },
            Options { clips: vec![Clip { start: 0.0, end: f64::INFINITY, name: None }], ..Options::default() },
            Options { subtitles: vec!["en --exec rm".into()], ..Options::default() },
            Options { output: Output::Gif { start: 0.0, end: 500.0, fps: 15, width: 480, repeat: true, webp: false }, ..Options::default() },
            Options { output: Output::Gif { start: 0.0, end: 5.0, fps: 500, width: 480, repeat: true, webp: false }, ..Options::default() },
        ];
        for o in bad {
            assert!(job_args(&o, &Env::default()).is_err(), "{o:?}");
        }
    }

    #[test]
    fn progress_adds_streams_up() {
        let mut t = Tracker::default();
        assert!(t.line("@S|ThumbnailsConvertor|started").is_none());
        assert!(t.line("@T|1000").is_none());
        let (p, _) = t.line("@P|800|800|NA|100|0|NA|NA|137").unwrap();
        assert_eq!((p.downloaded, p.total), (800, Some(1000)));
        let (p, _) = t.line("@P|50|200|NA|100|1|1|4|140").unwrap();
        assert_eq!((p.downloaded, p.total, p.eta), (850, Some(1000), Some(2)));
        assert_eq!(p.pieces.as_deref(), Some("#>.."));
        let (p, processing) = t.line("@S|Merger|started").unwrap();
        assert!(processing && p.step.as_deref() == Some("Joining video and audio"));
        assert!(t.line("[youtube] something else").is_none());
    }

    #[test]
    fn media_metadata() {
        let v = json!({"title": "T", "extractor_key": "Youtube", "duration": 60, "formats": [
            {"format_id": "sb", "vcodec": "none", "acodec": "none", "height": 90},
            {"vcodec": "none", "acodec": "opus", "filesize": 10},
            {"vcodec": "vp9", "acodec": "none", "height": 1080, "width": 1920, "fps": 59.94, "filesize": 100},
            {"vcodec": "av01", "acodec": "none", "height": 1280, "width": 720, "fps": 30, "dynamic_range": "HDR10"}],
            "subtitles": {"en": [{"name": "English"}], "live_chat": [{}]},
            "automatic_captions": {"en": [{"name": "English"}], "fr": [{"name": "French"}]}});
        let Resolved::Media(m) = parse(&v, "https://x", CollectionSource::Playlist).unwrap() else { panic!() };
        assert_eq!(m.site, "YouTube");
        let q: Vec<_> = m.qualities.iter().map(|q| (q.height, q.fps, q.hdr, q.size)).collect();
        assert_eq!(q, [(1080, 60, false, Some(110)), (720, 30, true, None)]);
        assert_eq!(m.subtitles.iter().map(|s| (s.lang.as_str(), s.auto)).collect::<Vec<_>>(), [("en", false), ("fr", true)]);
    }

    #[test]
    fn playlists_and_single_entry_playlists() {
        let v = json!({"title": "P", "extractor_key": "YoutubeTab", "entries": [{"url": "https://a", "title": "A"}, null, {"url": "https://b"}]});
        let Resolved::Collection(c) = parse(&v, "https://x", CollectionSource::Playlist).unwrap() else { panic!() };
        assert_eq!((c.site.as_str(), c.entries.len(), c.entries[1].title.as_str()), ("YouTube", 2, "https://b"));
        let v = json!({"entries": [{"title": "Only", "formats": []}]});
        assert!(matches!(parse(&v, "https://x", CollectionSource::Playlist).unwrap(), Resolved::Media(_)));
    }
}
