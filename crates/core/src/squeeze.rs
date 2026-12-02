//! Making a video smaller while it still looks the same.
//!
//! Nothing here is read off a table. A few seconds from across the video are
//! encoded at one setting and compared with the original by VMAF, the measure
//! streaming services use (SSIM where this ffmpeg has no VMAF). A search finds
//! the strongest setting that still reaches the chosen level, and only then is
//! the whole video encoded, once.
//!
//! With a size to fit, the bitrate follows from the size. Which resolution looks
//! best at that bitrate depends on the video, so the likely ones are each tried
//! on the same seconds and the best-looking one wins (per-title encoding). Two
//! passes then make the file land on the size.

use crate::convert::{FORMATS, Gpu, Media, ffmpeg_failed, gpu, input_arg, probe};
use crate::error::ErrorCode;
use crate::model::{Codec, Output, Progress, Squeeze};
use crate::tools::{Tool, Tools};
use crate::{Error, Result, process};
use std::path::{Path, PathBuf};
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

/// What was made, and what a person would like to know about it.
#[derive(Debug)]
pub struct Squeezed {
    pub path: PathBuf,
    pub media: Media,
    pub note: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Engine {
    X265,
    X264,
    Av1,
    Chip(Gpu),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Speed {
    Quick,
    Normal,
    Thorough,
}

#[derive(Debug, Clone, Copy)]
enum Rate {
    /// Constant quality, the encoder's own scale.
    Quality(f64),
    /// Kilobits a second; pass 0 is a single pass.
    Bits { kbps: u64, pass: u8 },
}

/// The setting searched over.
struct Knob {
    lo: f64,
    hi: f64,
    step: f64,
    /// Higher keeps more (VideoToolbox); for the others, lower does.
    up: bool,
    /// Finer than this makes no visible difference.
    grain: f64,
}

impl Engine {
    fn knob(self) -> Knob {
        match self {
            Self::X265 => Knob { lo: 14.0, hi: 38.0, step: 3.0, up: false, grain: 0.5 },
            Self::X264 => Knob { lo: 14.0, hi: 36.0, step: 3.0, up: false, grain: 0.5 },
            Self::Av1 => Knob { lo: 18.0, hi: 56.0, step: 5.0, up: false, grain: 1.0 },
            Self::Chip(Gpu::VideoToolbox) => Knob { lo: 25.0, hi: 85.0, step: 6.0, up: true, grain: 1.0 },
            Self::Chip(_) => Knob { lo: 16.0, hi: 42.0, step: 3.0, up: false, grain: 1.0 },
        }
    }

    /// Where the search starts: usually within a step of the answer.
    fn first(self, level: Squeeze) -> f64 {
        let i = level as usize;
        match self {
            Self::X265 => [22.0, 25.0, 28.0, 31.0][i],
            Self::X264 => [20.0, 23.0, 26.0, 29.0][i],
            Self::Av1 => [28.0, 33.0, 38.0, 44.0][i],
            Self::Chip(Gpu::VideoToolbox) => [72.0, 64.0, 56.0, 48.0][i],
            Self::Chip(_) => [22.0, 26.0, 30.0, 34.0][i],
        }
    }

    /// Bits a pixel below which a size is not worth trying: it would look
    /// worse than a smaller picture for certain. Measured on real video:
    /// H.265 at 1080p60 still scores well at 0.007.
    fn hopeless(self) -> f64 {
        match self {
            Self::X264 => 0.009,
            Self::Av1 => 0.004,
            _ => 0.005,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::X264 => "H.264",
            Self::Av1 => "AV1",
            _ => "H.265",
        }
    }

    fn args(self, rate: Rate, ten: bool, speed: Speed) -> Vec<String> {
        let pick = |p: [&'static str; 3]| match speed {
            Speed::Quick => p[0],
            Speed::Normal => p[1],
            Speed::Thorough => p[2],
        };
        let whole = |v: f64| format!("{}", v.round() as i64);
        let mut a: Vec<String> = Vec::new();
        let mut add = |x: &[&str]| a.extend(x.iter().map(|s| (*s).to_string()));
        match self {
            // A size can only be landed on in software.
            Self::Chip(_) if matches!(rate, Rate::Bits { .. }) => return Self::X265.args(rate, ten, speed),
            Self::X265 => {
                add(&["-c:v:0", "libx265", "-preset", pick(["faster", "medium", "slow"])]);
                // aq-mode 3 keeps dark scenes from turning into blocks.
                let mut params = "log-level=error:aq-mode=3".to_string();
                match rate {
                    Rate::Quality(v) => add(&["-crf", &format!("{v:.1}")]),
                    Rate::Bits { kbps, pass } => {
                        add(&["-b:v:0", &format!("{kbps}k")]);
                        // Relative: a Windows path has a colon, which this list uses.
                        if pass > 0 {
                            params.push_str(&format!(":pass={pass}:stats=x265.log"));
                        }
                    }
                }
                add(&["-x265-params", &params, "-tag:v:0", "hvc1", "-pix_fmt:v:0", if ten { "yuv420p10le" } else { "yuv420p" }]);
            }
            Self::X264 => {
                add(&["-c:v:0", "libx264", "-preset", pick(["fast", "slow", "slower"]), "-aq-mode", "3", "-pix_fmt:v:0", "yuv420p"]);
                match rate {
                    Rate::Quality(v) => add(&["-crf", &format!("{v:.1}")]),
                    Rate::Bits { kbps, pass } => {
                        add(&["-b:v:0", &format!("{kbps}k")]);
                        if pass > 0 {
                            add(&["-pass", &pass.to_string(), "-passlogfile", "x264"]);
                        }
                    }
                }
            }
            Self::Av1 => {
                // Ten bits compress better in AV1 even for eight-bit sources.
                add(&["-c:v:0", "libsvtav1", "-preset", pick(["8", "6", "4"]), "-pix_fmt:v:0", "yuv420p10le"]);
                match rate {
                    Rate::Quality(v) => add(&["-crf", &whole(v)]),
                    Rate::Bits { kbps, .. } => add(&["-b:v:0", &format!("{kbps}k")]),
                }
            }
            Self::Chip(chip) => {
                let Rate::Quality(v) = rate else { unreachable!("handled above") };
                let q = whole(v);
                match chip {
                    Gpu::VideoToolbox => add(&["-c:v:0", "hevc_videotoolbox", "-q:v:0", &q, "-profile:v:0", if ten { "main10" } else { "main" }]),
                    Gpu::Nvenc => add(&["-c:v:0", "hevc_nvenc", "-preset", "p6", "-rc", "vbr", "-cq", &q, "-b:v:0", "0"]),
                    Gpu::Qsv => add(&["-c:v:0", "hevc_qsv", "-global_quality", &q]),
                    Gpu::Amf | Gpu::None => add(&["-c:v:0", "hevc_amf", "-rc", "cqp", "-qp_i", &q, "-qp_p", &whole(v + 2.0)]),
                }
                add(&["-tag:v:0", "hvc1", "-pix_fmt:v:0", if ten { "p010le" } else { "yuv420p" }]);
            }
        }
        a
    }
}

/// The lowest score each level accepts. VMAF: 100 is identical, and from about
/// 93 most people see no difference at a normal distance. SSIM is in decibels.
fn target(level: Squeeze, vmaf: bool) -> f64 {
    let i = level as usize;
    if vmaf { [95.0, 93.0, 89.0, 84.0][i] } else { [19.0, 17.0, 15.0, 13.0][i] }
}

/// Sound: kbps for each level, when it has to be made again.
fn sound_cap(level: Squeeze) -> u64 {
    [192, 128, 96, 64][level as usize]
}

/// The moments that stand for the whole: spread out, so a dark start or a busy
/// end does not decide alone. A short video is measured whole.
fn spans(duration: f64, short: u32) -> Vec<(f64, f64)> {
    let (n, len) = match short {
        0..=1080 => (6, 3.0),
        1081..=1440 => (5, 2.5),
        _ => (4, 2.0),
    };
    if duration <= f64::from(n) * len * 1.5 {
        return vec![(0.0, duration)];
    }
    (0..n).map(|i| ((duration * (f64::from(i) + 0.5) / f64::from(n) - len / 2.0).max(0.0), len)).collect()
}

/// Short side to make, when it is to be smaller. Works whichever way the
/// picture is turned.
fn scale_to(short: Option<u32>) -> String {
    match short {
        Some(h) => format!("scale='if(gte(iw,ih),-2,{h})':'if(gte(iw,ih),{h},-2)':flags=lanczos"),
        None => "scale=trunc(iw/2)*2:trunc(ih/2)*2".into(),
    }
}

fn base(tools: &Tools, work: &Path) -> Result<Command> {
    let mut cmd = process::command(&tools.require(Tool::Ffmpeg)?);
    cmd.current_dir(work);
    cmd.args(["-hide_banner", "-nostdin", "-y", "-protocol_whitelist", "file,pipe", "-format_whitelist", FORMATS]);
    Ok(cmd)
}

/// Reads a score off ffmpeg's last words.
fn score(err: &str, vmaf: bool) -> Option<f64> {
    if vmaf {
        let at = err.rfind("VMAF score:")?;
        err[at + 11..].split_whitespace().next()?.parse().ok()
    } else {
        let at = err.rfind("All:")?;
        let s: f64 = err[at + 4..].split_whitespace().next()?.parse().ok()?;
        Some(-10.0 * (1.0 - s).max(1e-6).log10())
    }
}

struct Run<'a> {
    tools: &'a Tools,
    input: &'a Path,
    work: &'a Path,
    m: &'a Media,
    e: Engine,
    ten: bool,
    speed: Speed,
    spans: Vec<(f64, f64)>,
    vmaf: bool,
    cancel: &'a CancellationToken,
}

impl Run<'_> {
    fn seconds(&self) -> f64 {
        self.spans.iter().map(|s| s.1).sum::<f64>().max(0.1)
    }

    /// The chosen moments, one input each, joined into `[label]`.
    fn moments(&self, cmd: &mut Command, first: usize, label: &str) -> String {
        let mut graph = String::new();
        for (i, (at, len)) in self.spans.iter().enumerate() {
            cmd.args(["-ss", &format!("{at:.3}"), "-t", &format!("{len:.3}"), "-i"]).arg(input_arg(self.input));
            graph.push_str(&format!("[{}:{}]setpts=PTS-STARTPTS[p{first}_{i}];", first + i, self.m.video_index));
        }
        for i in 0..self.spans.len() {
            graph.push_str(&format!("[p{first}_{i}]"));
        }
        graph.push_str(&format!("concat=n={}:v=1:a=0[{label}]", self.spans.len()));
        graph
    }

    /// Encodes the moments one way; how good it looks, and how many bytes a second.
    async fn trial(&self, rate: Rate, short: Option<u32>) -> Result<(f64, f64)> {
        let made = self.work.join("trial.mkv");
        let mut cmd = base(self.tools, self.work)?;
        cmd.args(["-loglevel", "error"]);
        let graph = format!("{};[s]{}[o]", self.moments(&mut cmd, 0, "s"), scale_to(short));
        cmd.args(["-filter_complex", &graph, "-map", "[o]", "-an", "-sn", "-fps_mode", "passthrough"]);
        cmd.args(self.e.args(rate, self.ten, self.speed)).arg(&made);
        let (ok, err) = process::run(cmd, self.cancel, |_| {}).await?;
        if !ok {
            return Err(ffmpeg_failed("The video could not be compressed", &err));
        }
        let bytes = tokio::fs::metadata(&made).await?.len() as f64;

        // Compared at most at 1080p, as VMAF's model expects, both the same way.
        let (w, h) = (self.m.width.max(2), self.m.height.max(2));
        let k = (1920.0 / f64::from(w.max(h))).min(1080.0 / f64::from(w.min(h))).min(1.0);
        let even = |n: u32| ((f64::from(n) * k).round() as u32).max(2) & !1;
        let fit = format!("scale={}:{}:flags=bicubic,format=yuv420p,settb=1/25,setpts=N", even(w), even(h));
        let mut cmd = base(self.tools, self.work)?;
        cmd.args(["-loglevel", "info", "-nostats", "-i"]).arg(&made);
        let threads = std::thread::available_parallelism().map_or(4, std::num::NonZero::get).min(16);
        let metric = if self.vmaf { format!("libvmaf=n_threads={threads}") } else { "ssim".into() };
        let graph = format!("[0:v:0]{fit}[d];{};[r0]{fit}[r];[d][r]{metric}", self.moments(&mut cmd, 1, "r0"));
        cmd.args(["-filter_complex", &graph, "-f", "null", "-"]);
        let (ok, err) = process::run(cmd, self.cancel, |_| {}).await?;
        let _ = tokio::fs::remove_file(&made).await;
        match score(&err, self.vmaf) {
            Some(s) if ok => Ok((s, bytes / self.seconds())),
            _ => Err(ffmpeg_failed("The quality could not be measured", &err)),
        }
    }

    /// The strongest setting that still reaches `goal`; with its score and bytes a second.
    async fn search(&self, level: Squeeze, goal: f64, report: &mut impl FnMut(Progress)) -> Result<(f64, f64, f64)> {
        let k = self.e.knob();
        // In "c", larger always means smaller files.
        let c_of = |q: f64| if k.up { -q } else { q };
        let (low, high) = if k.up { (-k.hi, -k.lo) } else { (k.lo, k.hi) };
        let snap = |c: f64| ((c / k.grain).round() * k.grain).clamp(low, high);
        let mut tried: Vec<(f64, f64, f64)> = Vec::new();
        let mut c = c_of(self.e.first(level));
        for round in 1..=7 {
            report(Progress { step: Some(format!("Measuring quality ({round})")), ..Progress::default() });
            let (s, rate) = self.trial(Rate::Quality(c_of(c)), None).await?;
            tracing::info!("setting {:.1}: score {s:.2}, {:.0} kB/s", c_of(c), rate / 1000.0);
            tried.push((c, s, rate));
            let pass = tried.iter().filter(|t| t.1 >= goal).max_by(|a, b| a.0.total_cmp(&b.0));
            let fail = tried.iter().filter(|t| t.1 < goal).min_by(|a, b| a.0.total_cmp(&b.0));
            let next = match (pass, fail) {
                (Some(p), Some(f)) => {
                    if f.0 - p.0 <= k.grain * 1.01 {
                        break;
                    }
                    // Scores fall about evenly with the setting over a short stretch.
                    let t = ((p.1 - goal) / (p.1 - f.1).max(1e-6)).clamp(0.15, 0.85);
                    snap(p.0 + (f.0 - p.0) * t)
                }
                (Some(p), None) if p.0 < high => snap(p.0 + k.step * if p.1 - goal > 3.0 { 2.0 } else { 1.0 }),
                (None, Some(f)) if f.0 > low => snap(f.0 - k.step * if goal - f.1 > 3.0 { 2.0 } else { 1.0 }),
                _ => break,
            };
            if tried.iter().any(|t| (t.0 - next).abs() < k.grain / 2.0) {
                break;
            }
            c = next;
        }
        let best = tried.iter().filter(|t| t.1 >= goal).max_by(|a, b| a.0.total_cmp(&b.0));
        // Never reached: the best-looking setting tried.
        let best = best.or_else(|| tried.iter().min_by(|a, b| a.0.total_cmp(&b.0))).copied().ok_or_else(|| Error::invalid("Nothing was measured"))?;
        Ok((c_of(best.0), best.1, best.2))
    }

    /// The whole video, with progress.
    #[allow(clippy::too_many_arguments)]
    async fn encode(&self, rate: Rate, filter: &str, sound: &[String], out: &Path, step: &str, report: &mut impl FnMut(Progress)) -> Result<()> {
        let first_pass = matches!(rate, Rate::Bits { pass: 1, .. });
        let mut cmd = base(self.tools, self.work)?;
        cmd.args(["-loglevel", "error", "-nostats", "-progress", "pipe:1", "-i"]).arg(input_arg(self.input));
        cmd.args(["-map", &format!("0:{}", self.m.video_index)]);
        if !first_pass {
            if let Some(c) = self.m.cover {
                cmd.args(["-map", &format!("0:{c}"), "-c:v:1", "copy", "-disposition:v:1", "attached_pic"]);
            }
            cmd.args(["-map", "0:a?"]).args(sound);
            if self.m.text_subtitles > 0 {
                cmd.args(["-map", "0:s?", "-c:s", "mov_text"]);
            }
            cmd.args(["-map_metadata", "0", "-map_chapters", "0"]);
        }
        cmd.args(["-filter:v:0", filter]).args(self.e.args(rate, self.ten, self.speed));
        if first_pass {
            cmd.args(["-an", "-sn", "-f", "null", "-"]);
        } else {
            cmd.args(["-movflags", "+faststart", "-max_muxing_queue_size", "4096"]).arg(input_arg(out));
        }
        let length = self.m.duration.max(0.1);
        let mut speed = 1.0;
        let (ok, err) = process::run(cmd, self.cancel, |line| {
            if let Some(s) = line.strip_prefix("speed=") {
                speed = s.trim().trim_end_matches('x').parse().unwrap_or(speed);
            } else if let Some(us) = line.strip_prefix("out_time_us=").and_then(|v| v.trim().parse::<f64>().ok()) {
                let done = (us / 1e6).clamp(0.0, length);
                report(Progress {
                    downloaded: (done * 1000.0) as u64,
                    total: Some((length * 1000.0) as u64),
                    eta: (speed > 0.0).then(|| ((length - done) / speed).ceil() as u64),
                    step: Some(step.into()),
                    ..Progress::default()
                });
            }
        })
        .await?;
        if ok {
            return Ok(());
        }
        let _ = tokio::fs::remove_file(out).await;
        Err(ffmpeg_failed("The video could not be compressed", &err))
    }
}

/// Said when a file one already has cannot be made smaller at that level.
pub const LEAN: &str = "This video is already compressed about as far as it goes at that level. Choose a stronger level, or a size.";

/// Makes `input` smaller as `output` asks, into `dir`. A size limit, if any, is kept.
/// `None`: it is as small as it goes at that level already (and fits, if a size was
/// asked for); a larger "smaller" copy would help nobody.
#[allow(clippy::too_many_arguments)]
pub async fn compress(
    tools: &Tools,
    input: &Path,
    dir: &Path,
    stem: &str,
    output: &Output,
    max_bytes: Option<u64>,
    work: &Path,
    cancel: &CancellationToken,
    report: &mut impl FnMut(Progress),
) -> Result<Option<Squeezed>> {
    let Output::Compress { level, codec, everywhere, fast } = *output else {
        return Err(Error::invalid("Choose how much to compress"));
    };
    report(Progress { step: Some("Looking at the video".into()), ..Progress::default() });
    let m = probe(tools, input).await?;
    if m.video.is_none() || m.still {
        return Err(Error::invalid("That file has no video to compress"));
    }
    if m.duration <= 0.0 {
        return Err(Error::invalid("The length of that video is unknown, so it cannot be measured"));
    }
    // HDR in H.264 would turn grey on most players.
    let e = match codec {
        Codec::Av1 => Engine::Av1,
        _ if everywhere && !m.hdr => Engine::X264,
        _ if fast && max_bytes.is_none() => match gpu(tools).await {
            Gpu::None => Engine::X265,
            chip => Engine::Chip(chip),
        },
        _ => Engine::X265,
    };
    let speed = match (fast, level) {
        (true, _) => Speed::Quick,
        (false, Squeeze::Smallest) => Speed::Thorough,
        _ => Speed::Normal,
    };
    let short = m.width.min(m.height);
    let vmaf = tools.ffmpeg_can("libvmaf").await;
    let run = Run {
        tools,
        input,
        work,
        m: &m,
        e,
        ten: (e != Engine::X264 && (m.ten_bit || m.hdr) && !m.odd_chroma) || e == Engine::Av1,
        speed,
        spans: spans(m.duration, short),
        vmaf,
        cancel,
    };
    let out = dir.join(format!("{stem}.mp4"));
    let plain = scale_to(None);
    let metric = if vmaf { "VMAF" } else { "SSIM" };
    let unit = if vmaf { "of 100" } else { "dB" };

    let fits = max_bytes.is_none_or(|max| m.size > 0 && m.size <= max);
    let mut made = None;
    if fits {
        // Samples run about a third of a point above the whole; aim that much higher.
        let goal = target(level, vmaf)
            + if !vmaf {
                0.1
            } else if e == Engine::Av1 {
                0.7
            } else {
                0.4
            };
        let (q, s, rate) = run.search(level, goal, report).await?;
        let (sound, sound_kbps) = sound_args(&m, level, None);
        // The sound as it will be written, not as it was.
        let guess = (rate + sound_kbps as f64 * 125.0) * m.duration;
        if m.size > 0 && guess >= m.size as f64 * 0.97 {
            return Ok(None);
        }
        run.encode(Rate::Quality(q), &plain, &sound, &out, "Compressing", report).await?;
        let media = probe(tools, &out).await?;
        if max_bytes.is_none_or(|max| media.size <= max) {
            made = Some((media, format!("looks {s:.0} {unit} by {metric}, {} {}", media_height(&m, None), e.name())));
        }
    }
    let (media, how) = match made {
        Some(done) => done,
        None => fit_size(&run, level, max_bytes.unwrap_or(u64::MAX), &out, report).await?,
    };
    check(&m, &media)?;
    if m.size > 0 && media.size >= m.size {
        let _ = tokio::fs::remove_file(&out).await;
        return Ok(None);
    }
    let note = if m.size > 0 {
        let saved = 100.0 - media.size as f64 * 100.0 / m.size as f64;
        format!("{saved:.0}% smaller ({} to {}); {how}.", mb(m.size), mb(media.size))
    } else {
        format!("{}; {how}.", mb(media.size))
    };
    Ok(Some(Squeezed { path: out, media, note }))
}

/// Per-title: the resolution that looks best at the bitrate the size allows.
async fn fit_size(run: &Run<'_>, level: Squeeze, max: u64, out: &Path, report: &mut impl FnMut(Progress)) -> Result<(Media, String)> {
    let m = run.m;
    // Software only: it can be made to land on a size.
    let e = match run.e {
        Engine::Chip(_) => Engine::X265,
        e => e,
    };
    let run = Run { e, spans: run.spans.clone(), ..*run };
    let total = max as f64 * 8.0 / 1000.0 / m.duration * 0.97;
    let audio = if m.audio.is_some() { (total / 8.0).clamp(32.0, sound_cap(level) as f64) as u64 } else { 0 };
    let video = (total as u64).saturating_sub(audio);
    if video < 40 {
        return Err(Error::invalid("It is too long to fit into that size. Choose a larger size or keep only a part."));
    }
    let (short, long) = (m.width.min(m.height).max(2), m.width.max(m.height).max(2));
    let fps = if m.fps > 0.0 { m.fps } else { 30.0 };
    let bpp = |h: u32| video as f64 * 1000.0 / (f64::from(h) * f64::from(h) * f64::from(long) / f64::from(short) * fps);
    let sizes: Vec<u32> = std::iter::once(short).chain([2160, 1440, 1080, 720, 540, 480, 360, 240].into_iter().filter(|h| *h < short)).collect();
    // From the largest size that is not hopeless, the next few down; each is measured.
    let top = sizes.iter().position(|h| bpp(*h) >= e.hopeless()).unwrap_or(sizes.len() - 1);
    let around: Vec<u32> = sizes[top..].iter().take(4).copied().collect();
    let mut choice = around[0];
    if around.len() > 1 {
        let mut best = (f64::MIN, choice);
        for (i, h) in around.iter().enumerate() {
            report(Progress { step: Some(format!("Trying {h}p ({} of {})", i + 1, around.len())), ..Progress::default() });
            let (s, _) = run.trial(Rate::Bits { kbps: video, pass: 0 }, (*h < short).then_some(*h)).await?;
            tracing::info!("{h}p at {video} kbps: score {s:.2}");
            // Ties go to more pixels.
            if s > best.0 + 0.5 || (s > best.0 - 0.5 && *h > best.1) {
                best = (best.0.max(s), *h);
            }
        }
        choice = best.1;
    }
    // The frame rate stays: halving it would save bits, but nothing here could
    // measure what that does to the look.
    let filter = scale_to((choice < short).then_some(choice));
    let (sound, _) = sound_args(m, level, Some(audio));
    let two = e != Engine::Av1;
    let mut kbps = video;
    if two {
        run.encode(Rate::Bits { kbps, pass: 1 }, &filter, &sound, out, "First pass", report).await?;
    }
    for _ in 0..3 {
        let rate = Rate::Bits { kbps, pass: if two { 2 } else { 0 } };
        run.encode(rate, &filter, &sound, out, "Compressing", report).await?;
        let made = probe(run.tools, out).await?;
        if made.size <= max {
            let how = format!("{} {} at {} kbps", media_height(m, Some(choice)), e.name(), kbps);
            return Ok((made, how));
        }
        // Encoders treat a bitrate as advice; ask for a little less.
        kbps = (kbps as f64 * max as f64 / made.size as f64 * 0.96) as u64;
    }
    let _ = tokio::fs::remove_file(out).await;
    Err(Error::invalid("It could not be made small enough. Choose a larger size or keep only a part."))
}

/// Sound is copied when it is lean already; otherwise AAC, which plays everywhere.
/// With the kbps it comes to.
fn sound_args(m: &Media, level: Squeeze, kbps: Option<u64>) -> (Vec<String>, u64) {
    if m.audio.is_none() {
        return (Vec::new(), 0);
    }
    let rate = kbps.unwrap_or_else(|| sound_cap(level));
    let have = m.audio_bitrate / 1000;
    let lean = matches!(m.audio.as_deref(), Some("aac" | "mp3")) && !m.odd_audio && m.channels <= 2 && have > 0 && have <= rate + 16;
    if lean && kbps.is_none() {
        return (vec!["-c:a".into(), "copy".into()], have);
    }
    let mut a = vec!["-c:a".to_string(), "aac".into(), "-b:a".into(), format!("{rate}k")];
    if rate < 56 {
        a.extend(["-ac".into(), "1".into()]);
    } else if m.channels > 2 {
        a.extend(["-ac".into(), "2".into()]);
    }
    (a, rate)
}

/// A file that is cut short or lost its sound is no smaller copy of the video.
fn check(source: &Media, made: &Media) -> Result<()> {
    let wrong = |what: &str| Err(Error::download(ErrorCode::Unknown, format!("The compressed video came out {what}")));
    if made.video.is_none() {
        return wrong("without a picture");
    }
    if source.audio.is_some() && made.audio.is_none() {
        return wrong("without sound");
    }
    if (made.duration - source.duration).abs() > 1.5_f64.max(source.duration * 0.02) {
        return wrong("shorter than the original");
    }
    Ok(())
}

fn media_height(m: &Media, short: Option<u32>) -> String {
    format!("{}p", short.unwrap_or_else(|| m.width.min(m.height)))
}

fn mb(bytes: u64) -> String {
    let v = bytes as f64 / 1e6;
    if v >= 10.0 { format!("{v:.0} MB") } else { format!("{v:.1} MB") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moments_are_spread_and_short_videos_whole() {
        assert_eq!(spans(12.0, 1080), vec![(0.0, 12.0)]);
        let s = spans(600.0, 1080);
        assert_eq!(s.len(), 6);
        assert!(s[0].0 > 40.0 && s[5].0 < 560.0 && s.windows(2).all(|w| w[1].0 > w[0].0 + 60.0));
        assert_eq!(spans(600.0, 2160).len(), 4);
    }

    #[test]
    fn scores_are_read() {
        assert_eq!(score("x\n[Parsed_libvmaf_6 @ 0x1] VMAF score: 93.512345\n", true), Some(93.512345));
        let db = score("[Parsed_ssim_4 @ 0x1] SSIM Y:0.99 U:0.99 V:0.99 All:0.990000 (20.0)", false).unwrap();
        assert!((db - 20.0).abs() < 0.01);
        assert_eq!(score("nothing", true), None);
    }

    #[test]
    fn levels_ask_for_less_as_they_go() {
        for vmaf in [true, false] {
            let t: Vec<f64> = [Squeeze::Light, Squeeze::Balanced, Squeeze::Strong, Squeeze::Smallest].map(|l| target(l, vmaf)).to_vec();
            assert!(t.windows(2).all(|w| w[0] > w[1]));
        }
        assert!(Engine::X265.first(Squeeze::Light) < Engine::X265.first(Squeeze::Smallest));
        assert!(Engine::Chip(Gpu::VideoToolbox).first(Squeeze::Light) > Engine::Chip(Gpu::VideoToolbox).first(Squeeze::Smallest));
    }

    #[test]
    fn lean_sound_is_kept_and_surround_folded() {
        let m = Media { audio: Some("aac".into()), audio_bitrate: 128_000, channels: 2, ..Media::default() };
        assert_eq!(sound_args(&m, Squeeze::Balanced, None), (vec!["-c:a".to_string(), "copy".into()], 128));
        assert_eq!(sound_args(&m, Squeeze::Smallest, None).1, 64);
        let six = Media { audio: Some("eac3".into()), channels: 6, ..Media::default() };
        assert!(sound_args(&six, Squeeze::Light, None).0.ends_with(&["-ac".to_string(), "2".into()]));
        assert!(sound_args(&m, Squeeze::Balanced, Some(40)).0.ends_with(&["-ac".to_string(), "1".into()]));
        assert_eq!(sound_args(&Media::default(), Squeeze::Light, None).1, 0);
    }
}
