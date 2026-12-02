//! Conversions with the real ffmpeg. Skipped where it is not installed.

#![allow(clippy::unwrap_used)]

use ofa_core::Service;
use ofa_core::convert::{self, Media};
use ofa_core::model::{AudioFormat, Clip, Codec, Container, Job, JobState, NewJob, Options, Output, Settings};
use ofa_core::tools::{Tool, Tools};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

struct Ctx {
    dir: tempfile::TempDir,
    service: Service,
    tools: Tools,
}

async fn ctx() -> Option<Ctx> {
    let dir = tempfile::tempdir().unwrap();
    let tools = Tools::new(dir.path());
    if tools.find(Tool::Ffmpeg).is_none() {
        eprintln!("skipped: ffmpeg is not installed");
        return None;
    }
    let service = Service::open(dir.path().join("data"), None).await.unwrap();
    service.set_settings(Settings { download_dir: dir.path().join("out"), ..service.settings() }).unwrap();
    Some(Ctx { dir, service, tools })
}

impl Ctx {
    fn make(&self, name: &str, args: &[&str]) -> PathBuf {
        let p = self.dir.path().join(name);
        let ok = Command::new(self.tools.find(Tool::Ffmpeg).unwrap())
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=640x360:r=30:d=4",
                "-f",
                "lavfi",
                "-i",
                "sine=440:d=4",
            ])
            .args(args)
            .arg(&p)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        p
    }

    async fn convert(&self, input: &Path, options: Options) -> Job {
        let new = NewJob {
            url: String::new(),
            title: None,
            site: None,
            thumbnail: None,
            referer: None,
            options,
            start_at: None,
            input: Some(input.into()),
            more: Vec::new(),
            uploads: Vec::new(),
            batch: None,
        };
        let id = self.service.add("local", vec![new]).unwrap()[0].id.clone();
        for _ in 0..1200 {
            let j = self.service.job("local", &id).unwrap();
            if matches!(j.state, JobState::Done | JobState::Failed) {
                return j;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("timed out");
    }

    async fn look(&self, j: &Job) -> Media {
        assert_eq!(j.state, JobState::Done, "{:?}", j.error);
        convert::probe(&self.tools, j.files[0].path.as_ref().unwrap()).await.unwrap()
    }
}

fn video(container: Container, max_height: Option<u32>, compatible: bool) -> Options {
    Options { output: Output::Video { container, max_height, compatible, codec: Codec::Auto }, ..Options::default() }
}

#[tokio::test]
async fn every_video_container() {
    let Some(c) = ctx().await else { return };
    let src = c.make("vp9.webm", &["-c:v", "libvpx-vp9", "-cpu-used", "8", "-deadline", "realtime", "-c:a", "libopus"]);
    for (container, compatible, v, a) in [
        (Container::Mp4, false, "vp9", "opus"),
        (Container::Mp4, true, "h264", "aac"),
        (Container::Mkv, false, "vp9", "opus"),
        (Container::Mov, true, "h264", "aac"),
        (Container::Avi, false, "mpeg4", "mp3"),
        (Container::Webm, false, "vp9", "opus"),
    ] {
        let m = c.look(&c.convert(&src, video(container, None, compatible)).await).await;
        assert_eq!((m.video.as_deref(), m.audio.as_deref()), (Some(v), Some(a)), "{container:?} {compatible}");
        assert!((m.duration - 4.0).abs() < 0.3, "{container:?} {}", m.duration);
    }
    let m = c.look(&c.convert(&src, video(Container::Mp4, Some(240), true)).await).await;
    assert_eq!((m.width, m.height), (426, 240));
    assert!(src.exists(), "the source must never be touched");
}

#[tokio::test]
async fn every_audio_format() {
    let Some(c) = ctx().await else { return };
    let src = c.make("a b'c.mp4", &["-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac"]);
    for (format, codec, ext) in [
        (AudioFormat::Mp3, "mp3", "mp3"),
        (AudioFormat::M4a, "aac", "m4a"),
        (AudioFormat::Aac, "aac", "aac"),
        (AudioFormat::Opus, "opus", "opus"),
        (AudioFormat::Flac, "flac", "flac"),
        (AudioFormat::Alac, "alac", "m4a"),
        (AudioFormat::Wav, "pcm_s16le", "wav"),
        (AudioFormat::Aiff, "pcm_s16be", "aiff"),
        (AudioFormat::Wma, "wmav2", "wma"),
        (AudioFormat::Original, "aac", "m4a"),
    ] {
        let j = c.convert(&src, Options { output: Output::Audio { format, bitrate: None }, ..Options::default() }).await;
        let m = c.look(&j).await;
        assert_eq!((m.audio.as_deref(), m.video.as_deref()), (Some(codec), None), "{format:?}");
        assert!(j.files[0].name.ends_with(ext), "{}", j.files[0].name);
    }
}

#[tokio::test]
async fn cuts_are_exact_and_gifs_work() {
    let Some(c) = ctx().await else { return };
    // One keyframe only: a cut that copied the stream would start at zero.
    let src = c.make("k.mp4", &["-c:v", "libx264", "-preset", "ultrafast", "-g", "9999", "-c:a", "aac"]);
    let clips = vec![Clip { start: 1.0, end: 2.5, name: None }, Clip { start: 3.0, end: 4.0, name: None }];
    let j = c.convert(&src, Options { clips, ..video(Container::Mp4, None, false) }).await;
    assert_eq!(j.files.len(), 2, "{:?}", j.error);
    let mut lengths = Vec::new();
    for f in &j.files {
        lengths.push(convert::probe(&c.tools, f.path.as_ref().unwrap()).await.unwrap().duration);
    }
    lengths.sort_by(f64::total_cmp);
    assert!((lengths[0] - 1.0).abs() < 0.12 && (lengths[1] - 1.5).abs() < 0.12, "{lengths:?}");

    let gif = Output::Gif { start: 1.0, end: 2.0, fps: 10, width: 320, repeat: true, webp: false };
    let j = c.convert(&src, Options { output: gif, ..Options::default() }).await;
    let m = c.look(&j).await;
    assert_eq!((m.video.as_deref(), m.width), (Some("gif"), 320));
}

#[tokio::test]
async fn failures_are_reported_and_leave_nothing() {
    let Some(c) = ctx().await else { return };
    let junk = c.dir.path().join("notes.mp4");
    std::fs::write(&junk, "not a video").unwrap();
    let j = c.convert(&junk, video(Container::Mp4, None, false)).await;
    assert_eq!(j.state, JobState::Failed);
    assert!(j.error.unwrap().message.contains("not video or audio"));
    let src = c.make("silent.mp4", &["-an", "-c:v", "libx264", "-preset", "ultrafast"]);
    let j = c.convert(&src, Options { output: Output::Audio { format: AudioFormat::Mp3, bitrate: None }, ..Options::default() }).await;
    assert_eq!(j.error.unwrap().message, "That file has no sound");
    assert_eq!(std::fs::read_dir(c.dir.path().join("out")).map(Iterator::count).unwrap_or(0), 0);
}

/// The default has to open in QuickTime: no VP9 or AV1 hiding in an MP4.
#[tokio::test]
async fn the_default_video_plays_everywhere_and_keeps_its_cover() {
    let Some(c) = ctx().await else { return };
    let src = c.make("vp9.mp4", &["-c:v", "libvpx-vp9", "-cpu-used", "8", "-deadline", "realtime", "-c:a", "libopus"]);
    let cover = c.make("cover.jpg", &["-frames:v", "1", "-an"]);
    let tagged = c.dir.path().join("tagged.mp4");
    let ok = Command::new(c.tools.find(Tool::Ffmpeg).unwrap())
        .args(["-loglevel", "error", "-i"])
        .arg(&src)
        .arg("-i")
        .arg(&cover)
        .args(["-map", "0", "-map", "1", "-c", "copy", "-disposition:v:1", "attached_pic"])
        .arg(&tagged)
        .status()
        .unwrap()
        .success();
    assert!(ok);
    let m = c.look(&c.convert(&tagged, Options::default()).await).await;
    assert_eq!((m.video.as_deref(), m.audio.as_deref()), (Some("h264"), Some("aac")));
    assert!(m.cover.is_some(), "the cover was lost");
    let from_api: Output = serde_json::from_str(r#"{"type":"video"}"#).unwrap();
    assert_eq!(from_api, Output::default());
}

/// Streams stitched from an intro and the real thing change size on the way.
/// Copied as they are, QuickTime stops where they do.
#[tokio::test]
async fn stitched_streams_come_out_in_one_size() {
    let Some(c) = ctx().await else { return };
    let part = |name: &str, size: &str| {
        c.make(name, &["-vf", &format!("scale={size}"), "-c:v", "libx264", "-preset", "ultrafast", "-g", "10", "-c:a", "aac", "-f", "mpegts"])
    };
    let (intro, main) = (part("a.ts", "640:360"), part("b.ts", "320:240"));
    let joined = c.dir.path().join("joined.ts");
    let mut bytes = std::fs::read(&intro).unwrap();
    for _ in 0..2 {
        bytes.extend(std::fs::read(&main).unwrap());
    }
    std::fs::write(&joined, bytes).unwrap();
    let m = c.look(&c.convert(&joined, Options::default()).await).await;
    assert_eq!((m.width, m.height), (320, 240), "the size most of it has");
    let plain = c.look(&c.convert(&main, Options::default()).await).await;
    assert_eq!((plain.width, plain.height), (320, 240));
}

fn edited(edit: ofa_core::model::Edit) -> Options {
    Options { edit, ..Options::default() }
}

#[tokio::test]
async fn edits_do_what_they_say() {
    use ofa_core::model::{Edit, Shape};
    let Some(c) = ctx().await else { return };
    let src = c.make("src.mp4", &["-vf", "scale=640:360", "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac"]);
    let len = convert::probe(&c.tools, &src).await.unwrap().duration;
    let size = async |e: Edit| {
        let m = c.look(&c.convert(&src, edited(e)).await).await;
        assert_eq!(m.video.as_deref(), Some("h264"));
        (m.width, m.height)
    };
    assert_eq!(size(Edit { turn: 1, ..Edit::default() }).await, (360, 640));
    assert_eq!(size(Edit { turn: 2, mirror: true, ..Edit::default() }).await, (640, 360));
    assert_eq!(size(Edit { shape: Shape::Square, ..Edit::default() }).await, (360, 360));
    assert_eq!(size(Edit { shape: Shape::Tall, ..Edit::default() }).await, (202, 360));
    assert_eq!(size(Edit { turn: 3, shape: Shape::Wide, ..Edit::default() }).await, (360, 202));
    for speed in [0.25, 0.5, 2.0, 4.0] {
        let m = c.look(&c.convert(&src, edited(Edit { speed, ..Edit::default() })).await).await;
        assert!((m.duration - len / speed).abs() < 0.35, "{speed}: {} of {len}", m.duration);
        assert!(m.audio.is_some());
    }
    let m = c.look(&c.convert(&src, edited(Edit { mute: true, ..Edit::default() })).await).await;
    assert!(m.audio.is_none() && m.video.is_some());
    let audio = Output::Audio { format: AudioFormat::M4a, bitrate: None };
    let m = c.look(&c.convert(&src, Options { output: audio, ..edited(Edit { speed: 2.0, volume: 1.5, ..Edit::default() }) }).await).await;
    assert!((m.duration - len / 2.0).abs() < 0.35);
    for bad in [Edit { speed: 9.0, ..Edit::default() }, Edit { volume: -1.0, ..Edit::default() }, Edit { turn: 7, ..Edit::default() }] {
        assert!(bad.validate().is_err());
    }
}

#[tokio::test]
async fn different_files_join_into_one() {
    let Some(c) = ctx().await else { return };
    let a = c.make("a.mp4", &["-vf", "scale=640:360", "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac"]);
    let b = c.make("b.webm", &["-vf", "scale=320:240", "-c:v", "libvpx", "-cpu-used", "8", "-deadline", "realtime", "-an"]);
    let len = |p: &Path| {
        let p = p.to_path_buf();
        let t = &c.tools;
        async move { convert::probe(t, &p).await.unwrap().duration }
    };
    let want = len(&a).await + len(&b).await;
    let join = async |first: &Path, more: Vec<PathBuf>, options: Options| {
        let job = NewJob {
            url: String::new(),
            title: None,
            site: None,
            thumbnail: None,
            referer: None,
            options,
            start_at: None,
            input: Some(first.to_path_buf()),
            more,
            uploads: Vec::new(),
            batch: None,
        };
        let id = c.service.add("local", vec![job]).unwrap()[0].id.clone();
        loop {
            let j = c.service.job("local", &id).unwrap();
            if matches!(j.state, JobState::Done | JobState::Failed) {
                return j;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    let m = c.look(&join(&a, vec![b.clone()], Options::default()).await).await;
    assert_eq!((m.width, m.height, m.video.as_deref(), m.audio.as_deref()), (640, 360, Some("h264"), Some("aac")));
    assert!((m.duration - want).abs() < 0.5, "{} of {want}", m.duration);
    let s = c.make("s.mp3", &["-vn"]);
    let mp3 = Output::Audio { format: AudioFormat::Mp3, bitrate: None };
    let m = c.look(&join(&s, vec![s.clone()], Options { output: mp3, ..Options::default() }).await).await;
    assert!((m.duration - 2.0 * len(&s).await).abs() < 0.5 && m.video.is_none());
    let j = join(&a, vec![s], Options::default()).await;
    assert!(j.error.unwrap().message.contains("not both"));
}

#[tokio::test]
async fn subtitles_can_be_drawn_into_the_picture() {
    let Some(c) = ctx().await else { return };
    let filters = Command::new(c.tools.find(Tool::Ffmpeg).unwrap()).args(["-hide_banner", "-filters"]).output().unwrap();
    if !String::from_utf8_lossy(&filters.stdout).contains(" subtitles ") {
        eprintln!("skipped: this ffmpeg has no subtitles filter");
        return;
    }
    let src = c.make("plain.mp4", &["-vf", "scale=640:360", "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac"]);
    let srt = c.dir.path().join("it's, a: [test].srt");
    std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:02,000\nHELLO\n").unwrap();
    let with = c.dir.path().join("it's, a: [test].mkv");
    let ok = Command::new(c.tools.find(Tool::Ffmpeg).unwrap())
        .args(["-loglevel", "error", "-i"])
        .arg(&src)
        .arg("-i")
        .arg(&srt)
        .args(["-c", "copy", "-c:s", "srt"])
        .arg(&with)
        .status()
        .unwrap()
        .success();
    assert!(ok);
    let burn = ofa_core::model::Edit { burn_subtitles: true, ..Default::default() };
    let m = c.look(&c.convert(&with, edited(burn)).await).await;
    assert_eq!((m.video.as_deref(), m.text_subtitles), (Some("h264"), 0), "drawn in, so no longer a track");
}
