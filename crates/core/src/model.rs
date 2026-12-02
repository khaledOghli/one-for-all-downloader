//! Data exchanged between the engine, the HTTP API, the desktop bridge and the UI.

use crate::error::ErrorCode;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// What a link (or search phrase) turned out to be.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Resolved {
    Media(MediaInfo),
    Collection(Collection),
    File(FileInfo),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaInfo {
    pub url: String,
    pub title: String,
    pub site: String,
    pub uploader: Option<String>,
    pub duration: Option<f64>,
    pub thumbnail: Option<String>,
    pub live: bool,
    pub has_video: bool,
    pub has_audio: bool,
    pub qualities: Vec<Quality>,
    pub subtitles: Vec<Subtitle>,
    pub chapters: Vec<Chapter>,
    pub audio_languages: Vec<String>,
    /// Something small the interface can play, for finding the right moment.
    pub preview: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Quality {
    pub height: u32,
    pub fps: u32,
    pub hdr: bool,
    /// Estimated size of video plus best audio, in bytes.
    pub size: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Subtitle {
    pub lang: String,
    pub name: String,
    pub auto: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Chapter {
    pub title: String,
    pub start: f64,
    pub end: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CollectionSource {
    Playlist,
    Search,
    Page,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Collection {
    pub url: String,
    pub title: String,
    pub site: String,
    pub source: CollectionSource,
    pub entries: Vec<Entry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EntryKind {
    Media,
    Image,
    Video,
    Audio,
    Document,
    Archive,
}

impl EntryKind {
    /// Entries of these kinds are plain files fetched by the native engine.
    pub fn is_file(self) -> bool {
        self != Self::Media
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub url: String,
    pub title: String,
    pub kind: EntryKind,
    pub duration: Option<f64>,
    pub thumbnail: Option<String>,
    pub uploader: Option<String>,
    /// Set when several media share one page: which of them this is.
    pub item: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileInfo {
    pub url: String,
    pub name: String,
    pub size: Option<u64>,
    pub mime: Option<String>,
    pub resumable: bool,
    /// What the name alone tells, before downloading.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub safety: Option<crate::safety::Safety>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Container {
    #[default]
    Mp4,
    Mkv,
    Webm,
    Mov,
    Avi,
    Original,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AudioFormat {
    #[default]
    Mp3,
    M4a,
    Aac,
    Opus,
    Flac,
    Alac,
    Wav,
    Aiff,
    Wma,
    Ogg,
    Ac3,
    /// Audiobook.
    M4b,
    /// iPhone ringtone.
    M4r,
    Original,
}

/// How the picture is stored, when it should not be what plays everywhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Codec {
    #[default]
    Auto,
    /// About half the size of H.264. Plays on everything from about 2017 on.
    H265,
    /// Smaller still, for new devices and browsers.
    Av1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ImageFormat {
    #[default]
    Jpg,
    Png,
    Webp,
    Avif,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Output {
    Video {
        #[serde(default)]
        container: Container,
        #[serde(default)]
        max_height: Option<u32>,
        /// Make sure the file is H.264/AAC, converting whatever is not, so it
        /// plays on every device.
        #[serde(default = "yes")]
        compatible: bool,
        #[serde(default)]
        codec: Codec,
    },
    Audio {
        #[serde(default)]
        format: AudioFormat,
        /// kbps; `None` keeps the best quality the encoder offers.
        #[serde(default)]
        bitrate: Option<u32>,
    },
    Gif {
        start: f64,
        end: f64,
        #[serde(default = "default_fps")]
        fps: u32,
        #[serde(default = "default_gif_width")]
        width: u32,
        #[serde(default = "yes")]
        repeat: bool,
        /// Animated WebP: a third of the size, more colours.
        #[serde(default)]
        webp: bool,
    },
    /// Pictures out of a video, or a picture in another format.
    Image {
        #[serde(default)]
        format: ImageFormat,
        /// One picture from this second on …
        #[serde(default)]
        at: f64,
        /// … or one every so many seconds, if above 0 …
        #[serde(default)]
        every: f64,
        /// … or all of it on one page of small pictures.
        #[serde(default)]
        sheet: bool,
        /// 0 keeps the size.
        #[serde(default)]
        width: u32,
    },
    /// Pictures as the pages of one document.
    Pdf,
    /// What is said: the subtitles as text.
    Text {
        /// Keep the times (SRT) instead of plain text.
        #[serde(default)]
        timed: bool,
    },
    /// A plain file, fetched byte for byte by the native engine.
    File,
    /// Smaller, while it still looks the same: the quality is measured, not
    /// guessed. With a size limit (`max_mb`), it is made to fit that instead.
    Compress {
        #[serde(default)]
        level: Squeeze,
        /// H.265 unless AV1 is asked for.
        #[serde(default)]
        codec: Codec,
        /// H.264, for devices older than about 2017. Larger.
        #[serde(default)]
        everywhere: bool,
        /// Use the graphics chip: many times faster, about twice the size. Pays off
        /// on recordings from phones and cameras, rarely on video from websites.
        #[serde(default)]
        fast: bool,
    },
}

/// How much smaller, against how much of the look is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Squeeze {
    /// No difference anyone would see.
    Light,
    /// Looks the same unless compared side by side.
    #[default]
    Balanced,
    /// Small; fine detail softens a little.
    Strong,
    /// As small as it still looks fine on a phone.
    Smallest,
}

fn default_fps() -> u32 {
    15
}
fn default_gif_width() -> u32 {
    480
}
fn yes() -> bool {
    true
}

impl Default for Output {
    fn default() -> Self {
        Self::Video { container: Container::Mp4, max_height: None, compatible: true, codec: Codec::Auto }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub start: f64,
    pub end: f64,
    /// Becomes part of the file name, e.g. the chapter it is.
    #[serde(default)]
    pub name: Option<String>,
}

/// What the person typed over the information that comes with the media.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Tags {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub genre: String,
    pub track: String,
    pub year: String,
}

impl Tags {
    /// The filled-in ones, as ffmpeg names them.
    pub fn pairs(&self) -> Vec<(&'static str, String)> {
        [
            ("title", &self.title),
            ("artist", &self.artist),
            ("album", &self.album),
            ("album_artist", &self.album_artist),
            ("genre", &self.genre),
            ("track", &self.track),
            ("date", &self.year),
        ]
        .into_iter()
        .map(|(k, v)| (k, v.chars().filter(|c| !c.is_control()).take(300).collect::<String>().trim().to_string()))
        .filter(|(_, v)| !v.is_empty())
        .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Shape {
    #[default]
    Keep,
    /// 9:16, for stories and shorts.
    Tall,
    /// 4:5
    Portrait,
    Square,
    /// 16:9
    Wide,
}

impl Shape {
    pub fn ratio(self) -> Option<(u32, u32)> {
        match self {
            Self::Keep => None,
            Self::Tall => Some((9, 16)),
            Self::Portrait => Some((4, 5)),
            Self::Square => Some((1, 1)),
            Self::Wide => Some((16, 9)),
        }
    }
}

/// What happens to the parts that do not fit the shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Fill {
    #[default]
    Crop,
    Bars,
    /// The picture itself, large and out of focus.
    Blur,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Play {
    #[default]
    Forward,
    Backward,
    /// There and back again.
    Boomerang,
}

/// Where writing goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Corner {
    #[default]
    BottomRight,
    BottomLeft,
    Bottom,
    TopRight,
    TopLeft,
    Top,
    Middle,
}

/// Changes to the picture and the sound themselves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Edit {
    /// Clockwise, in quarter turns.
    pub turn: u8,
    pub mirror: bool,
    pub shape: Shape,
    pub fill: Fill,
    /// 1 = as it is, 2 = twice as fast.
    pub speed: f64,
    /// 1 = as it is, 2 = twice as loud.
    pub volume: f64,
    pub mute: bool,
    /// Draw the subtitles into the picture, for players and apps without them.
    pub burn_subtitles: bool,
    /// Seconds.
    pub fade_in: f64,
    pub fade_out: f64,
    pub play: Play,
    pub loops: u32,
    /// Take out the moments when nothing is heard.
    pub cut_silence: bool,
    /// Take out hiss and hum.
    pub clean_sound: bool,
    pub mono: bool,
    /// Semitones.
    pub pitch: f64,
    /// Decibels.
    pub bass: f64,
    /// Take out what is in the middle of the stereo picture, usually the voice.
    pub karaoke: bool,
    pub brightness: f64,
    pub contrast: f64,
    pub saturation: f64,
    pub sharpen: bool,
    /// Less shaking.
    pub steady: bool,
    /// Cut off the black bars around the picture.
    pub cut_bars: bool,
    /// 0 keeps the frame rate.
    pub fps: u32,
    pub text: String,
    pub corner: Corner,
}

impl Default for Edit {
    fn default() -> Self {
        Self {
            turn: 0,
            mirror: false,
            shape: Shape::Keep,
            fill: Fill::Crop,
            speed: 1.0,
            volume: 1.0,
            mute: false,
            burn_subtitles: false,
            fade_in: 0.0,
            fade_out: 0.0,
            play: Play::Forward,
            loops: 1,
            cut_silence: false,
            clean_sound: false,
            mono: false,
            pitch: 0.0,
            bass: 0.0,
            karaoke: false,
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            sharpen: false,
            steady: false,
            cut_bars: false,
            fps: 0,
            text: String::new(),
            corner: Corner::BottomRight,
        }
    }
}

impl Edit {
    pub fn validate(&self) -> crate::Result<()> {
        let fine = [
            ((0.25..=4.0).contains(&self.speed), "The speed can be between a quarter and four times"),
            ((0.0..=4.0).contains(&self.volume), "The volume can be between 0 and 400 %"),
            (self.turn <= 3, "Turn it by up to three quarters"),
            ((0.0..=30.0).contains(&self.fade_in) && (0.0..=30.0).contains(&self.fade_out), "Fades can take up to 30 seconds"),
            ((1..=20).contains(&self.loops), "It can be repeated up to 20 times"),
            ((-12.0..=12.0).contains(&self.pitch), "The pitch can change by up to 12 semitones"),
            ((-12.0..=12.0).contains(&self.bass), "The bass can change by up to 12 dB"),
            ((-1.0..=1.0).contains(&self.brightness), "The brightness can be between -100 and 100 %"),
            ((0.0..=3.0).contains(&self.contrast) && (0.0..=3.0).contains(&self.saturation), "Contrast and colour can be between 0 and 300 %"),
            (self.fps == 0 || (1..=120).contains(&self.fps), "The frame rate can be between 1 and 120"),
            (self.text.chars().count() <= 200, "The writing can be up to 200 characters long"),
        ];
        match fine.into_iter().find(|(ok, _)| !ok) {
            Some((_, why)) => Err(crate::Error::invalid(why)),
            None => Ok(()),
        }
    }

    pub fn picture(&self) -> bool {
        self.turn != 0
            || self.mirror
            || self.shape != Shape::Keep
            || self.burn_subtitles
            || self.graded()
            || self.sharpen
            || self.steady
            || self.cut_bars
            || self.fps != 0
            || !self.text.trim().is_empty()
            || self.timed()
    }

    pub fn sound(&self) -> bool {
        (self.volume - 1.0).abs() > 0.001
            || self.clean_sound
            || self.mono
            || self.karaoke
            || self.pitch.abs() > 0.001
            || self.bass.abs() > 0.001
            || self.timed()
    }

    /// Changes when something is seen or heard.
    fn timed(&self) -> bool {
        self.paced() || self.fade_in > 0.0 || self.fade_out > 0.0 || self.rebuilt() || self.cut_silence
    }

    /// Needs the material in another order first.
    pub fn rebuilt(&self) -> bool {
        self.play != Play::Forward || self.loops > 1
    }

    pub fn graded(&self) -> bool {
        self.brightness.abs() > 0.001 || (self.contrast - 1.0).abs() > 0.001 || (self.saturation - 1.0).abs() > 0.001
    }

    pub fn paced(&self) -> bool {
        (self.speed - 1.0).abs() > 0.001
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Options {
    pub output: Output,
    pub subtitles: Vec<String>,
    pub auto_subtitles: bool,
    pub embed_subtitles: bool,
    pub clips: Vec<Clip>,
    pub split_chapters: bool,
    pub embed_metadata: bool,
    pub embed_thumbnail: bool,
    pub save_thumbnail: bool,
    pub skip_sponsors: bool,
    pub filename: Option<String>,
    /// Folder under (or, on the desktop, outside) the download folder.
    pub folder: Option<String>,
    /// Sub-folder named after the playlist or page this came from.
    pub group: Option<String>,
    pub index: Option<u32>,
    pub item: Option<u32>,
    /// Even out loudness, so quiet and loud recordings sound alike.
    pub normalize: bool,
    /// Make the file fit, e.g. for chats that refuse large attachments.
    pub max_mb: Option<u32>,
    pub tags: Tags,
    /// Spoken language, where a video comes with several.
    pub audio_language: Option<String>,
    pub edit: Edit,
    /// Make a new file every so many minutes; 0 makes one.
    pub split_every: u32,
    /// The person chose "Save anyway" for a file found dangerous.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub keep_risky: bool,
}

/// Jobs that were added together and belong together.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Batch {
    pub id: String,
    pub title: String,
    /// When all are there, put them behind each other in one file.
    pub join: bool,
    /// When all are there, write a list music and video players can open.
    pub list: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewJob {
    pub url: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub site: Option<String>,
    #[serde(default)]
    pub thumbnail: Option<String>,
    #[serde(default)]
    pub referer: Option<String>,
    #[serde(default)]
    pub options: Options,
    /// Unix seconds. Absent means "as soon as a slot is free".
    #[serde(default)]
    pub start_at: Option<i64>,
    /// Convert this file on disk instead of downloading anything.
    #[serde(default)]
    pub input: Option<PathBuf>,
    /// Files to put behind `input`, in this order.
    #[serde(default)]
    pub more: Vec<PathBuf>,
    /// The same for files that were sent to the server: their upload ids.
    #[serde(default)]
    pub uploads: Vec<String>,
    #[serde(default)]
    pub batch: Option<Batch>,
}

impl NewJob {
    pub fn link(url: impl Into<String>, title: Option<String>, options: Options) -> Self {
        Self {
            url: url.into(),
            title,
            site: None,
            thumbnail: None,
            referer: None,
            options,
            start_at: None,
            input: None,
            more: Vec::new(),
            uploads: Vec::new(),
            batch: None,
        }
    }
}

/// A link that was copied somewhere on this computer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Caught {
    pub id: String,
    pub url: String,
    pub title: Option<String>,
    pub site: String,
    pub thumbnail: Option<String>,
    pub duration: Option<f64>,
    /// How many things the link leads to, if it is a list.
    pub count: Option<usize>,
    pub kind: CaughtKind,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CaughtKind {
    Looking,
    Media,
    File,
    List,
    Failed,
}

/// A folder whose new files are converted by themselves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Watched {
    pub path: PathBuf,
    #[serde(default)]
    pub options: Options,
    #[serde(default)]
    pub paused: bool,
}

/// The hours in which downloads may run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Hours {
    pub on: bool,
    /// Minutes after midnight.
    pub from: u16,
    pub to: u16,
    /// Bit 0 is Monday.
    pub days: u8,
    /// Outside those hours: wait, or go on at this many bytes per second.
    pub slow: u64,
}

impl Default for Hours {
    fn default() -> Self {
        Self { on: false, from: 60, to: 7 * 60, days: 0x7f, slow: 0 }
    }
}

impl Hours {
    /// Whether a moment is inside. `day` counts from Monday = 0. A span over
    /// midnight belongs to the day it began on.
    pub fn contains(&self, day: u8, minute: u16) -> bool {
        let on = |d: u8| self.days >> (d % 7) & 1 == 1;
        match self.from.cmp(&self.to) {
            std::cmp::Ordering::Equal => on(day),
            std::cmp::Ordering::Less => on(day) && (self.from..self.to).contains(&minute),
            std::cmp::Ordering::Greater => on(day) && minute >= self.from || on(day + 6) && minute < self.to,
        }
    }
}

/// What to do with links that are copied anywhere on this computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Catch {
    #[default]
    Off,
    /// Collect them until the person decides.
    Ask,
    /// Download single videos at once; lists still ask.
    Get,
}

/// A channel or playlist that is looked at regularly.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Follow {
    pub id: String,
    pub url: String,
    pub title: String,
    pub options: Options,
    pub hours: u32,
    pub paused: bool,
    /// Unix seconds; 0 = not yet.
    pub checked_at: i64,
    pub last_error: Option<String>,
    /// How many were added so far.
    pub found: u32,
    #[serde(default)]
    pub seen: Vec<String>,
    #[serde(default)]
    pub only: Only,
}

/// Which of the new ones are wanted.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Only {
    /// Words, separated by commas: one of them has to be in the title.
    pub with: String,
    /// None of these may be.
    pub without: String,
    /// Minutes; 0 = any length.
    pub min: u32,
    pub max: u32,
}

impl Only {
    pub fn wants(&self, e: &Entry) -> bool {
        let title = e.title.to_lowercase();
        let any = |list: &str| list.split(',').map(str::trim).filter(|w| !w.is_empty()).any(|w| title.contains(&w.to_lowercase()));
        let has_words = |list: &str| list.split(',').any(|w| !w.trim().is_empty());
        // Lists do not always say how long something is; then it is wanted.
        let long_enough = e.duration.is_none_or(|d| d >= f64::from(self.min) * 60.0);
        let short_enough = self.max == 0 || e.duration.is_none_or(|d| d <= f64::from(self.max) * 60.0);
        (!has_words(&self.with) || any(&self.with)) && !any(&self.without) && long_enough && short_enough
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewFollow {
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub options: Options,
    pub hours: u32,
    /// How many of those already there to get as well.
    #[serde(default)]
    pub latest: usize,
    #[serde(default)]
    pub only: Only,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JobState {
    Scheduled,
    Queued,
    Running,
    Processing,
    Paused,
    Done,
    Failed,
}

impl JobState {
    pub fn is_active(self) -> bool {
        matches!(self, Self::Running | Self::Processing)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub downloaded: u64,
    pub total: Option<u64>,
    /// Bytes per second.
    pub speed: Option<f64>,
    pub eta: Option<u64>,
    /// What the job is doing right now, e.g. "Merging".
    pub step: Option<String>,
    /// One char per piece: `.` waiting, `>` in flight, `#` stored.
    pub pieces: Option<String>,
    /// Going out right now: it has no end, so it can be stopped and kept.
    #[serde(default)]
    pub live: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputFile {
    pub name: String,
    pub size: u64,
    /// What is inside: "1080p H.264 AAC", "AAC", …
    #[serde(default)]
    pub about: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobError {
    pub code: ErrorCode,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: String,
    pub owner: String,
    pub url: String,
    #[serde(default)]
    pub input: Option<PathBuf>,
    #[serde(default)]
    pub more: Vec<PathBuf>,
    pub title: String,
    pub site: String,
    pub thumbnail: Option<String>,
    pub referer: Option<String>,
    pub options: Options,
    pub state: JobState,
    pub created_at: i64,
    pub finished_at: Option<i64>,
    pub start_at: Option<i64>,
    #[serde(default)]
    pub progress: Progress,
    pub files: Vec<OutputFile>,
    pub error: Option<JobError>,
    /// Something worth knowing about a finished file.
    #[serde(default)]
    pub note: Option<String>,
    /// Automatic retries so far.
    #[serde(default)]
    pub attempt: u32,
    /// Higher goes first; the same goes by age.
    #[serde(default)]
    pub rank: i64,
    /// The person pressed start, so the hours do not matter.
    #[serde(default)]
    pub urgent: bool,
    #[serde(default)]
    pub batch: Option<Batch>,
    /// For a file from a link: whether it looks safe, and why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub safety: Option<crate::safety::Safety>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Move {
    First,
    Up,
    Down,
    Last,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub download_dir: PathBuf,
    pub parallel: usize,
    /// Connections per file for the native engine and fragmented streams.
    pub connections: usize,
    /// Bytes per second, 0 = unlimited.
    pub speed_limit: u64,
    pub proxy: Option<String>,
    /// Browser whose cookies unlock private media ("chrome", "firefox", …).
    pub cookies_from: Option<String>,
    pub group_collections: bool,
    pub one_click: bool,
    pub watch_clipboard: bool,
    pub notify: bool,
    pub sound: Sound,
    pub keep_awake: bool,
    /// Take finished downloads off the list. The files stay.
    pub clear_finished: bool,
    /// Look for a newer yt-dlp once a day.
    pub update_tools: bool,
    /// Let paired phones in the same network use this app.
    pub phone: bool,
    /// "Title [1080p].mp4"
    pub quality_in_name: bool,
    /// "MP4", "MP3", … inside the download folder.
    pub format_folders: bool,
    /// Several parts or chapters of one video get a folder named after it.
    pub part_folders: bool,
    pub number_playlists: bool,
    pub number_parts: bool,
    pub defaults: Options,
    pub catch: Catch,
    pub hours: Hours,
    /// Go on with unfinished downloads when the app is opened.
    pub carry_on: bool,
    /// Stay in the menu bar when the window is closed.
    pub background: bool,
    pub watched: Vec<Watched>,
    /// A key combination that downloads the copied link from any app.
    pub hotkey: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Sound {
    #[default]
    Off,
    Each,
    /// Once, when nothing is left to do.
    All,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            download_dir: crate::paths::default_download_dir(),
            parallel: 3,
            connections: 8,
            speed_limit: 0,
            proxy: None,
            cookies_from: None,
            group_collections: true,
            one_click: false,
            watch_clipboard: true,
            notify: true,
            sound: Sound::Off,
            keep_awake: true,
            clear_finished: false,
            update_tools: true,
            phone: false,
            quality_in_name: false,
            format_folders: false,
            part_folders: true,
            number_playlists: true,
            number_parts: true,
            defaults: Options { embed_metadata: true, embed_thumbnail: true, ..Options::default() },
            catch: Catch::Off,
            hours: Hours::default(),
            carry_on: false,
            background: true,
            watched: Vec::new(),
            hotkey: true,
        }
    }
}

pub const BROWSERS: &[&str] = &["brave", "chrome", "chromium", "edge", "firefox", "opera", "safari", "vivaldi"];

impl Settings {
    pub fn validate(&self) -> crate::Result<()> {
        use crate::Error;
        if !(1..=20).contains(&self.parallel) {
            return Err(Error::invalid("Choose between 1 and 20 downloads at once"));
        }
        if !(1..=32).contains(&self.connections) {
            return Err(Error::invalid("Choose between 1 and 32 connections"));
        }
        if !self.download_dir.is_absolute() {
            return Err(Error::invalid("The download folder must be a full path"));
        }
        if let Some(p) = &self.proxy {
            let ok = url::Url::parse(p).is_ok_and(|u| matches!(u.scheme(), "http" | "https" | "socks5" | "socks5h") && u.host().is_some());
            if !ok {
                return Err(Error::invalid("The proxy should look like http://host:port or socks5://host:port"));
            }
        }
        if let Some(b) = &self.cookies_from
            && !BROWSERS.contains(&b.as_str())
        {
            return Err(Error::invalid("That browser is not supported"));
        }
        if self.hours.from >= 1440 || self.hours.to >= 1440 || self.hours.days & 0x7f == 0 {
            return Err(Error::invalid("Choose at least one day, and times between 00:00 and 23:59"));
        }
        if self.watched.len() > 20 {
            return Err(Error::invalid("Up to 20 folders can be watched"));
        }
        for w in &self.watched {
            if !w.path.is_absolute() {
                return Err(Error::invalid("A watched folder must be a full path"));
            }
            // Its own results would be converted again, for ever.
            if self.download_dir.starts_with(&w.path) || w.path.starts_with(&self.download_dir) {
                return Err(Error::invalid("A watched folder cannot hold the download folder, or be inside it"));
            }
            w.options.edit.validate()?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Event {
    Job { job: Box<Job> },
    Removed { id: String, owner: String },
    Tools { tools: Vec<crate::tools::ToolStatus> },
    Setup(Setup),
    Follows { follows: Vec<Follow> },
    Caught { caught: Vec<Caught> },
}

/// How far fetching the missing helpers has come.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Setup {
    pub active: bool,
    pub name: Option<&'static str>,
    pub percent: u8,
    pub error: Option<String>,
}

/// A cookie from the app's own browser window.
#[derive(Debug, Clone)]
pub struct Cookie {
    pub domain: String,
    pub path: String,
    pub secure: bool,
    /// Unix seconds; `None` lasts until the browser closes.
    pub expires: Option<i64>,
    pub name: String,
    pub value: String,
}

impl Event {
    /// Owner the event is private to; `None` is for everyone.
    pub fn owner(&self) -> Option<&str> {
        match self {
            Self::Job { job } => Some(&job.owner),
            Self::Removed { owner, .. } => Some(owner),
            Self::Tools { .. } | Self::Setup(_) | Self::Follows { .. } => None,
            // Only this computer copies.
            Self::Caught { .. } => Some(crate::service::LOCAL_OWNER),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours_may_cross_midnight() {
        let h = Hours { on: true, from: 23 * 60, to: 6 * 60, days: 0b0000_0001, slow: 0 };
        for (day, minute, want) in
            [(0, 23 * 60, true), (0, 22 * 60, false), (1, 5 * 60, true), (1, 6 * 60, false), (0, 60, false), (1, 23 * 60, false)]
        {
            assert_eq!(h.contains(day, minute), want, "{day} {minute}");
        }
        let day = Hours { from: 60, to: 420, days: 0x7f, ..h };
        assert!(day.contains(6, 60) && !day.contains(6, 420) && !day.contains(6, 59));
        let sunday_night = Hours { from: 1380, to: 60, days: 0b100_0000, ..day };
        assert!(sunday_night.contains(0, 30) && !sunday_night.contains(6, 30));
    }

    #[test]
    fn only_what_is_wanted() {
        let e = |title: &str, d: Option<f64>| Entry {
            url: String::new(),
            title: title.into(),
            kind: EntryKind::Media,
            duration: d,
            thumbnail: None,
            uploader: None,
            item: None,
        };
        let o = Only { with: "news, live".into(), without: "short".into(), min: 5, max: 60 };
        assert!(o.wants(&e("The NEWS today", Some(600.0))) && o.wants(&e("Live", None)));
        assert!(!o.wants(&e("Cats", Some(600.0))) && !o.wants(&e("News #shorts", Some(600.0))));
        assert!(!o.wants(&e("News", Some(30.0))) && !o.wants(&e("News", Some(4000.0))));
        assert!(Only::default().wants(&e("anything", None)));
    }

    #[test]
    fn older_settings_and_jobs_still_open() {
        let s: Settings = serde_json::from_str(r#"{"downloadDir":"/x","parallel":4}"#).unwrap();
        assert!(s.parallel == 4 && s.catch == Catch::Off && s.validate().is_ok());
        let o: Output = serde_json::from_str(r#"{"type":"video","container":"mp4","maxHeight":720,"compatible":true}"#).unwrap();
        assert_eq!(o, Output::Video { container: Container::Mp4, max_height: Some(720), compatible: true, codec: Codec::Auto });
        let e: Edit = serde_json::from_str(r#"{"turn":1}"#).unwrap();
        assert!(e.loops == 1 && e.validate().is_ok());
        let watched = Settings { watched: vec![Watched { path: "/x/in".into(), options: Options::default(), paused: false }], ..s };
        assert!(watched.validate().is_err());
    }
}
