export type Container = "mp4" | "mkv" | "webm" | "mov" | "avi" | "original";
export type AudioFormat = "mp3" | "m4a" | "aac" | "opus" | "flac" | "alac" | "wav" | "aiff" | "wma" | "ogg" | "ac3" | "m4b" | "m4r" | "original";
export type Codec = "auto" | "h265" | "av1";
export type ImageFormat = "jpg" | "png" | "webp" | "avif";
/** How much smaller, against how much of the look is kept. */
export type Squeeze = "light" | "balanced" | "strong" | "smallest";

export type Output =
  | { type: "video"; container: Container; maxHeight: number | null; compatible: boolean; codec: Codec }
  | { type: "audio"; format: AudioFormat; bitrate: number | null }
  | { type: "gif"; start: number; end: number; fps: number; width: number; repeat: boolean; webp: boolean }
  | { type: "image"; format: ImageFormat; at: number; every: number; sheet: boolean; width: number }
  | { type: "pdf" }
  | { type: "text"; timed: boolean }
  | { type: "file" }
  | { type: "compress"; level: Squeeze; codec: Codec; everywhere: boolean; fast: boolean };

export interface Clip { start: number; end: number; name: string | null }
export interface Chapter { title: string; start: number; end: number }
export interface Tags { title: string; artist: string; album: string; albumArtist: string; genre: string; track: string; year: string }

export type Shape = "keep" | "tall" | "portrait" | "square" | "wide";
export type Corner = "bottomRight" | "bottomLeft" | "bottom" | "topRight" | "topLeft" | "top" | "middle";
export interface Edit {
  turn: number; mirror: boolean; shape: Shape; fill: "crop" | "bars" | "blur"; speed: number; volume: number; mute: boolean; burnSubtitles: boolean;
  fadeIn: number; fadeOut: number; play: "forward" | "backward" | "boomerang"; loops: number; cutSilence: boolean;
  cleanSound: boolean; mono: boolean; pitch: number; bass: number; karaoke: boolean;
  brightness: number; contrast: number; saturation: number; sharpen: boolean; steady: boolean; cutBars: boolean; fps: number; text: string; corner: Corner;
}

export interface Options {
  output: Output;
  subtitles: string[];
  autoSubtitles: boolean;
  embedSubtitles: boolean;
  clips: Clip[];
  splitChapters: boolean;
  embedMetadata: boolean;
  embedThumbnail: boolean;
  saveThumbnail: boolean;
  skipSponsors: boolean;
  filename: string | null;
  folder: string | null;
  group: string | null;
  index: number | null;
  item: number | null;
  normalize: boolean;
  maxMb: number | null;
  tags: Tags;
  audioLanguage: string | null;
  edit: Edit;
  splitEvery: number;
}

/** Jobs that were added together and belong together. */
export interface Batch { id: string; title: string; join: boolean; list: boolean }
export type Move = "first" | "up" | "down" | "last";

/** A link that was copied somewhere on this computer. */
export interface Caught { id: string; url: string; title: string | null; site: string; thumbnail: string | null; duration: number | null; count: number | null; kind: "looking" | "media" | "file" | "list" | "failed"; error: string | null }
export interface Hours { on: boolean; from: number; to: number; days: number; slow: number }
export interface Watched { path: string; options: Options; paused: boolean }
export interface Only { with: string; without: string; min: number; max: number }
export type WhenDone = "nothing" | "quit" | "sleep" | "shutDown";

export interface MediaInfo {
  kind: "media";
  url: string;
  title: string;
  site: string;
  uploader: string | null;
  duration: number | null;
  thumbnail: string | null;
  live: boolean;
  hasVideo: boolean;
  hasAudio: boolean;
  qualities: { height: number; fps: number; hdr: boolean; size: number | null }[];
  subtitles: { lang: string; name: string; auto: boolean }[];
  chapters: Chapter[];
  audioLanguages: string[];
  preview: string | null;
}

export type EntryKind = "media" | "image" | "video" | "audio" | "document" | "archive";

export interface Entry {
  url: string;
  title: string;
  kind: EntryKind;
  duration: number | null;
  thumbnail: string | null;
  uploader: string | null;
  item: number | null;
  /** The page it plays on, when that is not the list itself. */
  referer?: string;
}

export interface Collection {
  kind: "collection";
  url: string;
  title: string;
  site: string;
  source: "playlist" | "search" | "page";
  entries: Entry[];
}

export interface FileInfo {
  kind: "file";
  url: string;
  name: string;
  size: number | null;
  mime: string | null;
  resumable: boolean;
  /** What the name alone tells, before downloading. */
  safety?: Safety;
}

/** Whether a downloaded file looks safe; see docs/SAFETY.md. */
export interface Safety {
  level: "safe" | "careful" | "danger";
  reasons: string[];
  kind: string;
  sha256: string;
}

export type Resolved = MediaInfo | Collection | FileInfo;

export type JobState = "scheduled" | "queued" | "running" | "processing" | "paused" | "done" | "failed";

export type ErrorCode =
  | "invalid" | "loginRequired" | "geoBlocked" | "drm" | "botCheck" | "rateLimited" | "unavailable" | "unsupported"
  | "network" | "missingTool" | "diskFull" | "tooLarge" | "blocked" | "notFound" | "limit" | "dangerous" | "unknown" | "pair";

export interface Job {
  id: string;
  url: string;
  input: string | null;
  title: string;
  site: string;
  thumbnail: string | null;
  options: Options;
  state: JobState;
  createdAt: number;
  finishedAt: number | null;
  startAt: number | null;
  progress: { downloaded: number; total: number | null; speed: number | null; eta: number | null; step: string | null; pieces: string | null; live?: boolean };
  files: { name: string; size: number; about?: string | null; path?: string }[];
  error: { code: ErrorCode; message: string } | null;
  note: string | null;
  attempt: number;
  rank: number;
  urgent: boolean;
  batch: Batch | null;
  safety?: Safety;
}

export interface NewJob {
  url: string;
  title?: string;
  site?: string;
  thumbnail?: string | null;
  referer?: string | null;
  options: Options;
  startAt?: number | null;
  input?: string;
  more?: string[];
  uploads?: string[];
  batch?: Batch | null;
}

export interface Settings {
  downloadDir: string;
  parallel: number;
  connections: number;
  speedLimit: number;
  proxy: string | null;
  cookiesFrom: string | null;
  groupCollections: boolean;
  oneClick: boolean;
  watchClipboard: boolean;
  notify: boolean;
  sound: "off" | "each" | "all";
  keepAwake: boolean;
  clearFinished: boolean;
  updateTools: boolean;
  phone: boolean;
  qualityInName: boolean;
  formatFolders: boolean;
  partFolders: boolean;
  numberPlaylists: boolean;
  numberParts: boolean;
  defaults: Options;
  catch: "off" | "ask" | "get";
  hours: Hours;
  carryOn: boolean;
  background: boolean;
  hotkey: boolean;
  watched: Watched[];
}

export interface ToolStatus {
  tool: "ytDlp" | "ffmpeg" | "js" | "galleryDl";
  name: string;
  path: string | null;
  version: string | null;
  installable: boolean;
  updatable: boolean;
  bundled: boolean;
}

/** A page the browser window was on, and what its players loaded. */
export interface Browsed { url: string; title: string; media: { url: string; from: string }[]; locked: boolean }

export interface Setup { active: boolean; name: string | null; percent: number; error: string | null }

export interface AppInfo {
  version: string;
  hosted: { maxFile: number; maxJobs: number; keepSeconds: number } | null;
  browsers: string[];
  desktop: boolean;
  /** A phone using the app on someone's computer. */
  remote?: boolean;
  gpu: "videoToolbox" | "nvenc" | "qsv" | "amf" | "none";
}

export interface Listing { path: string; parent: string | null; folders: { name: string; path: string }[]; places: { name: string; path: string }[]; writable: boolean }
export interface Follow { id: string; url: string; title: string; hours: number; paused: boolean; checkedAt: number; lastError: string | null; found: number; only: Only }
export interface Invitation { url: string; size: number; path: string }
export interface Upload { id: string; name: string; media: LocalMedia }

export interface LocalMedia {
  duration: number;
  video: string | null;
  width: number;
  height: number;
  hdr: boolean;
  audio: string | null;
  still: boolean;
}

export type ServerEvent =
  | { type: "job"; job: Job }
  | { type: "removed"; id: string }
  | { type: "tools"; tools: ToolStatus[] }
  | ({ type: "setup" } & Setup)
  | { type: "follows"; follows: Follow[] }
  | { type: "caught"; caught: Caught[] }
  | { type: "resync" };
