//! Conversion. Looks at what is inside a file first and does the least work that
//! gives the requested result: copy streams when they fit, re-encode only the
//! ones that do not, and use the graphics chip for video when there is one.

use crate::error::ErrorCode;
use crate::model::{AudioFormat, Clip, Codec, Container, Corner, Edit, Fill, Output, Play, Progress, Shape};
use crate::tools::{Tool, Tools};
use crate::{Error, Result, process};
use serde::Serialize;
use serde_json::Value;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::sync::OnceCell;
use tokio_util::sync::CancellationToken;

/// Real media only. Playlists and the like can name other files on this
/// computer, and a file someone else made must not make ffmpeg read those.
pub(crate) const FORMATS: &str = "3dostr,aac,ac3,aiff,amr,ape,asf,au,av1,avi,caf,dv,eac3,flac,flv,gif,h264,hevc,ivf,m4v,matroska,webm,mov,mp4,m4a,3gp,3g2,mj2,mp3,mpeg,mpegts,mpegvideo,mxf,nut,ogg,rm,srt,tta,vob,w64,wav,webvtt,wtv,wv";

/// The parts of a media file that decide how it has to be converted.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Media {
    pub duration: f64,
    pub size: u64,
    pub video: Option<String>,
    pub width: u32,
    pub height: u32,
    pub ten_bit: bool,
    /// Colour stored in a way only editing software decodes.
    pub odd_chroma: bool,
    pub hdr: bool,
    pub audio: Option<String>,
    /// xHE-AAC: says "aac", but most players are silent.
    pub odd_audio: bool,
    /// Where the picture and the cover are among the streams.
    pub video_index: usize,
    pub cover: Option<usize>,
    /// The picture changes size on the way, as in streams stitched from several
    /// videos. Most players give up where it does.
    pub mixed: bool,
    /// Samples a second, and channels.
    pub rate: u32,
    pub channels: u32,
    /// A picture rather than a video.
    pub still: bool,
    /// Text subtitles only; picture subtitles cannot be carried everywhere.
    pub text_subtitles: usize,
    /// Pictures a second, on average; 0 when unknown.
    pub fps: f64,
    /// Bits a second of the first sound; 0 when unknown.
    pub audio_bitrate: u64,
}

pub async fn probe(tools: &Tools, path: &Path) -> Result<Media> {
    if let Some(kind) = crate::create::still_kind(path) {
        let (width, height) = crate::create::size_of(tools, path, kind).await?;
        return Ok(Media { video: Some(kind.trim_end_matches("_pipe").into()), width, height, still: true, ..Media::default() });
    }
    let ffmpeg = tools.require(Tool::Ffmpeg)?;
    let ffprobe = ffmpeg.with_file_name(format!("ffprobe{}", std::env::consts::EXE_SUFFIX));
    let mut cmd = process::command(&ffprobe);
    cmd.args(["-v", "error", "-protocol_whitelist", "file,pipe", "-format_whitelist", FORMATS, "-show_streams", "-show_format", "-of", "json", "-i"])
        .arg(input_arg(path));
    let (ok, out, err) = process::capture(cmd, Duration::from_secs(30), 4 << 20).await?;
    if !ok {
        tracing::debug!("ffprobe: {err}");
        return Err(Error::download(ErrorCode::Unsupported, "That file is not video or audio this app can read"));
    }
    let media = parse_probe(&serde_json::from_slice(&out)?);
    if media.video.is_none() && media.audio.is_none() {
        return Err(Error::download(ErrorCode::Unsupported, "There is no video or audio in that file"));
    }
    Ok(media)
}

/// "30000/1001" as a number, if it is a sensible one.
fn fraction(s: &str) -> Option<f64> {
    let (a, b) = s.split_once('/').unwrap_or((s, "1"));
    let v = a.parse::<f64>().ok()? / b.parse::<f64>().ok()?;
    (v.is_finite() && (1.0..=500.0).contains(&v)).then_some(v)
}

/// `file:` keeps names such as `concat:a|b` from being read as protocols.
pub(crate) fn input_arg(path: &Path) -> OsString {
    let mut s = OsString::from("file:");
    s.push(path);
    s
}

fn parse_probe(v: &Value) -> Media {
    let number = |key: &str| v["format"][key].as_str().and_then(|d| d.parse::<f64>().ok()).unwrap_or(0.0);
    let mut m = Media { duration: number("duration"), size: number("size") as u64, ..Media::default() };
    let has_audio = v["streams"].as_array().is_some_and(|a| a.iter().any(|s| s["codec_type"] == "audio"));
    for (i, s) in v["streams"].as_array().into_iter().flatten().enumerate() {
        let codec = s["codec_name"].as_str().unwrap_or_default().to_string();
        match s["codec_type"].as_str() {
            // Covers are video streams too. Containers do not always say so, so a
            // lone picture next to sound counts as one, however it is labelled.
            Some("video") if is_still(s, &codec, has_audio) => m.cover = m.cover.or(Some(i)),
            Some("video") if s["width"].as_u64().unwrap_or(0) == 0 => {}
            Some("video") if m.video.is_none() => {
                m.video_index = i;
                let pix = s["pix_fmt"].as_str().unwrap_or_default();
                m.odd_chroma = pix.contains("422") || pix.contains("444") || pix.contains("440");
                m.ten_bit = pix.contains("10") || pix.contains("12");
                m.hdr = matches!(s["color_transfer"].as_str(), Some("smpte2084" | "arib-std-b67"));
                m.width = s["width"].as_u64().unwrap_or(0) as u32;
                m.height = s["height"].as_u64().unwrap_or(0) as u32;
                m.fps = ["avg_frame_rate", "r_frame_rate"].iter().find_map(|k| fraction(s[*k].as_str()?)).unwrap_or(0.0);
                m.video = Some(codec);
            }
            Some("audio") if m.audio.is_none() => {
                m.rate = s["sample_rate"].as_str().and_then(|r| r.parse().ok()).unwrap_or(0);
                m.channels = s["channels"].as_u64().unwrap_or(0) as u32;
                m.odd_audio = s["profile"].as_str().is_some_and(|p| p.contains("xHE"));
                m.audio_bitrate = s["bit_rate"].as_str().and_then(|b| b.parse().ok()).unwrap_or(0);
                m.audio = Some(codec);
            }
            Some("subtitle") if matches!(codec.as_str(), "subrip" | "ass" | "ssa" | "mov_text" | "webvtt" | "text") => m.text_subtitles += 1,
            _ => {}
        }
    }
    m
}

fn is_still(s: &Value, codec: &str, has_audio: bool) -> bool {
    if s["disposition"]["attached_pic"] == 1 {
        return true;
    }
    let picture = matches!(codec, "mjpeg" | "png" | "bmp" | "tiff" | "webp");
    picture && has_audio && matches!(s["nb_frames"].as_str(), None | Some("1"))
}

impl Media {
    /// Short description for people: "1080p H.264 AAC".
    pub fn about(&self) -> String {
        let nice = |c: &str| match c {
            "h264" => "H.264".to_string(),
            "hevc" => "HEVC".to_string(),
            "mpeg4" => "MPEG-4".to_string(),
            "opus" => "Opus".to_string(),
            c if c.starts_with("pcm_") => "PCM".to_string(),
            c => c.to_uppercase(),
        };
        let height = self.video.as_ref().map(|_| format!("{}p", self.width.min(self.height)));
        let codecs = [self.video.as_deref(), self.audio.as_deref()].into_iter().flatten().map(nice);
        height.into_iter().chain(codecs).collect::<Vec<_>>().join(" ")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Gpu {
    VideoToolbox,
    Nvenc,
    Qsv,
    Amf,
    None,
}

impl Gpu {
    fn candidates() -> &'static [Self] {
        if cfg!(target_os = "macos") { &[Self::VideoToolbox] } else { &[Self::Nvenc, Self::Qsv, Self::Amf] }
    }

    fn suffix(self) -> &'static str {
        match self {
            Self::VideoToolbox => "videotoolbox",
            Self::Nvenc => "nvenc",
            Self::Qsv => "qsv",
            Self::Amf => "amf",
            Self::None => "",
        }
    }

    pub(crate) fn h264(self) -> Vec<&'static str> {
        let mut a = match self {
            Self::VideoToolbox => vec!["-c:v:0", "h264_videotoolbox", "-q:v:0", "68", "-profile:v:0", "high"],
            Self::Nvenc => vec!["-c:v:0", "h264_nvenc", "-preset", "p5", "-rc", "vbr", "-cq", "21", "-b:v:0", "0"],
            Self::Qsv => vec!["-c:v:0", "h264_qsv", "-global_quality", "21"],
            Self::Amf => vec!["-c:v:0", "h264_amf", "-rc", "cqp", "-qp_i", "20", "-qp_p", "22"],
            Self::None => vec!["-c:v:0", "libx264", "-preset", "veryfast", "-crf", "20"],
        };
        a.extend(["-pix_fmt:v:0", "yuv420p"]);
        a
    }

    /// Eight-bit HEVC: the same quality in about half the space.
    fn small(self) -> Vec<&'static str> {
        let mut a = match self {
            Self::VideoToolbox => vec!["-c:v:0", "hevc_videotoolbox", "-q:v:0", "55", "-profile:v:0", "main"],
            Self::Nvenc => vec!["-c:v:0", "hevc_nvenc", "-preset", "p6", "-rc", "vbr", "-cq", "27", "-b:v:0", "0"],
            Self::Qsv => vec!["-c:v:0", "hevc_qsv", "-global_quality", "26"],
            Self::Amf | Self::None => vec!["-c:v:0", "libx265", "-preset", "fast", "-crf", "26"],
        };
        a.extend(["-pix_fmt:v:0", "yuv420p", "-tag:v:0", "hvc1"]);
        a
    }

    /// Ten-bit, so HDR stays HDR instead of turning grey.
    fn hevc(self) -> Vec<&'static str> {
        let mut a = match self {
            Self::VideoToolbox => vec!["-c:v:0", "hevc_videotoolbox", "-q:v:0", "66", "-profile:v:0", "main10", "-pix_fmt:v:0", "p010le"],
            Self::Nvenc => vec!["-c:v:0", "hevc_nvenc", "-preset", "p5", "-rc", "vbr", "-cq", "23", "-b:v:0", "0", "-pix_fmt:v:0", "p010le"],
            Self::Qsv => vec!["-c:v:0", "hevc_qsv", "-global_quality", "23", "-pix_fmt:v:0", "p010le"],
            Self::Amf | Self::None => vec!["-c:v:0", "libx265", "-preset", "fast", "-crf", "22", "-pix_fmt:v:0", "yuv420p10le"],
        };
        a.extend(["-tag:v:0", "hvc1"]);
        a
    }
}

/// Listing an encoder does not mean the machine has the chip, so each one is tried.
pub async fn gpu(tools: &Tools) -> Gpu {
    static FOUND: OnceCell<Gpu> = OnceCell::const_new();
    let Some(ffmpeg) = tools.find(Tool::Ffmpeg) else {
        return Gpu::None;
    };
    *FOUND
        .get_or_init(|| async {
            for g in Gpu::candidates() {
                let mut cmd = process::command(&ffmpeg);
                cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-f", "lavfi", "-i", "color=black:s=640x360:r=30:d=0.2"]);
                cmd.args(["-c:v", &format!("h264_{}", g.suffix()), "-f", "null", "-"]);
                if matches!(process::capture(cmd, Duration::from_secs(15), 4096).await, Ok((true, ..))) {
                    return *g;
                }
            }
            Gpu::None
        })
        .await
}

/// How much work a conversion is, from nothing to a lot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Work {
    Copy,
    Audio,
    Video,
}

#[derive(Debug)]
pub struct Plan {
    pub ext: &'static str,
    pub work: Work,
    args: Vec<String>,
    filter: Option<String>,
    cover: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Request {
    pub output: Output,
    pub clip: Option<Clip>,
    /// A JPEG to put into the file as its cover.
    pub cover: Option<PathBuf>,
    pub normalize: bool,
    pub max_bytes: Option<u64>,
    pub tags: Vec<(&'static str, String)>,
    /// The language noted in the file is known to be wrong.
    pub drop_language: bool,
    /// A recording that was cut off: its last frame is incomplete, and some
    /// players refuse the file because of it.
    pub cut_off: bool,
    pub edit: Edit,
    /// Subtitles to draw into the picture. Its folder is where ffmpeg runs, so the
    /// name needs no escaping.
    pub burn: Option<PathBuf>,
    /// Where helper files may be made. ffmpeg runs there.
    pub work: Option<PathBuf>,
    /// Found out before converting: the moments to take out, the picture without
    /// its black bars, and a file with the writing on it.
    pub silent: Vec<(f64, f64)>,
    pub inside: Option<(u32, u32, u32, u32)>,
    pub mark: Option<String>,
    /// Reach the size by quality alone, at the full number of pixels.
    pub full_size: bool,
}

/// How long the result should be, if that can be known.
fn length_of(m: &Media, r: &Request) -> f64 {
    let whole = r.clip.as_ref().map_or(m.duration, |c| (c.end - c.start).min((m.duration - c.start).max(0.0)));
    let cut: f64 = r.silent.iter().map(|(a, b)| (b.min(whole) - a).max(0.0)).sum();
    (whole - cut).max(0.0) / r.edit.speed.max(0.25)
}

/// Sound for people who asked for video of something that has none: keep what
/// is there if it plays everywhere, otherwise make it M4A.
pub fn audio_instead(m: &Media) -> Output {
    let format = if m.audio.as_deref() == Some("mp3") { AudioFormat::Mp3 } else { AudioFormat::M4a };
    Output::Audio { format, bitrate: None }
}

/// Decides what to do. Pure, so every combination can be tested.
pub fn plan(m: &Media, r: &Request, gpu: Gpu) -> Result<Plan> {
    plan_with(m, r, gpu, false)
}

/// `force` re-encodes everything, for sources whose streams cannot be trusted.
fn plan_with(m: &Media, r: &Request, gpu: Gpu, force: bool) -> Result<Plan> {
    match &r.output {
        Output::Video { container, max_height, compatible, codec } => plan_video(m, r, *container, *max_height, *compatible, *codec, gpu, force),
        Output::Audio { format, bitrate } => plan_audio(m, r, *format, *bitrate, force),
        _ => Err(Error::invalid("Choose a video or audio format")),
    }
}

#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
fn plan_video(
    m: &Media,
    r: &Request,
    container: Container,
    max_height: Option<u32>,
    compatible: bool,
    codec: Codec,
    gpu: Gpu,
    force: bool,
) -> Result<Plan> {
    let Some(video) = m.video.as_deref() else {
        return Err(Error::invalid("That file has no picture. Choose an audio format instead."));
    };
    let (ext, v_ok, a_ok): (_, &[&str], &[&str]) = match container {
        Container::Mp4 if compatible => ("mp4", &["h264"], &["aac"]),
        Container::Mov if compatible => ("mov", &["h264"], &["aac"]),
        Container::Mp4 => ("mp4", &["h264", "hevc", "av1", "vp9", "mpeg4"], &["aac", "mp3", "alac", "ac3", "eac3", "opus", "flac"]),
        Container::Mov => ("mov", &["h264", "hevc", "prores", "mjpeg", "mpeg4"], &["aac", "mp3", "alac", "pcm_s16le", "pcm_s24le", "ac3"]),
        Container::Webm => ("webm", &["vp8", "vp9", "av1"], &["opus", "vorbis"]),
        Container::Avi => ("avi", &["mpeg4", "mjpeg"], &["mp3", "ac3"]),
        Container::Mkv | Container::Original if compatible => ("mkv", &["h264"], &["aac"]),
        Container::Mkv | Container::Original => ("mkv", &[], &[]),
    };
    // A codec asked for by name, where the container can hold it.
    let codec = match (codec, ext) {
        (Codec::H265, "mp4" | "mov" | "mkv") => Codec::H265,
        (Codec::Av1, "mp4" | "mkv" | "webm") => Codec::Av1,
        _ => Codec::Auto,
    };
    let v_ok: &[&str] = match codec {
        Codec::H265 => &["hevc"],
        Codec::Av1 => &["av1"],
        Codec::Auto => v_ok,
    };
    let any = v_ok.is_empty();
    // Portrait video is measured across, as everywhere else in the app.
    let short = m.width.min(m.height);
    let budget = match r.max_bytes {
        Some(max) if m.size > max || m.size == 0 || r.clip.is_some() => Some(Budget::new(m, r, max)?),
        _ => None,
    };
    let limit = [max_height, budget.as_ref().and_then(|b| b.height)].into_iter().flatten().min();
    let shrink = limit.filter(|h| *h >= 64 && short > *h);
    let eight_bit_only = compatible && codec == Codec::Auto && (m.ten_bit || m.hdr || m.odd_chroma);
    // A cut that keeps the stream can only start on a keyframe, so it would be off by seconds.
    let copy_video = (any || v_ok.contains(&video))
        && shrink.is_none()
        && r.clip.is_none()
        && !m.mixed
        && !r.edit.picture()
        && !eight_bit_only
        && budget.is_none()
        && !force;
    let copy_audio = !force
        && !r.normalize
        && !r.edit.sound()
        && budget.is_none()
        && (!compatible || !m.odd_audio)
        && m.audio.as_deref().is_none_or(|a| (any && codec == Codec::Auto) || a_ok.is_empty() || a_ok.contains(&a))
        && (r.clip.is_none() || any || ext == "mp4" || ext == "mov");

    let mut args: Vec<String> = Vec::new();
    let mut add = |a: &[&str]| args.extend(a.iter().map(|s| (*s).to_string()));
    add(&["-map", &format!("0:{}", m.video_index)]);
    if r.edit.mute {
        add(&["-an"]);
    } else {
        add(&["-map", "0:a:0?"]);
    }
    let cover = r.cover.is_some() && r.clip.is_none() && matches!(ext, "mp4" | "mov" | "mkv");
    if cover {
        add(&["-map", "1:v:0", "-c:v:1", "copy", "-disposition:v:1", "attached_pic"]);
    }
    let keep_subs = m.text_subtitles > 0 && r.clip.is_none() && r.burn.is_none() && !moved_time(r) && matches!(ext, "mp4" | "mov" | "mkv" | "webm");
    if keep_subs {
        add(&["-map", "0:s?"]);
    }
    // Chapters would point at the wrong moments once the time has been changed.
    let moved = r.edit.paced() || !r.silent.is_empty();
    add(&["-map_metadata", "0", "-map_chapters", if moved { "-1" } else { "0" }]);

    let mut filter = None;
    let sound = sound_filter(m, r);
    if copy_video {
        add(&["-c:v:0", "copy"]);
        if video == "hevc" && matches!(ext, "mp4" | "mov") {
            add(&["-tag:v:0", "hvc1"]);
        }
    } else {
        if let Some(h) = shrink {
            let h = h & !1;
            filter = Some(if m.width >= m.height { format!("scale=-2:{h}") } else { format!("scale={h}:-2") });
        }
        if m.mixed {
            let ratio = shrink.map_or(1.0, |h| f64::from(h) / f64::from(short.max(1)));
            let even = |n: u32| ((f64::from(n) * ratio).round() as u32).max(2) & !1;
            let (w, h) = (even(m.width), even(m.height));
            filter = Some(format!("scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1"));
        }
        filter = picture_filter(m, r, filter, limit);
        match ext {
            _ if budget.is_some() && matches!(ext, "mp4" | "mov" | "mkv") => {
                let k = budget.as_ref().map_or(0, |b| b.video);
                let (rate, top, buffer) = (format!("{k}k"), format!("{}k", k * 5 / 4), format!("{}k", k * 2));
                if codec == Codec::H265 {
                    add(&["-tag:v:0", "hvc1"]);
                }
                add(&[
                    "-c:v:0",
                    if codec == Codec::H265 { "libx265" } else { "libx264" },
                    "-preset",
                    if codec == Codec::H265 { "fast" } else { "medium" },
                    "-b:v:0",
                    &rate,
                    "-maxrate:v:0",
                    &top,
                    "-bufsize:v:0",
                    &buffer,
                    "-pix_fmt:v:0",
                    "yuv420p",
                ]);
            }
            _ if codec == Codec::Av1 => {
                let pix = if m.ten_bit || m.hdr { "yuv420p10le" } else { "yuv420p" };
                add(&["-c:v:0", "libsvtav1", "-preset", "8", "-crf", "34", "-pix_fmt:v:0", pix]);
            }
            _ if codec == Codec::H265 && !m.hdr => add(&gpu.small()),
            "webm" => add(&[
                "-c:v:0",
                "libvpx-vp9",
                "-crf",
                "31",
                "-b:v:0",
                "0",
                "-row-mt",
                "1",
                "-cpu-used",
                "4",
                "-deadline",
                "good",
                "-pix_fmt:v:0",
                "yuv420p",
            ]),
            "avi" => add(&["-c:v:0", "mpeg4", "-q:v:0", "3", "-vtag", "xvid", "-pix_fmt:v:0", "yuv420p"]),
            _ if m.hdr => add(&gpu.hevc()),
            _ => add(&gpu.h264()),
        }
    }
    if copy_audio {
        add(&["-c:a", "copy"]);
    } else {
        match ext {
            "webm" => add(&["-c:a", "libopus", "-b:a", "160k"]),
            "avi" => add(&["-c:a", "libmp3lame", "-q:a", "2"]),
            _ => {
                let rate = budget.as_ref().map_or(192, |b| b.audio);
                add(&["-c:a", "aac", "-b:a", &format!("{rate}k")]);
                // Surround does not survive small sizes or old devices.
                if r.edit.mono {
                    add(&["-ac", "1"]);
                } else if compatible || budget.is_some() {
                    add(&["-ac", "2"]);
                }
            }
        }
    }
    if keep_subs {
        add(&[
            "-c:s",
            match ext {
                "webm" => "webvtt",
                "mkv" => "srt",
                _ => "mov_text",
            },
        ]);
    }
    // MP4 keeps the index at the front so it plays before it is fully copied.
    if matches!(ext, "mp4" | "mov") {
        add(&["-movflags", "+faststart"]);
    }
    if !copy_audio
        && !r.edit.mute
        && let Some(f) = &sound
    {
        add(&["-af", f, "-ar", "48000"]);
    }
    let work = if !copy_video {
        Work::Video
    } else if !copy_audio {
        Work::Audio
    } else {
        Work::Copy
    };
    Ok(Plan { ext, work, args, filter, cover })
}

fn moved_time(r: &Request) -> bool {
    r.edit.paced() || !r.silent.is_empty()
}

/// What stays when the silent moments are taken out.
fn keep_expression(silent: &[(f64, f64)]) -> String {
    let parts: Vec<String> = silent.iter().map(|(a, b)| format!("between(t,{a:.3},{b:.3})")).collect();
    format!("not({})", parts.join("+"))
}

/// The filters for the edits, in the order people think of them: first the whole
/// picture as it was shot, then the cut-out, then the size.
fn picture_filter(m: &Media, r: &Request, size: Option<String>, limit: Option<u32>) -> Option<String> {
    let e = &r.edit;
    let mut f = Vec::new();
    if m.mixed {
        f.extend(size.clone());
    }
    if !r.silent.is_empty() {
        let rate = if e.fps > 0 { e.fps } else { 30 };
        f.push(format!("fps={rate},select='{}',setpts=N/({rate}*TB)", keep_expression(&r.silent)));
    }
    if e.steady {
        f.push("deshake=rx=32:ry=32:edge=mirror".into());
    }
    if let Some((w, h, x, y)) = r.inside {
        f.push(format!("crop={w}:{h}:{x}:{y}"));
    }
    match e.turn {
        1 => f.push("transpose=1".into()),
        2 => f.push("hflip,vflip".into()),
        3 => f.push("transpose=2".into()),
        _ => {}
    }
    if e.mirror {
        f.push("hflip".into());
    }
    if let Some((a, b)) = e.shape.ratio() {
        f.push(match e.fill {
            Fill::Crop => format!("crop='trunc(min(iw,ih*{a}/{b})/2)*2':'trunc(min(ih,iw*{b}/{a})/2)*2'"),
            Fill::Bars => format!("pad='trunc(max(iw,ih*{a}/{b})/2)*2':'trunc(max(ih,iw*{b}/{a})/2)*2':'(ow-iw)/2':'(oh-ih)/2'"),
            Fill::Blur => {
                let (w, h) = r.inside.map_or((m.width, m.height), |i| (i.0, i.1));
                let (w, h) = if e.turn % 2 == 1 { (f64::from(h), f64::from(w)) } else { (f64::from(w), f64::from(h)) };
                let (a, b) = (f64::from(a), f64::from(b));
                // Wide video in a tall frame would become enormous; 1080 is what phones show.
                let k = (1080.0 / w.max(h * a / b).min(h.max(w * b / a))).min(1.0);
                let even = |n: f64| ((n / 2.0).round() as u32).max(1) * 2;
                let (tw, th) = (even(w.max(h * a / b) * k), even(h.max(w * b / a) * k));
                let (sw, sh) = (even(f64::from(tw) / 4.0), even(f64::from(th) / 4.0));
                let (fw, fh) = (even(w * k).min(tw), even(h * k).min(th));
                format!(
                    "split[bg][fg];[bg]scale={sw}:{sh}:force_original_aspect_ratio=increase,crop={sw}:{sh},boxblur=10:2,scale={tw}:{th},setsar=1[soft];[fg]scale={fw}:{fh},setsar=1[sharp];[soft][sharp]overlay=(W-w)/2:(H-h)/2"
                )
            }
        });
    }
    if e.graded() {
        f.push(format!("eq=brightness={:.3}:contrast={:.3}:saturation={:.3}", e.brightness, e.contrast, e.saturation));
    }
    if e.sharpen {
        f.push("unsharp=5:5:0.9:5:5:0".into());
    }
    if let Some(name) = r.burn.as_ref().and_then(|b| b.file_name()) {
        f.push(format!("subtitles={}", name.to_string_lossy()));
    }
    if let Some(name) = &r.mark {
        f.push(format!("subtitles={name}"));
    }
    if e.paced() {
        f.push(format!("setpts=PTS/{:.4}", e.speed));
    }
    if e.fps > 0 {
        f.push(format!("fps={}", e.fps));
    }
    // Turning and cutting change which side is the short one.
    let reshaped = e.turn % 2 == 1 || e.shape != Shape::Keep || r.inside.is_some();
    match (reshaped, limit) {
        (true, Some(h)) => f.push(format!("scale='if(gt(iw,ih),-2,min(iw,{h}))':'if(gt(iw,ih),min(ih,{h}),-2)'")),
        (true, None) => {}
        (false, _) if !m.mixed => f.extend(size),
        _ => {}
    }
    let length = length_of(m, r);
    if e.fade_in > 0.0 {
        f.push(format!("fade=t=in:d={:.3}", e.fade_in));
    }
    if e.fade_out > 0.0 && length > e.fade_out {
        f.push(format!("fade=t=out:st={:.3}:d={:.3}", length - e.fade_out, e.fade_out));
    }
    (!f.is_empty()).then(|| f.join(","))
}

/// Cleaning first, then the changes, then loudness, which has the last word but
/// for the fades.
fn sound_filter(m: &Media, r: &Request) -> Option<String> {
    let e = &r.edit;
    let mut f: Vec<String> = Vec::new();
    if !r.silent.is_empty() {
        f.push(format!("aselect='{}',asetpts=N/SR/TB", keep_expression(&r.silent)));
    }
    if e.clean_sound {
        // Rumble below the voice, then noise: measured to take 20 dB of hiss away and
        // leave speech as loud as it was. Following the noise floor (tn=1) does less.
        f.push("highpass=f=70,afftdn=nr=20:nf=-25".into());
    }
    if e.karaoke {
        f.push("aformat=channel_layouts=stereo,stereotools=mlev=0.02".into());
    }
    if e.bass.abs() > 0.001 {
        f.push(format!("bass=g={:.2}", e.bass));
    }
    if e.pitch.abs() > 0.001 {
        let ratio = 2f64.powf(e.pitch / 12.0);
        f.push(format!("aresample=48000,asetrate={:.0},aresample=48000,atempo={:.5}", 48000.0 * ratio, 1.0 / ratio));
    }
    if e.paced() {
        f.push(format!("atempo={:.4}", e.speed.clamp(0.5, 2.0)));
        // One step reaches half to double; the rest needs a second one.
        let rest = e.speed / e.speed.clamp(0.5, 2.0);
        if (rest - 1.0).abs() > 0.001 {
            f.push(format!("atempo={rest:.4}"));
        }
    }
    if (e.volume - 1.0).abs() > 0.001 {
        f.push(format!("volume={:.3}", e.volume));
    }
    if r.normalize {
        f.push(LOUDNESS.into());
    }
    if e.mono {
        f.push("aformat=channel_layouts=mono".into());
    }
    let length = length_of(m, r);
    if e.fade_in > 0.0 {
        f.push(format!("afade=t=in:d={:.3}", e.fade_in));
    }
    if e.fade_out > 0.0 && length > e.fade_out {
        f.push(format!("afade=t=out:st={:.3}:d={:.3}", length - e.fade_out, e.fade_out));
    }
    (!f.is_empty()).then(|| f.join(","))
}

/// What podcasts and streaming services aim for.
const LOUDNESS: &str = "loudnorm=I=-16:TP=-1.5:LRA=11";

/// Splits a size limit between picture and sound.
struct Budget {
    video: u64,
    audio: u64,
    height: Option<u32>,
}

impl Budget {
    fn new(m: &Media, r: &Request, max: u64) -> Result<Self> {
        let seconds = r.clip.as_ref().map_or(m.duration, |c| c.end - c.start).max(0.5);
        let total = (max as f64 * 8.0 / 1000.0 / seconds * 0.94) as u64;
        let audio = if m.audio.is_some() { (total / 7).clamp(32, 128) } else { 0 };
        let video = total.saturating_sub(audio);
        if video < 50 {
            return Err(Error::invalid("It is too long to fit into that size. Choose a larger size or keep only a part."));
        }
        // Fewer pixels look better than starved ones.
        let height = match video {
            0..250 => Some(240),
            250..600 => Some(360),
            600..1300 => Some(480),
            1300..3000 => Some(720),
            3000..7000 => Some(1080),
            _ => None,
        };
        Ok(Self { video, audio, height: height.filter(|_| !r.full_size) })
    }
}

fn plan_audio(m: &Media, r: &Request, format: AudioFormat, bitrate: Option<u32>, force: bool) -> Result<Plan> {
    let Some(source) = m.audio.as_deref() else {
        return Err(Error::invalid("That file has no sound"));
    };
    let rate = bitrate.map(|b| format!("{}k", b.clamp(32, 320)));
    // iPhones refuse ringtones of more than half a minute.
    let ring = matches!(format, AudioFormat::M4r).then(|| ["-t".to_string(), "30".into()]);
    let may_copy = !force && !r.normalize && !r.edit.sound() && r.clip.is_none();
    let copy = |codec: &str| may_copy && source == codec && rate.is_none() && !m.odd_audio;
    let (ext, codec, quality): (_, _, &[&str]) = match format {
        AudioFormat::Mp3 if copy("mp3") => ("mp3", "copy", &[]),
        AudioFormat::Mp3 => ("mp3", "libmp3lame", &["-q:a", "0"]),
        AudioFormat::M4a if copy("aac") => ("m4a", "copy", &[]),
        AudioFormat::M4a => ("m4a", "aac", &["-b:a", "256k"]),
        AudioFormat::Aac if copy("aac") => ("aac", "copy", &[]),
        AudioFormat::Aac => ("aac", "aac", &["-b:a", "256k"]),
        AudioFormat::Opus if copy("opus") => ("opus", "copy", &[]),
        AudioFormat::Opus => ("opus", "libopus", &["-b:a", "160k"]),
        AudioFormat::Flac if may_copy && source == "flac" => ("flac", "copy", &[]),
        AudioFormat::Flac => ("flac", "flac", &[]),
        AudioFormat::Alac if may_copy && source == "alac" => ("m4a", "copy", &[]),
        AudioFormat::Alac => ("m4a", "alac", &[]),
        AudioFormat::Wav => ("wav", "pcm_s16le", &[]),
        AudioFormat::Aiff => ("aiff", "pcm_s16be", &[]),
        AudioFormat::Wma => ("wma", "wmav2", &["-b:a", "192k"]),
        AudioFormat::Ogg if copy("vorbis") => ("ogg", "copy", &[]),
        AudioFormat::Ogg => ("ogg", "libvorbis", &["-q:a", "6"]),
        AudioFormat::Ac3 if copy("ac3") => ("ac3", "copy", &[]),
        AudioFormat::Ac3 => ("ac3", "ac3", &["-b:a", "448k"]),
        // Speech: small enough for a whole book.
        AudioFormat::M4b if copy("aac") => ("m4b", "copy", &[]),
        AudioFormat::M4b => ("m4b", "aac", &["-b:a", "96k"]),
        AudioFormat::M4r => ("m4r", "aac", &["-b:a", "256k"]),
        AudioFormat::Original if !may_copy => ("m4a", "aac", &["-b:a", "256k"]),
        AudioFormat::Original => match source {
            "aac" => ("m4a", "copy", &[]),
            "mp3" => ("mp3", "copy", &[]),
            "opus" => ("opus", "copy", &[]),
            "vorbis" => ("ogg", "copy", &[]),
            "flac" => ("flac", "copy", &[]),
            _ => ("mka", "copy", &[]),
        },
    };
    let mut args: Vec<String> = ["-map", "0:a:0", "-map_metadata", "0", "-c:a", codec].map(String::from).to_vec();
    let lossless = matches!(format, AudioFormat::Flac | AudioFormat::Alac | AudioFormat::Wav | AudioFormat::Aiff);
    match rate {
        Some(r) if codec != "copy" && !lossless => args.extend(["-b:a".into(), r]),
        _ if codec != "copy" => args.extend(quality.iter().map(|s| (*s).to_string())),
        _ => {}
    }
    if codec != "copy"
        && let Some(f) = sound_filter(m, r)
    {
        args.extend(["-af".into(), f, "-ar".into(), "48000".into()]);
    }
    // Opus and the rest cannot hold one in a way every player reads.
    let cover = r.cover.is_some() && matches!(ext, "m4a" | "m4b" | "mp3" | "flac");
    if cover {
        args.extend(["-map", "1:v:0", "-c:v:0", "copy", "-disposition:v:0", "attached_pic"].map(String::from));
    } else {
        args.push("-vn".into());
    }
    match ext {
        "m4a" => args.extend(["-movflags", "+faststart"].map(String::from)),
        "m4b" | "m4r" => args.extend(["-f", "ipod", "-movflags", "+faststart"].map(String::from)),
        "mp3" | "aiff" => args.extend(["-write_id3v2", "1"].map(String::from)),
        _ => {}
    }
    if moved_time(r) {
        args.extend(["-map_chapters", "-1"].map(String::from));
    }
    args.extend(ring.into_iter().flatten());
    Ok(Plan { ext, work: if codec == "copy" { Work::Copy } else { Work::Audio }, args, filter: None, cover })
}

/// Converts `input` into `dir/stem.<ext>`, checks the result, and returns it.
pub async fn run(
    tools: &Tools,
    input: &Path,
    dir: &Path,
    stem: &str,
    r: &Request,
    cancel: &CancellationToken,
    mut report: impl FnMut(Progress),
) -> Result<(PathBuf, Media)> {
    let prepared;
    let mut r = r.clone();
    let mut input = input;
    if r.edit.rebuilt() {
        prepared = crate::create::rebuild(tools, input, &r, cancel, &mut report).await?;
        input = &prepared;
        // Those have been done.
        r.clip = None;
        (r.edit.play, r.edit.loops) = (Play::Forward, 1);
    }
    let r = &get_ready(tools, input, r, cancel, &mut report).await?;
    let mut media = probe(tools, input).await?;
    if matches!(r.output, Output::Video { compatible: true, .. })
        && let Some((w, h)) = mixed_sizes(tools, input, &media).await
    {
        tracing::info!("the picture changes size on the way, converting it to {w}x{h}");
        (media.mixed, media.width, media.height) = (true, w, h);
    }
    let chip = gpu(tools).await;
    let first = plan(&media, r, chip)?;
    let out = dir.join(format!("{stem}.{}", first.ext));

    // Each attempt trusts the source and the hardware a little less.
    let mut attempts = vec![(chip, false)];
    if r.cover.is_some() {
        attempts.push((chip, false));
    }
    if first.work == Work::Video && chip != Gpu::None {
        attempts.push((Gpu::None, false));
    }
    if first.work != Work::Video {
        attempts.push((chip, true));
    }
    let mut no_cover = r.clone();
    no_cover.cover = None;
    let mut failure = None;
    for (n, (chip, force)) in attempts.into_iter().enumerate() {
        let request = if n == 0 { r } else { &no_cover };
        let p = plan_with(&media, request, chip, force)?;
        let result = match ffmpeg(tools, input, &out, &media, request, &p, cancel, &mut report).await {
            Ok(()) => verify(tools, &out, &media, request).await,
            Err(e) => Err(e),
        };
        match result {
            Ok(made) => {
                let made = smaller(tools, input, &out, &media, request, made, cancel, &mut report).await?;
                return shrink(tools, input, &out, &media, r, made, cancel, &mut report).await.map(|m| (out, m));
            }
            Err(Error::Canceled) => return Err(Error::Canceled),
            Err(e) => {
                tracing::info!("attempt {} did not work out: {e}", n + 1);
                failure = Some(e);
            }
        }
    }
    let _ = tokio::fs::remove_file(&out).await;
    Err(failure.unwrap_or_else(|| Error::invalid("The file could not be converted")))
}

/// Finds out what the filters have to know.
async fn get_ready(tools: &Tools, input: &Path, mut r: Request, cancel: &CancellationToken, report: &mut impl FnMut(Progress)) -> Result<Request> {
    let look = |step: &str| Progress { step: Some(step.to_string()), ..Progress::default() };
    if r.edit.cut_silence {
        report(look("Listening for silence"));
        r.silent = silences(tools, input, r.clip.as_ref(), cancel).await?;
    }
    if r.edit.cut_bars && matches!(r.output, Output::Video { .. }) {
        report(look("Looking for black bars"));
        r.inside = black_bars(tools, input).await;
    }
    let text = r.edit.text.trim();
    if !text.is_empty()
        && matches!(r.output, Output::Video { .. })
        && let Some(dir) = r.burn.as_ref().and_then(|b| b.parent()).or(r.work.as_deref())
    {
        tokio::fs::write(dir.join("mark.ass"), mark(text, r.edit.corner)).await?;
        r.mark = Some("mark.ass".into());
    }
    Ok(r)
}

/// Writing as a subtitle that is always there, so no font has to be found.
fn mark(text: &str, corner: Corner) -> String {
    let place = match corner {
        Corner::BottomLeft => 1,
        Corner::Bottom => 2,
        Corner::BottomRight => 3,
        Corner::Middle => 5,
        Corner::TopLeft => 7,
        Corner::Top => 8,
        Corner::TopRight => 9,
    };
    // Braces and backslashes are commands in this format.
    let text: String = text.chars().map(|c| if matches!(c, '{' | '}' | '\\') || c.is_control() { ' ' } else { c }).collect();
    format!(
        "[Script Info]\nScriptType: v4.00+\nPlayResY: 720\nWrapStyle: 0\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, OutlineColour, BackColour, Bold, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV\nStyle: M,Helvetica,34,&H1EFFFFFF,&H64000000,&H64000000,1,1,1.6,0.8,{place},28,28,24\n\n[Events]\nFormat: Layer, Start, End, Style, Text\nDialogue: 0,0:00:00.00,9:59:59.00,M,{text}\n"
    )
}

/// The moments, of at least three quarters of a second, in which nothing is heard.
async fn silences(tools: &Tools, input: &Path, clip: Option<&Clip>, cancel: &CancellationToken) -> Result<Vec<(f64, f64)>> {
    let mut cmd = process::command(&tools.require(Tool::Ffmpeg)?);
    cmd.args(["-hide_banner", "-loglevel", "info", "-nostats", "-nostdin", "-protocol_whitelist", "file,pipe", "-format_whitelist", FORMATS]);
    if let Some(c) = clip {
        cmd.args(["-ss", &format!("{:.3}", c.start), "-t", &format!("{:.3}", c.end - c.start)]);
    }
    // To standard output, so it can be read line by line.
    cmd.arg("-i").arg(input_arg(input)).args(["-vn", "-af", "silencedetect=n=-38dB:d=0.75,ametadata=mode=print:file=-", "-f", "null", "-"]);
    let mut found: Vec<(f64, f64)> = Vec::new();
    let mut start = None;
    let (ok, _) = process::run(cmd, cancel, |line| {
        if let Some(v) = line.strip_prefix("lavfi.silence_start=").and_then(|v| v.trim().parse::<f64>().ok()) {
            start = Some(v.max(0.0));
        } else if let Some(v) = line.strip_prefix("lavfi.silence_end=").and_then(|v| v.trim().parse::<f64>().ok())
            && let Some(a) = start.take()
        {
            // A little is left, so words are not clipped.
            if v - a > 0.4 {
                found.push((a + 0.15, v - 0.15));
            }
        }
    })
    .await?;
    if let Some(a) = start {
        found.push((a + 0.15, 1e7));
    }
    if !ok {
        return Err(Error::invalid("The sound could not be read"));
    }
    // ffmpeg reads the list as one expression, which must not grow without end.
    found.sort_by(|x, y| (y.1 - y.0).total_cmp(&(x.1 - x.0)));
    found.truncate(400);
    found.sort_by(|x, y| x.0.total_cmp(&y.0));
    Ok(found)
}

/// The part of the picture that is not black, seen in several places.
async fn black_bars(tools: &Tools, input: &Path) -> Option<(u32, u32, u32, u32)> {
    let m = probe(tools, input).await.ok()?;
    let mut all: Option<(u32, u32, u32, u32)> = None;
    for i in 1..=6 {
        let mut cmd = process::command(&tools.find(Tool::Ffmpeg)?);
        cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-protocol_whitelist", "file,pipe", "-format_whitelist", FORMATS]);
        cmd.args(["-ss", &format!("{:.2}", m.duration * f64::from(i) / 7.0), "-t", "2", "-i"]).arg(input_arg(input));
        cmd.args(["-an", "-vf", "fps=5,cropdetect=limit=24:round=2:reset=0,metadata=mode=print:file=-", "-f", "null", "-"]);
        let (_, out, _) = process::capture(cmd, Duration::from_secs(60), 1 << 20).await.ok()?;
        let text = String::from_utf8_lossy(&out).into_owned();
        let last = |key: &str| text.lines().rev().find_map(|l| l.strip_prefix(key)).and_then(|v| v.trim().parse::<u32>().ok());
        if let (Some(w), Some(h), Some(x), Some(y)) =
            (last("lavfi.cropdetect.w="), last("lavfi.cropdetect.h="), last("lavfi.cropdetect.x="), last("lavfi.cropdetect.y="))
            && w > 16
            && h > 16
        {
            all = Some(match all {
                None => (x, y, x + w, y + h),
                Some((a, b, c, d)) => (a.min(x), b.min(y), c.max(x + w), d.max(y + h)),
            });
        }
    }
    let (x, y, right, bottom) = all?;
    let (w, h) = ((right - x) & !1, (bottom - y) & !1);
    // A few lines are no bar, and a nearly black film has no picture to find.
    let worth = m.width.saturating_sub(w) >= 8 || m.height.saturating_sub(h) >= 8;
    (worth && w * 3 >= m.width && h * 3 >= m.height).then_some((w, h, x, y))
}

/// Looks at the keyframes only, which takes about a second for a long video.
/// Returns the size most of it has, if there are several.
async fn mixed_sizes(tools: &Tools, input: &Path, m: &Media) -> Option<(u32, u32)> {
    if !matches!(m.video.as_deref(), Some("h264" | "hevc")) {
        return None;
    }
    let ffmpeg = tools.find(Tool::Ffmpeg)?;
    let mut cmd = process::command(&ffmpeg.with_file_name(format!("ffprobe{}", std::env::consts::EXE_SUFFIX)));
    cmd.args([
        "-v",
        "error",
        "-protocol_whitelist",
        "file,pipe",
        "-format_whitelist",
        FORMATS,
        "-skip_frame",
        "nokey",
        "-select_streams",
        &m.video_index.to_string(),
    ]);
    cmd.args(["-show_entries", "frame=width,height", "-of", "csv=p=0", "-i"]).arg(input_arg(input));
    let (_, out, _) = process::capture(cmd, Duration::from_secs(120), 8 << 20).await.ok()?;
    let mut sizes = std::collections::HashMap::new();
    for line in String::from_utf8_lossy(&out).lines() {
        let mut n = line.split(',').filter_map(|v| v.trim().parse::<u32>().ok());
        if let (Some(w), Some(h)) = (n.next(), n.next()) {
            *sizes.entry((w, h)).or_insert(0u32) += 1;
        }
    }
    (sizes.len() > 1).then(|| sizes.into_iter().max_by_key(|(_, n)| *n).map(|(s, _)| s)).flatten()
}

/// A newer codec is chosen for its size. Where quality alone did not bring that,
/// the source was frugal already or noisy: then aim for three fifths of it. If even
/// that is no gain, the first result stays.
#[allow(clippy::too_many_arguments)]
async fn smaller(
    tools: &Tools,
    input: &Path,
    out: &Path,
    media: &Media,
    r: &Request,
    made: Media,
    cancel: &CancellationToken,
    report: &mut impl FnMut(Progress),
) -> Result<Media> {
    let plain = r.max_bytes.is_none() && r.clip.is_none() && r.edit == Edit::default() && media.size > 0;
    let asked =
        matches!(r.output, Output::Video { codec: Codec::H265, max_height, .. } if max_height.is_none_or(|h| h >= media.width.min(media.height)));
    if !plain || !asked || made.size * 10 <= media.size * 7 || media.video.as_deref() == Some("hevc") {
        return Ok(made);
    }
    let request = Request { max_bytes: Some(media.size * 3 / 5), full_size: true, ..r.clone() };
    let Ok(p) = plan_with(media, &request, Gpu::None, true) else { return Ok(made) };
    let first = out.with_extension("first");
    tokio::fs::rename(out, &first).await?;
    let second = match ffmpeg(tools, input, out, media, &request, &p, cancel, report).await {
        Ok(()) => verify(tools, out, media, &request).await.ok(),
        Err(Error::Canceled) => return Err(Error::Canceled),
        Err(_) => None,
    };
    match second.filter(|s| s.size < made.size) {
        Some(s) => {
            let _ = tokio::fs::remove_file(&first).await;
            Ok(s)
        }
        None => {
            tokio::fs::rename(&first, out).await?;
            Ok(made)
        }
    }
}

/// Encoders treat bitrates as advice. If the result is still too big, ask for less.
#[allow(clippy::too_many_arguments)]
async fn shrink(
    tools: &Tools,
    input: &Path,
    out: &Path,
    media: &Media,
    r: &Request,
    mut made: Media,
    cancel: &CancellationToken,
    report: &mut impl FnMut(Progress),
) -> Result<Media> {
    let Some(max) = r.max_bytes.filter(|_| matches!(r.output, Output::Video { .. })) else {
        return Ok(made);
    };
    let mut ask = max;
    for _ in 0..3 {
        if made.size <= max {
            return Ok(made);
        }
        ask = (ask as f64 * (max as f64 / made.size as f64) * 0.95) as u64;
        let request = Request { max_bytes: Some(ask), ..r.clone() };
        let p = plan_with(media, &request, Gpu::None, true)?;
        ffmpeg(tools, input, out, media, &request, &p, cancel, report).await?;
        made = verify(tools, out, media, &request).await?;
    }
    if made.size <= max { Ok(made) } else { Err(Error::invalid("It could not be made small enough. Choose a larger size or keep only a part.")) }
}

/// Believing ffmpeg's exit code is how silent or cut-off files reach people.
async fn verify(tools: &Tools, out: &Path, source: &Media, r: &Request) -> Result<Media> {
    let made = probe(tools, out).await?;
    let wrong = |what: &str| Err(Error::download(ErrorCode::Unknown, format!("The converted file came out {what}")));
    if matches!(r.output, Output::Video { .. }) && made.video.is_none() {
        return wrong("without a picture");
    }
    if source.audio.is_some() && made.audio.is_none() && !r.edit.mute {
        return wrong("without sound");
    }
    let ringtone = matches!(r.output, Output::Audio { format: AudioFormat::M4r, .. });
    let want = if ringtone { length_of(source, r).min(30.0) } else { length_of(source, r) };
    if want > 0.0 && made.duration > 0.0 && made.duration < want - (want * 0.03).max(1.5) {
        return wrong("shorter than the original");
    }
    Ok(made)
}

/// The first subtitle track as a file that can be drawn into the picture.
pub async fn take_subtitles(tools: &Tools, input: &Path, out: &Path) -> Option<PathBuf> {
    let mut cmd = process::command(&tools.find(Tool::Ffmpeg)?);
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-protocol_whitelist", "file,pipe", "-format_whitelist", FORMATS, "-i"]);
    cmd.arg(input_arg(input)).args(["-map", "0:s:0", "-c:s", "srt", "-f", "srt"]).arg(out);
    let ok = matches!(process::capture(cmd, Duration::from_secs(120), 4096).await, Ok((true, ..)));
    (ok && tokio::fs::metadata(out).await.is_ok_and(|m| m.len() > 10)).then(|| out.to_path_buf())
}

/// More open files than this slow everything down.
const ROUND: usize = 40;

/// Puts several files behind each other. They may differ in everything: size,
/// codec, frame rate, with or without sound. The first one sets the size. Each
/// file becomes a chapter.
pub async fn join(
    tools: &Tools,
    inputs: &[PathBuf],
    sound_only: bool,
    out: &Path,
    work: &Path,
    cancel: &CancellationToken,
    mut report: impl FnMut(Progress),
) -> Result<()> {
    let mut all = Vec::new();
    for p in inputs {
        all.push(probe(tools, p).await?);
    }
    let whole = work.join("joined-plain.mkv");
    // Alike in everything, as the parts of one recording are: nothing is lost.
    let joined = alike(&all) && joined_as_they_are(tools, inputs, sound_only, &whole, work, &all, cancel).await;
    if !joined {
        let mut level = inputs.to_vec();
        let mut n = 0;
        while level.len() > ROUND {
            let mut next = Vec::new();
            for group in level.chunks(ROUND) {
                let part = work.join(format!("round-{n}.mkv"));
                n += 1;
                join_some(tools, group, sound_only, &part, cancel, &mut report).await?;
                next.push(part);
            }
            level = next;
        }
        join_some(tools, &level, sound_only, &whole, cancel, &mut report).await?;
    }
    let marks = work.join("chapters.txt");
    tokio::fs::write(&marks, chapters(inputs, &all)).await?;
    let mut cmd = process::command(&tools.require(Tool::Ffmpeg)?);
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-protocol_whitelist", "file,pipe", "-i"]).arg(input_arg(&whole));
    cmd.args(["-protocol_whitelist", "file,pipe", "-f", "ffmetadata", "-i"]).arg(input_arg(&marks));
    cmd.args(["-map", "0:v?", "-map", "0:a?", "-map_chapters", "1", "-c", "copy"]).arg(input_arg(out));
    let (ok, err) = process::run(cmd, cancel, |_| {}).await?;
    if !ok {
        tracing::info!("no chapters: {err}");
        tokio::fs::rename(&whole, out).await?;
    }
    Ok(())
}

fn chapters(inputs: &[PathBuf], all: &[Media]) -> String {
    let mut text = String::from(";FFMETADATA1\n");
    let mut at = 0.0;
    for (p, m) in inputs.iter().zip(all) {
        let name: String = p.file_stem().unwrap_or_default().to_string_lossy().chars().filter(|c| !c.is_control()).collect();
        // The number playlists put in front says nothing once it is a chapter.
        let name = match name.split_once(" - ") {
            Some((n, rest)) if n.len() == 3 && n.bytes().all(|b| b.is_ascii_digit()) && !rest.is_empty() => rest.to_string(),
            _ => name,
        };
        let name: String = name.chars().flat_map(|c| if matches!(c, '=' | ';' | '#' | '\\') { vec!['\\', c] } else { vec![c] }).collect();
        let end = at + m.duration;
        text.push_str(&format!("[CHAPTER]\nTIMEBASE=1/1000\nSTART={:.0}\nEND={:.0}\ntitle={name}\n", at * 1000.0, end * 1000.0));
        at = end;
    }
    text
}

fn alike(all: &[Media]) -> bool {
    all.windows(2).all(|w| {
        let key = |m: &Media| {
            (m.video.clone(), m.width, m.height, m.ten_bit, m.odd_chroma, m.hdr, m.audio.clone(), m.odd_audio, m.rate, m.channels, m.mixed)
        };
        key(&w[0]) == key(&w[1])
    })
}

async fn joined_as_they_are(
    tools: &Tools,
    inputs: &[PathBuf],
    sound_only: bool,
    out: &Path,
    work: &Path,
    all: &[Media],
    cancel: &CancellationToken,
) -> bool {
    let Some(ffmpeg) = tools.find(Tool::Ffmpeg) else { return false };
    // Our own list of our own names: what the files are called does not matter.
    let mut list = String::new();
    for (i, p) in inputs.iter().enumerate() {
        let ext = p.extension().and_then(|e| e.to_str()).filter(|e| e.chars().all(char::is_alphanumeric)).unwrap_or("bin");
        let name = format!("piece-{i}.{ext}");
        let at = work.join(&name);
        let _ = tokio::fs::remove_file(&at).await;
        #[cfg(unix)]
        let linked = tokio::fs::symlink(p, &at).await;
        #[cfg(not(unix))]
        let linked = tokio::fs::hard_link(p, &at).await;
        if linked.is_err() {
            return false;
        }
        list.push_str(&format!("file '{name}'\n"));
    }
    if tokio::fs::write(work.join("pieces.txt"), list).await.is_err() {
        return false;
    }
    let mut cmd = process::command(&ffmpeg);
    cmd.current_dir(work);
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-y",
        "-protocol_whitelist",
        "file,pipe",
        "-f",
        "concat",
        "-safe",
        "1",
        "-i",
        "pieces.txt",
    ]);
    if sound_only {
        cmd.args(["-vn", "-map", "0:a:0"]);
    } else {
        cmd.args(["-map", "0:V:0?", "-map", "0:a:0?"]);
    }
    cmd.args(["-c", "copy"]).arg(input_arg(out));
    if !matches!(process::run(cmd, cancel, |_| {}).await, Ok((true, _))) {
        return false;
    }
    // Files that only look alike come out short or jumbled.
    let want: f64 = all.iter().map(|m| m.duration).sum();
    matches!(probe(tools, out).await, Ok(m) if (m.duration - want).abs() < 0.5 + want * 0.01)
}

async fn join_some(
    tools: &Tools,
    inputs: &[PathBuf],
    sound_only: bool,
    out: &Path,
    cancel: &CancellationToken,
    report: &mut impl FnMut(Progress),
) -> Result<()> {
    let mut all = Vec::new();
    for p in inputs {
        all.push(probe(tools, p).await?);
    }
    let picture = !sound_only && all.iter().all(|m| m.video.is_some());
    let mixed = !sound_only && !picture && all.iter().any(|m| m.video.is_some());
    if mixed || !picture && all.iter().any(|m| m.audio.is_none()) {
        return Err(Error::invalid("Join either videos or sound files, not both"));
    }
    let (w, h) = all.first().map_or((1280, 720), |m| (m.width.max(2) & !1, m.height.max(2) & !1));
    let mut cmd = process::command(&tools.require(Tool::Ffmpeg)?);
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-nostats", "-progress", "pipe:1"]);
    for p in inputs {
        cmd.args(["-protocol_whitelist", "file,pipe", "-format_whitelist", FORMATS, "-i"]).arg(input_arg(p));
    }
    let sounds = all.iter().any(|m| m.audio.is_some());
    let mut graph = String::new();
    let mut pads = String::new();
    for (i, m) in all.iter().enumerate() {
        if picture {
            graph.push_str(&format!(
                "[{i}:{}]scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1,fps=30,format=yuv420p[v{i}];",
                m.video_index
            ));
            pads.push_str(&format!("[v{i}]"));
        }
        if sounds {
            if m.audio.is_some() {
                graph.push_str(&format!("[{i}:a:0]aresample=48000,aformat=channel_layouts=stereo[a{i}];"));
            } else {
                graph.push_str(&format!("anullsrc=r=48000:cl=stereo:d={:.3}[a{i}];", m.duration));
            }
            pads.push_str(&format!("[a{i}]"));
        }
    }
    let outs = format!("{}{}", if picture { "[v]" } else { "" }, if sounds { "[a]" } else { "" });
    graph.push_str(&format!("{pads}concat=n={}:v={}:a={}{outs}", all.len(), u8::from(picture), u8::from(sounds)));
    cmd.args(["-filter_complex", &graph]);
    if picture {
        cmd.args(["-map", "[v]"]).args(gpu(tools).await.h264());
    }
    if sounds {
        // Lossless here: what it becomes is decided afterwards.
        cmd.args(["-map", "[a]", "-c:a", if picture { "aac" } else { "flac" }]);
        if picture {
            cmd.args(["-b:a", "256k"]);
        }
    }
    cmd.arg(input_arg(out));
    let total = (all.iter().map(|m| m.duration).sum::<f64>() * 1000.0) as u64;
    let (ok, err) = process::run(cmd, cancel, |line| {
        if let Some(us) = line.strip_prefix("out_time_us=").and_then(|v| v.trim().parse::<f64>().ok()) {
            report(Progress {
                downloaded: (us / 1000.0).max(0.0) as u64,
                total: Some(total.max(1)),
                step: Some("Joining".into()),
                ..Progress::default()
            });
        }
    })
    .await?;
    if ok {
        return Ok(());
    }
    Err(ffmpeg_failed("The files could not be joined", &err))
}

/// The cover of a local file, taken out so it can go into the new one.
pub async fn take_cover(tools: &Tools, input: &Path, index: usize, out: &Path) -> Option<PathBuf> {
    let mut cmd = process::command(&tools.find(Tool::Ffmpeg)?);
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-protocol_whitelist", "file,pipe", "-format_whitelist", FORMATS, "-i"])
        .arg(input_arg(input));
    cmd.args(["-map", &format!("0:{index}"), "-frames:v", "1", "-pix_fmt", "yuvj420p", "-q:v", "3", "-update", "1"]).arg(out);
    matches!(process::capture(cmd, Duration::from_secs(20), 4096).await, Ok((true, ..))).then(|| out.to_path_buf())
}

/// A JPEG every player understands, or nothing: a bad cover must not cost the download.
pub async fn make_cover(tools: &Tools, image: &Path, out: &Path) -> Option<PathBuf> {
    let mut cmd = process::command(&tools.find(Tool::Ffmpeg)?);
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-protocol_whitelist", "file,pipe", "-i"]).arg(input_arg(image));
    cmd.args(["-frames:v", "1", "-vf", "scale='min(1280,iw)':-2", "-pix_fmt", "yuvj420p", "-q:v", "3", "-update", "1"]).arg(out);
    match process::capture(cmd, Duration::from_secs(20), 4096).await {
        Ok((true, ..)) if tokio::fs::metadata(out).await.is_ok_and(|m| m.len() > 200) => Some(out.to_path_buf()),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
async fn ffmpeg(
    tools: &Tools,
    input: &Path,
    out: &Path,
    media: &Media,
    r: &Request,
    plan: &Plan,
    cancel: &CancellationToken,
    report: &mut impl FnMut(Progress),
) -> Result<()> {
    let mut cmd = process::command(&tools.require(Tool::Ffmpeg)?);
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-y",
        "-nostats",
        "-progress",
        "pipe:1",
        "-protocol_whitelist",
        "file,pipe",
        "-format_whitelist",
        FORMATS,
    ]);
    let mut length = media.duration;
    // Before -i: jumps straight there instead of decoding everything up to it.
    if let Some(c) = &r.clip {
        if !(c.start.is_finite() && c.end.is_finite() && c.start >= 0.0 && c.end > c.start) {
            return Err(Error::invalid("The end time must come after the start time"));
        }
        length = (c.end - c.start).min((media.duration - c.start).max(0.0));
        cmd.args(["-ss", &format!("{:.3}", c.start), "-t", &format!("{:.3}", c.end - c.start)]);
    }
    cmd.arg("-i").arg(input_arg(input));
    if let Some(dir) = r.burn.as_ref().and_then(|b| b.parent()).or(r.work.as_deref()) {
        cmd.current_dir(dir);
    }
    if let Some(c) = r.cover.as_ref().filter(|_| plan.cover) {
        cmd.arg("-i").arg(input_arg(c));
    }
    let mut args = plan.args.clone();
    if let Some(i) = args.iter().position(|a| a == "libvorbis")
        && !tools.ffmpeg_can("libvorbis").await
    {
        // ffmpeg's own Vorbis is plainer, but makes the same kind of file.
        args[i] = "vorbis".into();
        args.splice(i + 1..i + 1, ["-strict", "-2", "-ac", "2"].map(String::from));
    }
    cmd.args(&args);
    if r.cut_off && r.clip.is_none() && media.duration > 3.0 {
        cmd.args(["-t", &format!("{:.3}", media.duration - 1.0)]);
    }
    if r.drop_language {
        cmd.args(["-metadata:s:a:0", "language=und"]);
    }
    for (k, v) in &r.tags {
        cmd.arg("-metadata").arg(format!("{k}={v}"));
    }
    if let Some(f) = &plan.filter {
        // Without it ffmpeg says only "Invalid argument".
        if f.contains("subtitles=") && !tools.ffmpeg_can("subtitles").await {
            let what = if r.burn.is_some() { "subtitles" } else { "writing" };
            return Err(Error::download(
                ErrorCode::Unsupported,
                format!("This ffmpeg cannot draw {what} on a video. The ffmpeg that comes with the app can."),
            ));
        }
        cmd.args(["-filter:v:0", f]);
    }
    cmd.arg(input_arg(out));
    length /= r.edit.speed.max(0.25);
    let step = match plan.work {
        Work::Copy => "Changing container",
        Work::Audio => "Converting audio",
        Work::Video => "Converting video",
    };
    let mut speed = 1.0;
    let (ok, err) = process::run(cmd, cancel, |line| {
        if let Some(s) = line.strip_prefix("speed=") {
            speed = s.trim().trim_end_matches('x').parse().unwrap_or(speed);
        } else if let Some(us) = line.strip_prefix("out_time_us=").and_then(|v| v.trim().parse::<f64>().ok()) {
            let done = (us / 1e6).clamp(0.0, length.max(0.0));
            let eta = (speed > 0.0 && length > 0.0).then(|| ((length - done) / speed).ceil() as u64);
            // Progress is time, in milliseconds, because output size is unknown.
            report(Progress {
                downloaded: (done * 1000.0) as u64,
                total: Some((length * 1000.0) as u64).filter(|t| *t > 0),
                eta,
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
    if r.burn.is_some() && (err.contains("No such filter") || err.contains("Error opening output files")) {
        return Err(Error::invalid("This ffmpeg cannot draw subtitles. The one that comes with the app can."));
    }
    Err(ffmpeg_failed("The file could not be converted", &err))
}

/// Why ffmpeg failed, in words a person can act on.
pub(crate) fn ffmpeg_failed(what: &str, err: &str) -> Error {
    let named = |key: &str| err.split(key).nth(1).and_then(|s| s.split('\'').nth(1)).map(str::to_owned);
    let lacks = named("Unknown encoder").or_else(|| named("No such filter"));
    if lacks.is_some() || err.contains("Encoder not found") {
        let part = lacks.map_or_else(|| "a part this needs".to_string(), |n| format!("\u{201c}{n}\u{201d}"));
        return Error::download(
            ErrorCode::Unsupported,
            format!("{what}: the ffmpeg in use is missing {part}. The ffmpeg that comes with the app has it."),
        );
    }
    let code = if err.contains("No space left") { ErrorCode::DiskFull } else { ErrorCode::Unknown };
    let why = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("no reason given");
    Error::download(code, format!("{what}: {}", why.chars().take(200).collect::<String>()))
}

/// A GIF with a palette made from its own colours.
#[allow(clippy::too_many_arguments)]
pub async fn gif(
    tools: &Tools,
    input: &Path,
    out: &Path,
    clip: Option<Clip>,
    fps: u32,
    width: u32,
    repeat: bool,
    cancel: &CancellationToken,
) -> Result<()> {
    let mut cmd = process::command(&tools.require(Tool::Ffmpeg)?);
    // 0 keeps the original size.
    let size = if width == 0 { "iw".into() } else { format!("min({width},iw)") };
    let filter = format!(
        "fps={fps},scale='{size}':-2:flags=lanczos,split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=3:diff_mode=rectangle"
    );
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-protocol_whitelist", "file,pipe", "-format_whitelist", FORMATS]);
    if let Some(c) = clip {
        cmd.args(["-ss", &format!("{:.3}", c.start), "-t", &format!("{:.3}", c.end - c.start)]);
    }
    cmd.arg("-i").arg(input_arg(input));
    if out.extension().is_some_and(|e| e == "webp") {
        let plain = format!("fps={fps},scale='{size}':-2:flags=lanczos");
        cmd.args(["-vf", &plain, "-c:v", "libwebp_anim", "-quality", "78", "-loop", if repeat { "0" } else { "1" }, "-an"]).arg(input_arg(out));
    } else {
        cmd.args(["-filter_complex", &filter, "-loop", if repeat { "0" } else { "-1" }]).arg(input_arg(out));
    }
    let (ok, err) = process::run(cmd, cancel, |_| {}).await?;
    if ok {
        Ok(())
    } else {
        Err(ffmpeg_failed(
            if out.extension().is_some_and(|e| e == "webp") { "The moving picture could not be made" } else { "The GIF could not be made" },
            &err,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn media(video: &str, audio: &str) -> Media {
        Media { duration: 10.0, video: Some(video.into()), audio: Some(audio.into()), width: 1920, height: 1080, ..Media::default() }
    }
    fn video(container: Container, max_height: Option<u32>, compatible: bool) -> Request {
        Request { output: Output::Video { container, max_height, compatible, codec: Codec::Auto }, ..Request::default() }
    }
    fn args(p: &Plan) -> String {
        p.args.join(" ")
    }

    #[test]
    fn copies_whenever_it_can() {
        for (c, v, a) in [
            (Container::Mp4, "h264", "aac"),
            (Container::Mp4, "av1", "opus"),
            (Container::Mp4, "vp9", "aac"),
            (Container::Mov, "hevc", "aac"),
            (Container::Webm, "vp9", "opus"),
            (Container::Mkv, "anything", "anything"),
        ] {
            assert_eq!(plan(&media(v, a), &video(c, None, false), Gpu::None).unwrap().work, Work::Copy, "{c:?} {v} {a}");
        }
        assert_eq!(plan(&media("h264", "aac"), &video(Container::Mp4, Some(1080), true), Gpu::None).unwrap().work, Work::Copy);
    }

    #[test]
    fn converts_only_the_stream_that_does_not_fit() {
        let p = plan(&media("h264", "opus"), &video(Container::Mp4, None, true), Gpu::VideoToolbox).unwrap();
        assert_eq!(p.work, Work::Audio);
        assert!(args(&p).contains("-c:v:0 copy") && args(&p).contains("-c:a aac"), "{p:?}");
        let p = plan(&media("vp9", "aac"), &video(Container::Mp4, None, true), Gpu::VideoToolbox).unwrap();
        assert!(args(&p).contains("h264_videotoolbox") && args(&p).contains("-c:a copy"), "{p:?}");
    }

    #[test]
    fn resizing_cutting_and_hdr_need_encoding() {
        let m = media("h264", "aac");
        let p = plan(&m, &video(Container::Mp4, Some(720), false), Gpu::None).unwrap();
        assert_eq!((p.work, p.filter.as_deref()), (Work::Video, Some("scale=-2:720")));
        let portrait = Media { width: 1080, height: 1920, ..m.clone() };
        assert_eq!(plan(&portrait, &video(Container::Mp4, Some(720), false), Gpu::None).unwrap().filter.as_deref(), Some("scale=720:-2"));
        assert!(plan(&portrait, &video(Container::Mp4, Some(1080), false), Gpu::None).unwrap().filter.is_none());
        let cut = Request { clip: Some(Clip { start: 1.0, end: 2.0, name: None }), ..video(Container::Mp4, None, false) };
        assert_eq!(plan(&m, &cut, Gpu::None).unwrap().work, Work::Video);
        let hdr = Media { ten_bit: true, hdr: true, ..media("vp9", "opus") };
        assert!(args(&plan(&hdr, &video(Container::Mp4, None, true), Gpu::None).unwrap()).contains("libx265"));
    }

    #[test]
    fn audio_is_not_reencoded_for_nothing() {
        let to =
            |m: &Media, format, bitrate| plan(m, &Request { output: Output::Audio { format, bitrate }, ..Request::default() }, Gpu::None).unwrap();
        let m = media("h264", "aac");
        assert_eq!(to(&m, AudioFormat::M4a, None).work, Work::Copy);
        assert_eq!(to(&m, AudioFormat::M4a, Some(128)).work, Work::Audio);
        assert_eq!(to(&media("vp9", "opus"), AudioFormat::Opus, None).work, Work::Copy);
        assert!(args(&to(&m, AudioFormat::Mp3, Some(192))).contains("-b:a 192k"));
        assert!(!args(&to(&m, AudioFormat::Flac, Some(192))).contains("-b:a"));
        assert!(
            plan(&Media::default(), &Request { output: Output::Audio { format: AudioFormat::Mp3, bitrate: None }, ..Request::default() }, Gpu::None)
                .is_err()
        );
    }

    #[test]
    fn a_cover_is_never_mistaken_for_video() {
        for still in [
            serde_json::json!({"codec_type": "video", "codec_name": "mjpeg", "width": 700, "disposition": {"attached_pic": 0}}),
            serde_json::json!({"codec_type": "video", "codec_name": "png", "width": 700, "nb_frames": "1"}),
            serde_json::json!({"codec_type": "video", "codec_name": "mjpeg", "width": 0, "disposition": {"attached_pic": 1}}),
        ] {
            let m = parse_probe(&serde_json::json!({"streams": [{"codec_type": "audio", "codec_name": "mp3"}, still]}));
            assert_eq!(m.video, None);
            assert_eq!(audio_instead(&m), Output::Audio { format: AudioFormat::Mp3, bitrate: None });
        }
        let real = serde_json::json!({"streams": [{"codec_type": "audio", "codec_name": "pcm_s16le"}, {"codec_type": "video", "codec_name": "mjpeg", "width": 640, "height": 480, "nb_frames": "300"}]});
        assert!(parse_probe(&real).video.is_some());
    }

    #[test]
    fn size_limits_choose_bitrate_and_resolution() {
        let m = Media { size: 100 << 20, duration: 60.0, ..media("h264", "aac") };
        let fit = |mb: u64| plan(&m, &Request { max_bytes: Some(mb << 20), ..video(Container::Mp4, None, true) }, Gpu::VideoToolbox);
        let p = fit(10).unwrap();
        assert!(args(&p).contains("libx264") && p.filter.as_deref() == Some("scale=-2:480"), "{p:?}");
        assert_eq!(fit(200).unwrap().work, Work::Copy, "already small enough");
        let long = Media { duration: 36000.0, ..m.clone() };
        assert!(plan(&long, &Request { max_bytes: Some(8 << 20), ..video(Container::Mp4, None, true) }, Gpu::None).is_err());
    }

    #[test]
    fn odd_streams_are_converted_for_every_device() {
        let m = Media { odd_audio: true, ..media("h264", "aac") };
        assert_eq!(plan(&m, &video(Container::Mp4, None, true), Gpu::None).unwrap().work, Work::Audio);
        let m = Media { odd_chroma: true, ..media("h264", "aac") };
        assert_eq!(plan(&m, &video(Container::Mp4, None, true), Gpu::None).unwrap().work, Work::Video);
        let loud = Request { normalize: true, ..video(Container::Mp4, None, true) };
        assert!(args(&plan(&media("h264", "aac"), &loud, Gpu::None).unwrap()).contains("loudnorm"));
    }

    #[test]
    fn reads_probe_output() {
        let v = serde_json::json!({"format": {"duration": "12.5"}, "streams": [
            {"codec_type": "video", "codec_name": "vp9", "width": 3840, "height": 2160, "pix_fmt": "yuv420p10le", "color_transfer": "smpte2084"},
            {"codec_type": "video", "codec_name": "mjpeg", "disposition": {"attached_pic": 1}},
            {"codec_type": "audio", "codec_name": "opus"}, {"codec_type": "subtitle", "codec_name": "hdmv_pgs_subtitle"}, {"codec_type": "subtitle", "codec_name": "subrip"}]});
        let m = parse_probe(&v);
        assert_eq!((m.duration, m.video.as_deref(), m.audio.as_deref()), (12.5, Some("vp9"), Some("opus")));
        assert!(m.hdr && m.ten_bit && m.text_subtitles == 1);
        assert_eq!((m.video_index, m.cover), (0, Some(1)));
    }
}
