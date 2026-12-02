import type { IconName } from "./Icon.svelte";
import { blankEdit } from "./state.svelte";
import type { Edit, ImageFormat, Options, Output } from "./types";

/** What people want to do with a file, rather than which settings that takes. */
export interface Task {
  id: string;
  name: string;
  note: string;
  icon: IconName;
  group: "Change" | "Cut and join" | "Picture" | "Sound" | "Make";
  /** What it starts from. */
  takes: "video" | "sound" | "media" | "pictures" | "any";
  join?: boolean;
  set: (o: Options) => void;
}

const video: Output = { type: "video", container: "mp4", maxHeight: null, compatible: true, codec: "auto" };
const compress: Output = { type: "compress", level: "balanced", codec: "auto", everywhere: false, fast: false };
const sound = (format: Extract<Output, { type: "audio" }>["format"], bitrate: number | null = null): Output => ({ type: "audio", format, bitrate });
const image = (format: ImageFormat, more: Partial<Extract<Output, { type: "image" }>> = {}): Output => ({ type: "image", format, at: 0, every: 0, sheet: false, width: 0, ...more });
const edit = (e: Partial<Edit>) => (o: Options) => void (o.edit = { ...blankEdit(), ...e });
const to = (output: Output, more?: (o: Options) => void) => (o: Options) => {
  o.output = structuredClone(output);
  more?.(o);
};

export const tasks: Task[] = [
  { id: "mp4", name: "Plays everywhere", note: "MP4 for any phone, TV or player", icon: "media", group: "Change", takes: "video", set: to(video) },
  { id: "small", name: "Compress", note: "Smaller, measured to look the same", icon: "squeeze", group: "Change", takes: "video", set: to(compress) },
  { id: "chat", name: "Fit for a chat", note: "Under 16 MB, for messaging apps", icon: "share", group: "Change", takes: "video", set: to(compress, (o) => (o.maxMb = 16)) },
  { id: "mail", name: "Fit for an email", note: "Under 25 MB", icon: "file", group: "Change", takes: "video", set: to(compress, (o) => (o.maxMb = 25)) },
  { id: "mp3", name: "To MP3", note: "Only the sound", icon: "audio", group: "Change", takes: "media", set: to(sound("mp3")) },
  { id: "lossless", name: "Lossless sound", note: "FLAC, nothing lost", icon: "wave", group: "Change", takes: "media", set: to(sound("flac")) },
  { id: "image", name: "Change picture format", note: "JPG, PNG, WebP or AVIF, any size", icon: "image", group: "Change", takes: "pictures", set: to(image("jpg")) },

  { id: "cut", name: "Cut out parts", note: "Keep only the moments you want", icon: "scissors", group: "Cut and join", takes: "media", set: to(video) },
  { id: "join", name: "Join files", note: "One file, each part a chapter", icon: "join", group: "Cut and join", takes: "media", join: true, set: to(video) },
  { id: "book", name: "Make an audiobook", note: "One M4B with chapters", icon: "pages", group: "Cut and join", takes: "sound", join: true, set: to(sound("m4b")) },
  { id: "split", name: "Split by time", note: "A new file every so many minutes", icon: "grid", group: "Cut and join", takes: "media", set: to(video, (o) => (o.splitEvery = 10)) },
  { id: "silence", name: "Take out silence", note: "Pauses disappear, in picture and sound", icon: "mic", group: "Cut and join", takes: "media", set: to(video, edit({ cutSilence: true })) },
  { id: "loop", name: "Repeat", note: "Two to twenty times", icon: "loop", group: "Cut and join", takes: "media", set: to(video, edit({ loops: 3 })) },

  { id: "reel", name: "For stories and reels", note: "Tall 9:16, blurred edges", icon: "phone", group: "Picture", takes: "video", set: to({ ...video, maxHeight: 1080 }, edit({ shape: "tall", fill: "blur" })) },
  { id: "bars", name: "Remove black bars", note: "Finds them by itself", icon: "crop", group: "Picture", takes: "video", set: to(video, edit({ cutBars: true })) },
  { id: "turn", name: "Turn upright", note: "For videos filmed sideways", icon: "retry", group: "Picture", takes: "video", set: to(video, edit({ turn: 1 })) },
  { id: "light", name: "Brighter and sharper", note: "Light, contrast, colour", icon: "sun", group: "Picture", takes: "video", set: to(video, edit({ brightness: 0.08, contrast: 1.1, saturation: 1.15, sharpen: true })) },
  { id: "steady", name: "Steady a shaky video", note: "For handheld recordings", icon: "media", group: "Picture", takes: "video", set: to(video, edit({ steady: true })) },
  { id: "sign", name: "Write on it", note: "Your name or channel in a corner", icon: "text", group: "Picture", takes: "video", set: to(video, edit({ text: "My name" })) },
  { id: "slow", name: "Slow motion", note: "Half speed or slower", icon: "speed", group: "Picture", takes: "video", set: to(video, edit({ speed: 0.5 })) },
  { id: "fast", name: "Time lapse", note: "Up to four times as fast", icon: "speed", group: "Picture", takes: "media", set: to(video, edit({ speed: 2 })) },
  { id: "back", name: "Play backwards", note: "Picture and sound", icon: "back", group: "Picture", takes: "media", set: to(video, edit({ play: "backward" })) },
  { id: "boomerang", name: "Boomerang", note: "There and back again", icon: "loop", group: "Picture", takes: "video", set: to(video, edit({ play: "boomerang", loops: 2, mute: true })) },

  { id: "clean", name: "Clean up speech", note: "Less noise, even loudness", icon: "mic", group: "Sound", takes: "media", set: to(video, (o) => { edit({ cleanSound: true })(o); o.normalize = true; }) },
  { id: "even", name: "Even loudness", note: "Quiet and loud become alike", icon: "wave", group: "Sound", takes: "media", set: to(video, (o) => (o.normalize = true)) },
  { id: "karaoke", name: "Karaoke", note: "Takes the voice out of a song", icon: "mic", group: "Sound", takes: "media", set: to(sound("mp3"), edit({ karaoke: true })) },
  { id: "pitch", name: "Change the pitch", note: "Higher or lower, same speed", icon: "audio", group: "Sound", takes: "media", set: to(sound("mp3"), edit({ pitch: 2 })) },
  { id: "mute", name: "Remove the sound", note: "Only the picture stays", icon: "mute", group: "Sound", takes: "video", set: to(video, edit({ mute: true })) },
  { id: "ring", name: "Ringtone", note: "30 seconds for iPhone", icon: "bell", group: "Sound", takes: "media", set: to(sound("m4r"), edit({ fadeIn: 0.5, fadeOut: 2 })) },

  { id: "gif", name: "GIF", note: "From any part of a video", icon: "image", group: "Make", takes: "video", set: to({ type: "gif", start: 0, end: 5, fps: 15, width: 480, repeat: true, webp: false }) },
  { id: "webp", name: "Moving WebP", note: "Like a GIF at a third of the size", icon: "image", group: "Make", takes: "video", set: to({ type: "gif", start: 0, end: 5, fps: 20, width: 640, repeat: true, webp: true }) },
  { id: "still", name: "Picture from a video", note: "The exact moment", icon: "image", group: "Make", takes: "video", set: to(image("jpg")) },
  { id: "stills", name: "Many pictures", note: "One every few seconds", icon: "grid", group: "Make", takes: "video", set: to(image("jpg", { every: 5 })) },
  { id: "sheet", name: "Overview page", note: "Twenty moments on one picture", icon: "grid", group: "Make", takes: "video", set: to(image("jpg", { sheet: true })) },
  { id: "show", name: "Slide show", note: "Pictures and a song become a video", icon: "play", group: "Make", takes: "any", join: true, set: to(video) },
  { id: "pdf", name: "PDF from pictures", note: "Each picture a page", icon: "pages", group: "Make", takes: "pictures", join: true, set: to({ type: "pdf" }) },
  { id: "text", name: "Subtitles as text", note: "To read, search or translate", icon: "text", group: "Make", takes: "video", set: to({ type: "text", timed: false }) },
];

export const groups = ["Change", "Cut and join", "Picture", "Sound", "Make"] as const;
