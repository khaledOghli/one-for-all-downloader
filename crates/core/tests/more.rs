//! The tools beyond plain converting, with the real ffmpeg. Results are looked at,
//! not just counted. Skipped where ffmpeg is not installed.

#![allow(clippy::unwrap_used)]

use ofa_core::Service;
use ofa_core::convert::{self, Media};
use ofa_core::model::*;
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
    fn ffmpeg(&self, args: &[&str]) -> String {
        let o = Command::new(self.tools.find(Tool::Ffmpeg).unwrap()).args(["-hide_banner", "-nostdin", "-y"]).args(args).output().unwrap();
        let err = String::from_utf8_lossy(&o.stderr).into_owned();
        assert!(o.status.success(), "{args:?}\n{err}");
        err
    }
    /// A file made from generated picture and sound.
    fn make(&self, name: &str, video: Option<&str>, audio: Option<&str>, more: &[&str]) -> PathBuf {
        let p = self.dir.path().join(name);
        let mut a = Vec::new();
        for s in [video, audio].into_iter().flatten() {
            a.extend(["-f", "lavfi", "-i", s]);
        }
        a.extend(more);
        a.push(p.to_str().unwrap());
        self.ffmpeg(&a);
        p
    }
    /// When this ffmpeg lacks a part, the job must fail and say so plainly.
    async fn lacks(&self, part: &str, j: &Job) -> bool {
        if self.tools.ffmpeg_can(part).await {
            return false;
        }
        let why = j.error.as_ref().map(|e| e.message.clone()).unwrap_or_default();
        assert!(j.state == JobState::Failed && why.contains("comes with the app"), "{why}");
        eprintln!("this ffmpeg has no {part}: checked the message only");
        true
    }
    async fn run(&self, inputs: &[&Path], options: Options) -> Job {
        let new = NewJob { input: Some(inputs[0].into()), more: inputs[1..].iter().map(PathBuf::from).collect(), ..NewJob::link("", None, options) };
        let id = self.service.add("local", vec![new]).unwrap()[0].id.clone();
        self.wait(&id).await
    }
    async fn wait(&self, id: &str) -> Job {
        for _ in 0..2400 {
            let j = self.service.job("local", id).unwrap();
            if matches!(j.state, JobState::Done | JobState::Failed) {
                return j;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("timed out");
    }
    async fn look(&self, j: &Job) -> Media {
        assert_eq!(j.state, JobState::Done, "{:?}", j.error);
        convert::probe(&self.tools, &path(j)).await.unwrap()
    }
    async fn edit(&self, src: &Path, edit: Edit) -> (Job, Media) {
        let j = self.run(&[src], Options { edit, ..Options::default() }).await;
        let m = self.look(&j).await;
        (j, m)
    }
    /// Average brightness of a region of one frame, 0 to 255.
    fn luma(&self, p: &Path, at: f64, crop: &str) -> f64 {
        let o = Command::new(self.tools.find(Tool::Ffmpeg).unwrap())
            .args(["-v", "error", "-ss", &at.to_string(), "-i"])
            .arg(p)
            .args(["-frames:v", "1", "-vf", &format!("{crop},format=gray,scale=1:1:flags=area"), "-f", "rawvideo", "-"])
            .output()
            .unwrap();
        f64::from(*o.stdout.first().unwrap_or_else(|| panic!("no frame at {at}: {}", String::from_utf8_lossy(&o.stderr))))
    }
    /// How loud a part is, in dB below the maximum.
    fn loud(&self, p: &Path, from: f64, len: f64, filter: &str) -> f64 {
        let err = self.ffmpeg(&[
            "-ss",
            &from.to_string(),
            "-t",
            &len.to_string(),
            "-i",
            p.to_str().unwrap(),
            "-vn",
            "-af",
            &format!("{filter}volumedetect"),
            "-f",
            "null",
            "-",
        ]);
        let v = err.split("mean_volume: ").nth(1).and_then(|s| s.split(' ').next()).and_then(|s| s.parse().ok());
        v.unwrap_or(-99.0)
    }
}

fn path(j: &Job) -> PathBuf {
    j.files[0].path.clone().unwrap()
}

const X264: &[&str] = &["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac"];
const TEST: &str = "testsrc2=s=640x360:r=30:d=4";
/// Dark to bright in four seconds, so every moment can be told apart.
const RAMP: &str = "color=black:s=320x180:r=30:d=4,geq=lum='16+N*1.7':cb=128:cr=128";

#[tokio::test]
async fn smaller_codecs() {
    let Some(c) = ctx().await else { return };
    let src = c.make("a.mp4", Some(TEST), Some("sine=440:d=4"), X264);
    for (codec, container, want) in [
        (Codec::H265, Container::Mp4, "hevc"),
        (Codec::H265, Container::Mkv, "hevc"),
        (Codec::Av1, Container::Mp4, "av1"),
        (Codec::Av1, Container::Webm, "av1"),
    ] {
        let j =
            c.run(&[&src], Options { output: Output::Video { container, max_height: None, compatible: true, codec }, ..Options::default() }).await;
        let m = c.look(&j).await;
        assert_eq!(m.video.as_deref(), Some(want), "{container:?}");
        assert!(m.audio.is_some() && (m.duration - 4.0).abs() < 0.3);
    }
    let fit = Options {
        max_mb: Some(1),
        output: Output::Video { container: Container::Mp4, max_height: None, compatible: true, codec: Codec::H265 },
        ..Options::default()
    };
    let big = c.make(
        "big.mp4",
        Some("testsrc2=s=640x360:r=30:d=8"),
        None,
        &["-c:v", "libx264", "-preset", "ultrafast", "-b:v", "6M", "-minrate", "6M", "-bufsize", "6M", "-nal-hrd", "cbr"],
    );
    let m = c.look(&c.run(&[&big], fit).await).await;
    assert!(m.video.as_deref() == Some("hevc") && m.size <= 1_000_000, "{}", m.size);
}

#[tokio::test]
async fn more_sound_formats() {
    let Some(c) = ctx().await else { return };
    let src = c.make("long.wav", None, Some("sine=440:d=50"), &[]);
    for (format, codec, ext, len) in [
        (AudioFormat::Ogg, "vorbis", "ogg", 50.0),
        (AudioFormat::Ac3, "ac3", "ac3", 50.0),
        (AudioFormat::M4b, "aac", "m4b", 50.0),
        (AudioFormat::M4r, "aac", "m4r", 30.0),
    ] {
        let j = c.run(&[&src], Options { output: Output::Audio { format, bitrate: None }, ..Options::default() }).await;
        let m = c.look(&j).await;
        assert_eq!(m.audio.as_deref(), Some(codec));
        assert!(j.files[0].name.ends_with(ext) && (m.duration - len).abs() < 0.3, "{format:?} {}", m.duration);
    }
}

#[tokio::test]
async fn backwards_and_there_and_back() {
    let Some(c) = ctx().await else { return };
    let src = c.make("ramp.mp4", Some(RAMP), Some("aevalsrc='sin(2*PI*440*t)*t/4':d=4"), X264);
    let (j, m) = c.edit(&src, Edit { play: Play::Backward, ..Edit::default() }).await;
    let p = path(&j);
    assert!((m.duration - 4.0).abs() < 0.25, "{}", m.duration);
    assert!(c.luma(&p, 0.2, "null") > c.luma(&p, 2.0, "null") + 40.0 && c.luma(&p, 2.0, "null") > c.luma(&p, 3.7, "null") + 40.0);
    assert!(c.loud(&p, 0.2, 0.5, "") > c.loud(&p, 3.2, 0.5, "") + 6.0, "the sound is turned around too");
    let (j, m) = c.edit(&src, Edit { play: Play::Boomerang, loops: 2, ..Edit::default() }).await;
    let p = path(&j);
    assert!((m.duration - 16.0).abs() < 0.6, "{}", m.duration);
    for (bright, dark) in [(3.8, 0.2), (4.4, 7.7), (11.8, 8.3)] {
        assert!(c.luma(&p, bright, "null") > c.luma(&p, dark, "null") + 60.0, "{bright} {dark}");
    }
    let mp3 = Output::Audio { format: AudioFormat::Mp3, bitrate: None };
    let j = c.run(&[&src], Options { output: mp3, edit: Edit { loops: 3, ..Edit::default() }, ..Options::default() }).await;
    assert!((c.look(&j).await.duration - 12.0).abs() < 0.4);
    let part = Options { clips: vec![Clip { start: 1.0, end: 2.0, name: None }], edit: Edit { loops: 2, ..Edit::default() }, ..Options::default() };
    let j = c.run(&[&src], part).await;
    assert!((c.look(&j).await.duration - 2.0).abs() < 0.2);
}

#[tokio::test]
async fn silence_is_cut_out_of_picture_and_sound() {
    let Some(c) = ctx().await else { return };
    // Sound for two seconds, nothing for two, sound for two.
    let src = c.make("talk.mp4", Some("testsrc2=s=320x180:r=30:d=6"), Some("aevalsrc='if(between(t,2,4),0,sin(2*PI*440*t)/2)':d=6"), X264);
    let (j, m) = c.edit(&src, Edit { cut_silence: true, ..Edit::default() }).await;
    assert!((m.duration - 4.3).abs() < 0.35, "{}", m.duration);
    assert!(c.loud(&path(&j), 0.0, 4.0, "") > -16.0);
    let mp3 = Output::Audio { format: AudioFormat::Mp3, bitrate: None };
    let j = c.run(&[&src], Options { output: mp3, edit: Edit { cut_silence: true, ..Edit::default() }, ..Options::default() }).await;
    assert!((c.look(&j).await.duration - 4.3).abs() < 0.35);
    let loud = c.make("loud.mp4", Some(TEST), Some("sine=440:d=4"), X264);
    let (_, m) = c.edit(&loud, Edit { cut_silence: true, ..Edit::default() }).await;
    assert!((m.duration - 4.0).abs() < 0.2, "nothing to cut");
}

#[tokio::test]
async fn bars_shapes_and_writing() {
    let Some(c) = ctx().await else { return };
    let boxed = c.make("boxed.mp4", Some("testsrc2=s=640x270:r=30:d=4,pad=640:360:0:45:black"), None, &X264[..6]);
    let (_, m) = c.edit(&boxed, Edit { cut_bars: true, ..Edit::default() }).await;
    assert!(m.width == 640 && (266..=274).contains(&m.height), "{}x{}", m.width, m.height);
    let src = c.make("white.mp4", Some("color=white:s=640x360:r=30:d=2"), None, &X264[..6]);
    let (j, m) = c.edit(&src, Edit { shape: Shape::Tall, fill: Fill::Bars, ..Edit::default() }).await;
    assert!(m.height > m.width && c.luma(&path(&j), 0.5, "crop=iw:ih/10:0:0") < 30.0, "{}x{}", m.width, m.height);
    let (j, m) = c.edit(&src, Edit { shape: Shape::Tall, fill: Fill::Blur, ..Edit::default() }).await;
    assert!(m.height > m.width && c.luma(&path(&j), 0.5, "crop=iw:ih/10:0:0") > 200.0, "{}x{}", m.width, m.height);
    assert!((f64::from(m.width) / f64::from(m.height) - 9.0 / 16.0).abs() < 0.02);
    let (_, m) = c.edit(&src, Edit { shape: Shape::Square, fill: Fill::Blur, turn: 1, ..Edit::default() }).await;
    assert_eq!(m.width, m.height);
    let black = c.make("black.mp4", Some("color=black:s=640x360:r=30:d=2"), None, &X264[..6]);
    for (corner, here, there) in [
        (Corner::TopLeft, "crop=iw/2:ih/8:0:0", "crop=iw/2:ih/8:iw/2:ih*7/8"),
        (Corner::BottomRight, "crop=iw/2:ih/8:iw/2:ih*7/8", "crop=iw/2:ih/8:0:0"),
    ] {
        let edit = Edit { text: "{\\fs200}My channel, 100% \\N real".into(), corner, ..Edit::default() };
        let j = c.run(&[&black], Options { edit, ..Options::default() }).await;
        if c.lacks("subtitles", &j).await {
            return;
        }
        assert!(c.luma(&path(&j), 0.5, here) > c.luma(&path(&j), 0.5, there) + 1.0, "{corner:?}");
        assert!(c.luma(&path(&j), 0.5, there) < 20.0, "commands in the text do nothing");
    }
}

#[tokio::test]
async fn light_fades_and_rate() {
    let Some(c) = ctx().await else { return };
    let src = c.make("grey.mp4", Some("color=gray:s=320x180:r=30:d=4"), Some("sine=440:d=4"), X264);
    let (j, _) = c.edit(&src, Edit { brightness: 0.3, ..Edit::default() }).await;
    assert!(c.luma(&path(&j), 1.0, "null") > c.luma(&src, 1.0, "null") + 40.0);
    let (j, m) = c.edit(&src, Edit { fade_in: 1.0, fade_out: 1.0, speed: 0.5, ..Edit::default() }).await;
    let p = path(&j);
    assert!((m.duration - 8.0).abs() < 0.35);
    assert!(c.luma(&p, 0.0, "null") < 40.0 && c.luma(&p, 4.0, "null") > 100.0 && c.luma(&p, 7.85, "null") < 60.0);
    assert!(c.loud(&p, 0.0, 0.2, "") < c.loud(&p, 4.0, 0.2, "") - 8.0 && c.loud(&p, 7.8, 0.2, "") < c.loud(&p, 4.0, 0.2, "") - 8.0);
    let (_, m) = c.edit(&src, Edit { fps: 10, saturation: 0.0, sharpen: true, steady: true, ..Edit::default() }).await;
    assert!((m.duration - 4.0).abs() < 0.3);
}

#[tokio::test]
async fn sound_tools() {
    let Some(c) = ctx().await else { return };
    let audio = |edit: Edit| Options { output: Output::Audio { format: AudioFormat::Wav, bitrate: None }, edit, ..Options::default() };
    // A voice in the middle, an instrument on the left.
    let src = c.make("song.wav", None, Some("aevalsrc='sin(2*PI*400*t)/4+sin(2*PI*3000*t)/4|sin(2*PI*400*t)/4':d=4:s=48000"), &[]);
    let voice = "highpass=f=200,lowpass=f=900,lowpass=f=900,";
    let j = c.run(&[&src], audio(Edit { karaoke: true, ..Edit::default() })).await;
    c.look(&j).await;
    assert!(c.loud(&path(&j), 0.5, 2.0, voice) < c.loud(&src, 0.5, 2.0, voice) - 15.0, "the voice is gone");
    let band = "highpass=f=2500,highpass=f=2500,";
    assert!(c.loud(&path(&j), 0.5, 2.0, band) > c.loud(&src, 0.5, 2.0, band) - 8.0, "the rest is not");
    let j = c.run(&[&src], audio(Edit { pitch: 12.0, ..Edit::default() })).await;
    let m = c.look(&j).await;
    assert!((m.duration - 4.0).abs() < 0.1, "only the pitch changes");
    let octave = "bandpass=f=800:width_type=h:w=60,";
    assert!(c.loud(&path(&j), 0.5, 2.0, octave) > c.loud(&src, 0.5, 2.0, octave) + 10.0);
    let j = c.run(&[&src], audio(Edit { mono: true, ..Edit::default() })).await;
    assert_eq!(c.look(&j).await.channels, 1);
    let noisy = c.make("noisy.wav", None, Some("anoisesrc=d=4:a=0.01:c=pink"), &[]);
    let j = c.run(&[&noisy], audio(Edit { clean_sound: true, ..Edit::default() })).await;
    assert!(c.loud(&path(&j), 1.5, 2.0, "") < c.loud(&noisy, 1.5, 2.0, "") - 6.0);
    let low = c.make("low.wav", None, Some("sine=60:d=3"), &[]);
    let j = c.run(&[&low], audio(Edit { bass: 8.0, ..Edit::default() })).await;
    assert!(c.loud(&path(&j), 1.0, 1.0, "") > c.loud(&low, 1.0, 1.0, "") + 3.0);
}

fn image(format: ImageFormat, at: f64, every: f64, sheet: bool, width: u32) -> Options {
    Options { output: Output::Image { format, at, every, sheet, width }, ..Options::default() }
}

#[tokio::test]
async fn pictures_out_of_videos_and_of_pictures() {
    let Some(c) = ctx().await else { return };
    let src = c.make("100% real.mp4", Some(RAMP), None, &X264[..6]);
    let one = c.run(&[&src], image(ImageFormat::Png, 3.0, 0.0, false, 0)).await;
    assert_eq!((one.files.len(), one.files[0].name.as_str()), (1, "100% real.png"));
    assert!(c.luma(&path(&one), 0.0, "null") > 130.0, "the moment asked for");
    let late = c.run(&[&src], image(ImageFormat::Jpg, 99.0, 0.0, false, 0)).await;
    assert_eq!(late.state, JobState::Done, "{:?}", late.error);
    let many = c.run(&[&src], image(ImageFormat::Jpg, 0.0, 1.0, false, 160)).await;
    assert_eq!(many.files.len(), 4, "{:?}", many.files);
    let sheet = c.run(&[&src], image(ImageFormat::Jpg, 0.0, 0.0, true, 0)).await;
    let m = c.look(&sheet).await;
    assert!(m.still && m.width > 1200 && m.height > 800, "{}x{}", m.width, m.height);
    for (f, ext) in [(ImageFormat::Jpg, "jpg"), (ImageFormat::Png, "png"), (ImageFormat::Webp, "webp"), (ImageFormat::Avif, "avif")] {
        let j = c.run(&[&path(&one)], image(f, 0.0, 0.0, false, 100)).await;
        if f == ImageFormat::Webp && c.lacks("libwebp", &j).await {
            continue;
        }
        let m = c.look(&j).await;
        assert!(j.files[0].name.ends_with(ext) && m.still && m.width == 100, "{f:?} {}", m.width);
        let back = c.run(&[&path(&j)], image(ImageFormat::Png, 0.0, 0.0, false, 0)).await;
        assert_eq!(c.look(&back).await.width, 100, "{f:?} can be read again");
    }
    // A playlist dressed up as a picture must not make ffmpeg read other files.
    let trick = c.dir.path().join("trick.png");
    std::fs::write(&trick, "#EXTM3U\n#EXTINF:1,\nfile:///etc/passwd\n").unwrap();
    assert_eq!(c.run(&[&trick], image(ImageFormat::Png, 0.0, 0.0, false, 0)).await.state, JobState::Failed);
}

#[tokio::test]
async fn animated_webp() {
    let Some(c) = ctx().await else { return };
    let src = c.make("a.mp4", Some(TEST), None, &X264[..6]);
    let o = Output::Gif { start: 0.0, end: 2.0, fps: 10, width: 320, repeat: true, webp: true };
    let j = c.run(&[&src], Options { output: o, ..Options::default() }).await;
    if c.lacks("libwebp_anim", &j).await {
        return;
    }
    assert_eq!(j.state, JobState::Done, "{:?}", j.error);
    let bytes = std::fs::read(path(&j)).unwrap();
    assert!(j.files[0].name.ends_with(".webp") && bytes.windows(4).filter(|w| w == b"ANMF").count() >= 15);
}

#[tokio::test]
async fn documents_and_slide_shows() {
    let Some(c) = ctx().await else { return };
    let a = c.make("a.png", Some("color=red@0.5:s=300x200,format=rgba"), None, &["-frames:v", "1"]);
    let b = c.make("b.jpg", Some("color=white:s=200x400"), None, &["-frames:v", "1"]);
    let j = c.run(&[&a, &b], Options { output: Output::Pdf, ..Options::default() }).await;
    assert_eq!(j.state, JobState::Done, "{:?}", j.error);
    let pdf = std::fs::read(path(&j)).unwrap();
    assert!(pdf.starts_with(b"%PDF") && String::from_utf8_lossy(&pdf).contains("/Count 2"));
    let m = c.look(&c.run(&[&a, &b], Options::default()).await).await;
    assert!(m.video.as_deref() == Some("h264") && (m.duration - 8.0).abs() < 0.4 && m.audio.is_none(), "{m:?}");
    let song = c.make("song.mp3", None, Some("sine=440:d=9"), &[]);
    let j = c.run(&[&a, &b, &song], Options::default()).await;
    let m = c.look(&j).await;
    assert!((m.duration - 9.0).abs() < 0.5 && m.audio.as_deref() == Some("aac"), "{m:?}");
    assert!(c.luma(&path(&j), 8.0, "crop=iw/8:ih/8:iw*7/16:ih*7/16") > 200.0, "the second picture is seen");
    let m = c.look(&c.run(&[&b, &song], Options::default()).await).await;
    assert!((m.duration - 9.0).abs() < 0.5 && m.height == 1920, "{m:?}");
    let clip = c.make("v.mp4", Some(TEST), None, &X264[..6]);
    assert_eq!(c.run(&[&a, &clip], Options::default()).await.state, JobState::Failed);
}

#[tokio::test]
async fn one_file_becomes_parts() {
    let Some(c) = ctx().await else { return };
    let src = c.make("long.mp3", None, Some("sine=440:d=150"), &[]);
    let o = Options { output: Output::Audio { format: AudioFormat::Mp3, bitrate: None }, split_every: 1, ..Options::default() };
    let j = c.run(&[&src], o).await;
    let mut lengths = Vec::new();
    for f in &j.files {
        lengths.push(convert::probe(&c.tools, f.path.as_ref().unwrap()).await.unwrap().duration.round() as u32);
    }
    lengths.sort_unstable();
    assert_eq!(lengths, [30, 60, 60], "{:?}", j.error);
}

#[tokio::test]
async fn joined_files_get_chapters_and_lose_nothing() {
    let Some(c) = ctx().await else { return };
    let part = |n: u32| c.make(&format!("Part {n}; a=b.mp3"), None, Some(&format!("sine={}:d=3", 300 * n)), &["-c:a", "libmp3lame"]);
    let parts: Vec<PathBuf> = (1..=3).map(part).collect();
    let refs: Vec<&Path> = parts.iter().map(PathBuf::as_path).collect();
    let mp3 = Options { output: Output::Audio { format: AudioFormat::Mp3, bitrate: None }, ..Options::default() };
    let j = c.run(&refs, mp3).await;
    let m = c.look(&j).await;
    assert!((m.duration - 9.0).abs() < 0.4, "{}", m.duration);
    let seen = Command::new(c.tools.find(Tool::Ffmpeg).unwrap().with_file_name("ffprobe"))
        .args(["-v", "error", "-show_chapters", "-of", "json"])
        .arg(path(&j))
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&seen.stdout).unwrap();
    let titles: Vec<&str> = v["chapters"].as_array().unwrap().iter().filter_map(|c| c["tags"]["title"].as_str()).collect();
    assert_eq!(titles, ["Part 1; a=b", "Part 2; a=b", "Part 3; a=b"]);
    // More than fit into one go.
    let small = c.make("s.mp4", Some("testsrc2=s=64x48:r=10:d=0.5"), Some("sine=440:d=0.5"), X264);
    let other = c.make("o.mp4", Some("testsrc2=s=64x64:r=10:d=0.5"), Some("sine=440:d=0.5"), X264);
    let many: Vec<&Path> = (0..45).map(|i| if i == 44 { other.as_path() } else { small.as_path() }).collect();
    let m = c.look(&c.run(&many, Options::default()).await).await;
    assert!((m.duration - 22.5).abs() < 2.5 && m.width == 64 && m.height == 48, "{m:?}");
}

#[tokio::test]
async fn text_out_of_subtitles() {
    let Some(c) = ctx().await else { return };
    let src = c.make("plain.mp4", Some(TEST), None, &X264[..6]);
    let srt = c.dir.path().join("s.srt");
    std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\nHello\n\n2\n00:00:01,000 --> 00:00:02,000\nthere\n").unwrap();
    let with = c.dir.path().join("with.mkv");
    c.ffmpeg(&["-i", src.to_str().unwrap(), "-i", srt.to_str().unwrap(), "-c", "copy", "-c:s", "srt", with.to_str().unwrap()]);
    let j = c.run(&[&with], Options { output: Output::Text { timed: false }, ..Options::default() }).await;
    assert_eq!(std::fs::read_to_string(path(&j)).unwrap(), "Hello there\n");
    let j = c.run(&[&with], Options { output: Output::Text { timed: true }, ..Options::default() }).await;
    assert!(j.files[0].name.ends_with(".srt"));
    assert_eq!(c.run(&[&src], Options { output: Output::Text { timed: true }, ..Options::default() }).await.state, JobState::Failed);
}

#[tokio::test]
async fn a_watched_folder_converts_what_lands_in_it() {
    let Some(c) = ctx().await else { return };
    let inbox = c.dir.path().join("inbox");
    std::fs::create_dir(&inbox).unwrap();
    std::fs::copy(c.make("old.wav", None, Some("sine=440:d=1"), &[]), inbox.join("old.wav")).unwrap();
    let mp3 = Options { output: Output::Audio { format: AudioFormat::Mp3, bitrate: None }, ..Options::default() };
    let s = c.service.settings();
    c.service.set_settings(Settings { watched: vec![Watched { path: inbox.clone(), options: mp3, paused: false }], ..s }).unwrap();
    tokio::time::sleep(Duration::from_millis(4500)).await;
    std::fs::copy(c.make("new.wav", None, Some("sine=440:d=1"), &[]), inbox.join("new.wav")).unwrap();
    std::fs::write(inbox.join("notes.txt"), "x").unwrap();
    for _ in 0..200 {
        let jobs = c.service.jobs("local");
        if jobs.first().is_some_and(|j| j.state == JobState::Done) {
            assert_eq!((jobs.len(), jobs[0].files[0].name.as_str()), (1, "new.mp3"));
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("{:?}", c.service.jobs("local"));
}

#[tokio::test]
async fn a_batch_ends_with_a_list_and_one_file() {
    let Some(c) = ctx().await else { return };
    let batch = Batch { id: "b1".into(), title: "My mix: 1/2".into(), join: true, list: true };
    let jobs: Vec<NewJob> = (1..=2)
        .map(|i| {
            let p = c.make(&format!("Song {i}.wav"), None, Some(&format!("sine={}:d=2", 300 * i)), &[]);
            let options = Options {
                output: Output::Audio { format: AudioFormat::M4a, bitrate: None },
                index: Some(i),
                group: Some("My mix".into()),
                ..Options::default()
            };
            NewJob { input: Some(p), batch: Some(batch.clone()), ..NewJob::link("", None, options) }
        })
        .collect();
    for j in c.service.add("local", jobs).unwrap() {
        assert_eq!(c.wait(&j.id).await.state, JobState::Done);
    }
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        if c.service.jobs("local").len() == 3 && c.service.jobs("local").iter().all(|j| j.state == JobState::Done) {
            break;
        }
    }
    let dir = c.dir.path().join("out/My mix");
    let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    assert_eq!(names, ["My mix_ 1_2.m3u8", "My mix_ 1_2.m4a", "Song 1.m4a", "Song 2.m4a"], "{:?}", c.service.jobs("local"));
    let list = std::fs::read_to_string(dir.join("My mix_ 1_2.m3u8")).unwrap();
    assert!(list.starts_with("#EXTM3U\n") && list.contains("\nSong 1.m4a\n") && list.find("Song 1") < list.find("Song 2"));
    let m = convert::probe(&c.tools, &dir.join("My mix_ 1_2.m4a")).await.unwrap();
    assert!((m.duration - 4.0).abs() < 0.3, "{}", m.duration);
}

#[tokio::test]
async fn order_hours_and_starting_anyway() {
    let Some(c) = ctx().await else { return };
    // Hours that are never now: an hour that begins in ten hours.
    let minute = {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        // Whatever the time zone, both of these are far enough from now to test one of them.
        u16::try_from(t / 60 % 1440).unwrap()
    };
    let s = c.service.settings();
    let mut resting = false;
    for shift in [600u16, 60, 120, 1200] {
        let from = (minute + shift) % 1440;
        c.service.set_settings(Settings { hours: Hours { on: true, from, to: (from + 1) % 1440, days: 0x7f, slow: 0 }, ..s.clone() }).unwrap();
        resting = c.service.resting();
        if resting {
            break;
        }
    }
    assert!(resting);
    let new: Vec<NewJob> =
        (0..3).map(|i| NewJob::link(format!("http://127.0.0.1:9/{i}.bin"), None, Options { output: Output::File, ..Options::default() })).collect();
    let ids: Vec<String> = c.service.add("local", new).unwrap().into_iter().map(|j| j.id).collect();
    tokio::time::sleep(Duration::from_millis(1300)).await;
    assert!(c.service.jobs("local").iter().all(|j| j.state == JobState::Queued), "they wait for their hours");
    c.service.reorder("local", &ids[2], Move::First).unwrap();
    c.service.reorder("local", &ids[0], Move::Down).unwrap();
    let mut line = c.service.jobs("local");
    line.sort_by_key(|j| (-j.rank, j.created_at, j.id.clone()));
    assert_eq!(line.iter().map(|j| j.id.clone()).collect::<Vec<_>>(), [ids[2].clone(), ids[1].clone(), ids[0].clone()]);
    c.service.resume("local", &ids[1]).unwrap();
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        if c.service.job("local", &ids[1]).unwrap().state != JobState::Queued {
            break;
        }
    }
    assert_ne!(c.service.job("local", &ids[1]).unwrap().state, JobState::Queued, "started although it is not time");
    assert_eq!(c.service.job("local", &ids[0]).unwrap().state, JobState::Queued);
    assert!(c.service.reschedule("local", &ids[0], 5).is_err());
    c.service.reschedule("local", &ids[0], 4_000_000_000).unwrap();
    let j = c.service.job("local", &ids[0]).unwrap();
    assert_eq!((j.state, j.start_at), (JobState::Scheduled, Some(4_000_000_000)));
    assert!(c.service.reorder("somebody else", &ids[0], Move::First).is_err());
}

#[tokio::test]
async fn copied_links_are_only_taken_when_wanted() {
    let Some(c) = ctx().await else { return };
    assert!(c.service.catch("https://example.com/a.mp4").await.is_none() && c.service.caught().is_empty(), "off by default");
    c.service.set_settings(Settings { catch: Catch::Ask, ..c.service.settings() }).unwrap();
    c.service.catch("my password is hunter2").await;
    c.service.catch("https://example.com/reset/a.mp4?token=1").await;
    assert!(c.service.caught().is_empty());
    c.service.catch("http://127.0.0.1:9/a.mp4").await;
    let all = c.service.caught();
    assert_eq!((all.len(), all[0].kind), (1, CaughtKind::Failed));
    c.service.catch("http://127.0.0.1:9/a.mp4").await;
    assert_eq!(c.service.caught().len(), 1, "once is enough");
    assert!(c.service.jobs("local").is_empty());
    c.service.drop_caught(&[all[0].id.clone()]);
    assert!(c.service.caught().is_empty());
}

#[tokio::test]
async fn half_the_size_really_is_smaller() {
    let Some(c) = ctx().await else { return };
    // Already frugal, so quality alone would make it larger.
    let src = c.make(
        "frugal.mp4",
        Some("testsrc2=s=1280x720:r=30:d=6"),
        Some("sine=440:d=6"),
        &["-c:v", "libx264", "-crf", "34", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "64k"],
    );
    let before = convert::probe(&c.tools, &src).await.unwrap();
    let small =
        Options { output: Output::Video { container: Container::Mp4, max_height: None, compatible: true, codec: Codec::H265 }, ..Options::default() };
    let m = c.look(&c.run(&[&src], small).await).await;
    assert!(m.size < before.size * 8 / 10, "{} of {}", m.size, before.size);
    assert_eq!((m.width, m.height, m.video.as_deref()), (1280, 720, Some("hevc")));
}

#[tokio::test]
async fn compress_measures_quality_and_fits_sizes() {
    let Some(c) = ctx().await else { return };
    // Wastefully stored, as phones and screen recorders do.
    let src = c.make(
        "big.mp4",
        Some("testsrc2=s=640x360:r=30:d=8"),
        Some("sine=440:d=8"),
        &["-c:v", "libx264", "-crf", "6", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "256k"],
    );
    let size = std::fs::metadata(&src).unwrap().len();
    let squeeze = Output::Compress { level: Squeeze::Balanced, codec: Codec::Auto, everywhere: false, fast: false };
    let j = c.run(&[&src], Options { output: squeeze.clone(), ..Options::default() }).await;
    let m = c.look(&j).await;
    assert!(j.files[0].size < size / 2, "{} of {size}", j.files[0].size);
    assert!(m.video.as_deref() == Some("hevc") && m.audio.is_some() && (m.duration - 8.0).abs() < 0.5 && m.width == 640, "{m:?}");
    assert!(j.note.as_deref().is_some_and(|n| n.contains("% smaller") && n.contains("by ")), "{:?}", j.note);

    let j = c.run(&[&src], Options { output: squeeze.clone(), max_mb: Some(1), ..Options::default() }).await;
    let m = c.look(&j).await;
    assert!(j.files[0].size <= 1_000_000 && m.audio.is_some(), "{} bytes", j.files[0].size);

    let older = Output::Compress { level: Squeeze::Strong, codec: Codec::Auto, everywhere: true, fast: false };
    let j = c.run(&[&src], Options { output: older, ..Options::default() }).await;
    assert_eq!(c.look(&j).await.video.as_deref(), Some("h264"));

    // Already lean: refusing beats a larger "smaller" file.
    let lean = c.make("lean.mp4", Some("color=gray:s=320x180:r=30:d=4"), None, &["-c:v", "libx265", "-crf", "40", "-tag:v", "hvc1"]);
    let j = c.run(&[&lean], Options { output: squeeze, ..Options::default() }).await;
    assert_eq!(j.state, JobState::Failed);
    assert!(j.error.as_ref().is_some_and(|e| e.message.contains("already compressed")), "{:?}", j.error);
}
