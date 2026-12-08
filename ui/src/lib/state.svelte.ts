import { ApiError, bridge } from "./bridge";
import { chime } from "./sound";
import type { Caught, Edit, Hours, WhenDone, AppInfo, Browsed, Follow, Entry, ErrorCode, Job, JobState, NewJob, Options, ServerEvent, Settings, Setup, ToolStatus } from "./types";

export type View = "get" | "queue" | "convert" | "following" | "settings" | "privacy";
const VIEWS: string[] = ["get", "queue", "convert", "following", "settings", "privacy"];

const viewFromHash = (): View => {
  const v = location.hash.replace(/^#\/?/, "");
  return VIEWS.includes(v) ? (v as View) : "get";
};

class AppState {
  info = $state<AppInfo | null>(null);
  settings = $state<Settings | null>(null);
  tools = $state<ToolStatus[]>([]);
  setup = $state<Setup>({ active: false, name: null, percent: 0, error: null });
  follows = $state<Follow[]>([]);
  caught = $state<Caught[]>([]);
  whenDone = $state<WhenDone>("nothing");
  /** Seconds until the computer does what was asked for, 0 = not counting. */
  countdown = $state(0);
  /** Text to put into the link field without looking it up. */
  draft = $state<string | null>(null);
  /** The converting tool to start with. */
  tool = $state<string | null>(null);
  now = $state(Date.now());
  /** A phone that still has to scan the code. */
  unpaired = $state(false);
  jobs = $state<Record<string, Job>>({});
  connected = $state(true);
  /** A link another part of the app wants looked up. */
  request = $state<string | null>(null);
  /** What the browser window last handed over. */
  browsed = $state<Browsed | null>(null);
  /** Text with links in it, from a file dropped on the window. */
  links = $state<string | null>(null);
  view = $state<View>(viewFromHash());
  toast = $state<{ text: string; error: boolean } | null>(null);
  /** A newer version on the website, until it is put off. */
  newer = $state<{ version: string; page: string } | null>(null);
  failure = $state<string | null>(null);

  list = $derived(Object.values(this.jobs).sort((a, b) => b.createdAt - a.createdAt || a.id.localeCompare(b.id)));
  open = $derived(this.list.filter((j) => j.state !== "done"));
  active = $derived(this.list.filter((j) => j.state === "running" || j.state === "processing"));
  speed = $derived(this.active.reduce((s, j) => s + (j.progress.speed ?? 0), 0));
  missing = $derived(this.tools.filter((t) => !t.version && t.tool !== "galleryDl"));

  /** Waiting in line, in the order they will start. */
  line = $derived(this.list.filter((j) => j.state === "queued").sort((a, b) => b.rank - a.rank || a.createdAt - b.createdAt || a.id.localeCompare(b.id)));
  planned = $derived(this.list.filter((j) => j.state === "scheduled").sort((a, b) => (a.startAt ?? 0) - (b.startAt ?? 0)));
  resting = $derived(!!this.settings?.hours.on && !this.settings.hours.slow && !inHours(this.settings.hours, new Date(this.now)));

  #toastTimer: ReturnType<typeof setTimeout> | undefined;

  async start() {
    addEventListener("hashchange", () => (this.view = viewFromHash()));
    // From the code on the computer's screen. The key must not stay in the address.
    const key = /^#\/pair\/([0-9a-f]{64})$/.exec(location.hash)?.[1];
    if (key && bridge.pair) {
      history.replaceState(null, "", "/#/");
      await bridge.pair(key).catch(() => {});
    }
    // Shared from another app on the phone, or handed over by a bookmark.
    const query = new URLSearchParams(location.search);
    const shared = [query.get("url"), query.get("text"), query.get("title")].map((t) => /https?:\/\/[^\s]+/i.exec(t ?? "")?.[0]).find(Boolean);
    if (location.search) history.replaceState(null, "", "/#/");
    try {
      [this.info, this.settings] = await Promise.all([bridge.info(), bridge.settings()]);
    } catch (e) {
      if (e instanceof ApiError && e.code === "pair") {
        this.unpaired = true;
        return;
      }
      this.failure = e instanceof Error ? e.message : String(e);
      return;
    }
    bridge.listen((e) => this.#on(e), (up) => (this.connected = up));
    bridge.desktop?.onBrowse((page) => {
      this.browsed = page;
      this.lookUp(page.url);
    });
    bridge.desktop?.onLink((l) => {
      if (l.look) this.lookUp(l.url);
      else {
        this.draft = l.url;
        this.go("get");
      }
    });
    bridge.desktop?.onCountdown((n) => (this.countdown = n));
    bridge.desktop?.onSettings(() => void bridge.settings().then((s) => (this.settings = s)));
    void bridge.desktop?.whenDone().then((w) => (this.whenDone = w), () => {});
    if (bridge.desktop) {
      const look = () => void bridge.desktop!.newer().then((n) => (this.newer = n && localStorage.getItem("later") !== n.version ? n : null), () => {});
      look();
      setInterval(look, 24 * 3600_000);
    }
    setInterval(() => (this.now = Date.now()), 30_000);
    if (shared) this.lookUp(shared);
    if (!this.info?.hosted) void bridge.follows().then((f) => (this.follows = f), () => {});
    if (!this.info?.hosted) void bridge.caught().then((c) => (this.caught = c), () => {});
    this.tools = await bridge.tools().catch(() => []);
  }

  #on(e: ServerEvent) {
    if (e.type === "job") {
      const before = this.jobs[e.job.id]?.state;
      this.jobs[e.job.id] = e.job;
      if (before && before !== e.job.state) this.#announce(e.job);
    } else if (e.type === "removed") {
      delete this.jobs[e.id];
    } else if (e.type === "tools") {
      this.tools = e.tools;
    } else if (e.type === "follows") {
      this.follows = e.follows;
    } else if (e.type === "caught") {
      this.caught = e.caught;
    } else if (e.type === "setup") {
      this.setup = { active: e.active, name: e.name, percent: e.percent, error: e.error };
    } else {
      void bridge.jobs().then((all) => (this.jobs = Object.fromEntries(all.map((j) => [j.id, j]))));
    }
  }

  #announce(j: Job) {
    if (j.state !== "done" && j.state !== "failed") return;
    const sound = this.settings?.sound ?? "off";
    const idle = !this.list.some((x) => x.state === "running" || x.state === "processing" || x.state === "queued");
    if (sound === "each" || (sound === "all" && idle)) chime(j.state === "done");
    if (this.settings?.notify && bridge.desktop && !document.hasFocus()) {
      void bridge.desktop.notify(j.state === "done" ? "Saved" : "Could not be saved", j.title);
    }
  }

  go(v: View) {
    location.hash = v === "get" ? "#/" : `#/${v}`;
  }

  say(text: string, error = false) {
    clearTimeout(this.#toastTimer);
    this.toast = { text, error };
    this.#toastTimer = setTimeout(() => (this.toast = null), error ? 7000 : 3500);
  }

  /** Runs an action and shows what went wrong, if anything. */
  async attempt<T>(action: () => Promise<T>): Promise<T | undefined> {
    try {
      return await action();
    } catch (e) {
      this.say(e instanceof ApiError ? e.message : String(e), true);
    }
  }

  async add(jobs: NewJob[]): Promise<boolean> {
    const added = await this.attempt(async () => {
      const all: Job[] = [];
      for (let i = 0; i < jobs.length; i += 500) all.push(...(await bridge.add(jobs.slice(i, i + 500))));
      return all;
    });
    if (!added) return false;
    for (const j of added) this.jobs[j.id] ??= j;
    this.say(added.length === 1 ? "Added to the queue" : `${added.length} added to the queue`);
    return true;
  }

  /** Looks the link up again, e.g. to save it in another format. */
  lookUp(url: string) {
    this.request = url;
    this.go("get");
  }

  /** An earlier download of the same link that is still there. */
  saved(url: string): Job | undefined {
    return this.list.find((j) => j.url === url && j.state === "done");
  }

  defaults(): Options {
    const base = $state.snapshot(this.settings?.defaults) as Options | undefined;
    // Settings from an older version may lack newer choices.
    return structuredClone(fill({ ...base, edit: undefined }));
  }
}

export function blankEdit(): Edit {
  return {
    turn: 0, mirror: false, shape: "keep", fill: "crop", speed: 1, volume: 1, mute: false, burnSubtitles: false, fadeIn: 0, fadeOut: 0, play: "forward", loops: 1,
    cutSilence: false, cleanSound: false, mono: false, pitch: 0, bass: 0, karaoke: false, brightness: 0, contrast: 1, saturation: 1, sharpen: false, steady: false,
    cutBars: false, fps: 0, text: "", corner: "bottomRight",
  };
}

/** Options from an older version lack newer choices. */
export function fill(o: Partial<Options> | undefined): Options {
  const base = blankOptions();
  const all = { ...base, ...o, edit: { ...base.edit, ...o?.edit } };
  if (all.output.type === "video") all.output = { ...all.output, codec: all.output.codec ?? "auto" };
  if (all.output.type === "gif") all.output = { ...all.output, webp: all.output.webp ?? false };
  return all;
}

/** Whether a moment is inside the hours. A span over midnight belongs to the day it began on. */
function inHours(h: Hours, t: Date): boolean {
  const day = (t.getDay() + 6) % 7;
  const minute = t.getHours() * 60 + t.getMinutes();
  const on = (d: number) => ((h.days >> (d % 7)) & 1) === 1;
  if (h.from === h.to) return on(day);
  if (h.from < h.to) return on(day) && minute >= h.from && minute < h.to;
  return (on(day) && minute >= h.from) || (on(day + 6) && minute < h.to);
}

export function blankOptions(): Options {
  return {
    output: { type: "video", container: "mp4", maxHeight: null, compatible: true, codec: "auto" },
    subtitles: [], autoSubtitles: false, embedSubtitles: true, clips: [], splitChapters: false, embedMetadata: true,
    embedThumbnail: true, saveThumbnail: false, skipSponsors: false, filename: null, folder: null, group: null, index: null, item: null, normalize: false, maxMb: null, audioLanguage: null,
    splitEvery: 0,
    edit: blankEdit(),
    tags: { title: "", artist: "", album: "", albumArtist: "", genre: "", track: "", year: "" },
  };
}

/** Plain files are fetched as they are; everything else gets the chosen format. */
export function entryJob(e: Entry, options: Options, from?: { url: string; title: string; site: string }): NewJob {
  const file = e.kind !== "media";
  return {
    url: e.url,
    title: e.title,
    site: from?.site || undefined,
    thumbnail: e.thumbnail,
    referer: e.referer ?? (file ? from?.url : undefined),
    options: file ? { ...blankOptions(), output: { type: "file" }, group: options.group } : { ...options, item: e.item },
  };
}

export const stateLabel: Record<JobState, string> = {
  scheduled: "Scheduled", queued: "Waiting", running: "Downloading", processing: "Converting", paused: "Paused", done: "Saved", failed: "Failed",
};

/** What the person can do about a failure. */
export function advice(code: ErrorCode, hosted: boolean): string {
  const browser = hosted ? "This server cannot sign in for you." : "Sign in to the site, then try again.";
  switch (code) {
    case "loginRequired": return browser;
    case "botCheck": return hosted ? "The site is blocking this server. Try again later." : "The site wants proof you are a person. Open it in the sign-in window, or choose your browser under Settings, Private media, then retry.";
    case "geoBlocked": return hosted ? "" : "A proxy in an allowed country can help. Set one under Settings, Connection.";
    case "drm": return "The site encrypts this one so only its own player can use it. It cannot be saved.";
    case "rateLimited": return "Wait a few minutes, then retry.";
    case "unavailable": return "It may have been deleted or made private.";
    case "unsupported": return hosted ? "Try “Everything on this page”, or the page with the video itself." : bridge.desktop ? "Play it in a window here and press “Download this page”." : "Try “Everything on this page”. The desktop app can also save what it plays in a window.";
    case "network": return "Check the connection, then retry. It continues where it stopped.";
    case "missingTool": return hosted ? "" : "Restart the app; it fetches what is missing by itself.";
    case "diskFull": return "Free up some space, then retry.";
    case "unknown": return hosted ? "" : "The site may have changed. The app keeps up with sites by itself every day, so try again later.";
    default: return "";
  }
}

export const app = new AppState();
