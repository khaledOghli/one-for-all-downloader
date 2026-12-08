// One interface, two transports: Tauri commands on the desktop, HTTP elsewhere.
import type { AppInfo, Browsed, Caught, Follow, Invitation, Job, Listing, LocalMedia, Move, NewJob, Only, Options, Resolved, ServerEvent, Settings, ToolStatus, Upload, WhenDone } from "./types";

export class ApiError extends Error {
  constructor(public code: string, message: string) {
    super(message);
  }
}

export interface Bridge {
  info(): Promise<AppInfo>;
  resolve(input: string, wholePage: boolean, searchOn: string): Promise<Resolved>;
  jobs(): Promise<Job[]>;
  add(jobs: NewJob[]): Promise<Job[]>;
  pause(id: string): Promise<void>;
  resume(id: string): Promise<void>;
  /** Saves a file that was held back as dangerous. */
  keep(id: string): Promise<void>;
  /** Ends a live recording and keeps it. */
  stop(id: string): Promise<void>;
  reorder(id: string, to: Move): Promise<void>;
  reschedule(id: string, startAt: number): Promise<void>;
  caught(): Promise<Caught[]>;
  /** Puts a link on the shelf, or downloads it with the usual settings. */
  take?(url: string, download: boolean): Promise<void>;
  downloadCaught(ids: string[]): Promise<number>;
  dropCaught(ids: string[]): Promise<void>;
  remove(id: string, files: boolean): Promise<void>;
  settings(): Promise<Settings>;
  saveSettings(s: Settings): Promise<Settings>;
  defaultSettings(): Promise<Settings>;
  tools(): Promise<ToolStatus[]>;
  install(tool: ToolStatus["tool"]): Promise<ToolStatus[]>;
  follows(): Promise<Follow[]>;
  follow(f: { url: string; title: string; options: Options; hours: number; latest: number; only: Only }): Promise<Follow[]>;
  unfollow(id: string): Promise<Follow[]>;
  checkFollow(id: string): Promise<number>;
  pauseFollow(id: string, paused: boolean): Promise<Follow[]>;
  /** Folders of the computer the app runs on. */
  folders?(path: string | null): Promise<Listing>;
  newFolder?(parent: string, name: string): Promise<string>;
  /** Trades the key from a scanned code for access. */
  pair?(key: string): Promise<void>;
  /** Sends a file to be converted, where the app runs somewhere else. */
  upload?(file: File, onProgress: (share: number) => void, stop: AbortSignal): Promise<Upload>;
  dropUpload?(id: string): Promise<void>;
  listen(onEvent: (e: ServerEvent) => void, onConnection: (up: boolean) => void): void;
  /** Address of a finished file, when it is fetched through the browser. */
  fileUrl?(id: string, index: number): string;
  desktop?: {
    pickFolder(start?: string): Promise<string | null>;
    pickMedia(): Promise<string[]>;
    open(id: string, index: number): Promise<void>;
    reveal(id: string, index: number): Promise<void>;
    clipboard(): Promise<string>;
    notify(title: string, body: string): Promise<void>;
    inspect(path: string): Promise<LocalMedia>;
    pickList(): Promise<string | null>;
    phones(): Promise<Invitation | null>;
    setPhones(on: boolean): Promise<Invitation | null>;
    forgetPhones(): Promise<Invitation | null>;
    readLinks(path: string): Promise<string>;
    /** Address the window can play a picked file from. */
    playable(path: string): string;
    browse(url: string): Promise<void>;
    onBrowse(handler: (page: Browsed) => void): void;
    signedIn(): Promise<boolean>;
    forgetSignIns(): Promise<void>;
    whenDone(): Promise<WhenDone>;
    setWhenDone(what: WhenDone): Promise<WhenDone>;
    startsWithComputer(): Promise<boolean>;
    setStartsWithComputer(on: boolean): Promise<boolean>;
    /** A newer version on the website, or null. */
    newer(): Promise<{ version: string; page: string } | null>;
    /** Opens a page of the website in the browser. */
    openSite(url: string): Promise<void>;
    /** A link from a browser; looked up at once if that is safe. */
    onLink(handler: (link: { url: string; look: boolean }) => void): void;
    onCountdown(handler: (seconds: number) => void): void;
    onSettings(handler: () => void): void;
    onDrop(handler: (paths: string[], over: boolean) => void): void;
  };
}

function http(): Bridge {
  async function call<T>(method: string, path: string, body?: unknown): Promise<T> {
    let res: Response;
    try {
      res = await fetch(`/api${path}`, {
        method,
        headers: { "x-ofa": "1", ...(body === undefined ? {} : { "content-type": "application/json" }) },
        body: body === undefined ? undefined : JSON.stringify(body),
      });
    } catch {
      throw new ApiError("network", "The server is not answering. Check that it is running.");
    }
    if (!res.ok) {
      const e = await res.json().catch(() => null);
      throw new ApiError(e?.code ?? "unknown", e?.message ?? `The server answered with an error (${res.status}).`);
    }
    return (res.status === 204 ? undefined : await res.json()) as T;
  }
  const id = encodeURIComponent;
  return {
    info: () => call("GET", "/app"),
    resolve: (input, wholePage, searchOn) => call("POST", "/resolve", { input, wholePage, searchOn }),
    jobs: () => call("GET", "/jobs"),
    add: (jobs) => call("POST", "/jobs", jobs),
    pause: (j) => call("POST", `/jobs/${id(j)}/pause`),
    stop: (j) => call("POST", `/jobs/${id(j)}/stop`),
    resume: (j) => call("POST", `/jobs/${id(j)}/resume`),
    keep: (j) => call("POST", `/jobs/${id(j)}/keep`),
    remove: (j, files) => call("DELETE", `/jobs/${id(j)}?files=${files}`),
    settings: () => call("GET", "/settings"),
    saveSettings: (s) => call("PUT", "/settings", s),
    defaultSettings: () => call("GET", "/settings/default"),
    tools: () => call("GET", "/tools"),
    install: (t) => call("POST", `/tools/${t}/install`),
    follows: () => call("GET", "/follows"),
    follow: (f) => call("POST", "/follows", f),
    unfollow: (f) => call("DELETE", `/follows/${id(f)}`),
    checkFollow: (f) => call("POST", `/follows/${id(f)}/check`),
    pauseFollow: (f, paused) => call("POST", `/follows/${id(f)}/${paused ? "pause" : "continue"}`),
    reorder: (j, to) => call("POST", `/jobs/${id(j)}/order`, { to }),
    reschedule: (j, startAt) => call("POST", `/jobs/${id(j)}/when`, { startAt }),
    caught: () => call("GET", "/caught"),
    take: (url, download) => call("POST", "/caught", { url, download }),
    downloadCaught: (ids) => call("POST", "/caught/download", { ids }),
    dropCaught: (ids) => call("POST", "/caught/drop", { ids }),
    folders: (path) => call("GET", `/folders${path ? `?path=${id(path)}` : ""}`),
    newFolder: (parent, name) => call("POST", "/folders", { parent, name }),
    pair: (key) => call("POST", "/pair", { key }),
    dropUpload: (u) => call("DELETE", `/uploads/${id(u)}`),
    // fetch cannot tell how much has been sent.
    upload: (file, onProgress, stop) =>
      new Promise((done, fail) => {
        const x = new XMLHttpRequest();
        x.open("POST", `/api/uploads?name=${id(file.name)}`);
        x.setRequestHeader("x-ofa", "1");
        x.responseType = "json";
        x.upload.onprogress = (e) => e.lengthComputable && onProgress(e.loaded / e.total);
        x.onload = () => (x.status === 200 ? done(x.response as Upload) : fail(new ApiError(x.response?.code ?? "unknown", x.response?.message ?? `The server answered with an error (${x.status}).`)));
        x.onerror = () => fail(new ApiError("network", "The file could not be sent. Check the connection."));
        x.onabort = () => fail(new ApiError("canceled", ""));
        stop.addEventListener("abort", () => x.abort());
        x.send(file);
      }),
    listen(onEvent, onConnection) {
      const source = new EventSource("/api/events");
      source.onopen = () => onConnection(true);
      source.onerror = () => onConnection(false);
      source.onmessage = (m) => onEvent(JSON.parse(m.data));
    },
    fileUrl: (j, n) => `/api/jobs/${id(j)}/files/${n}`,
  };
}

async function tauri(): Promise<Bridge> {
  const [{ invoke, convertFileSrc }, { listen }, { getCurrentWebview }, dialog, notification, clipboard] = await Promise.all([
    import("@tauri-apps/api/core"),
    import("@tauri-apps/api/event"),
    import("@tauri-apps/api/webview"),
    import("@tauri-apps/plugin-dialog"),
    import("@tauri-apps/plugin-notification"),
    import("@tauri-apps/plugin-clipboard-manager"),
  ]);
  async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
    try {
      return await invoke<T>(cmd, args);
    } catch (e) {
      const err = e as { code?: string; message?: string };
      throw new ApiError(err?.code ?? "unknown", err?.message ?? String(e));
    }
  }
  return {
    info: () => call("info"),
    resolve: (input, wholePage, searchOn) => call("resolve", { input, wholePage, searchOn }),
    jobs: () => call("jobs"),
    add: (jobs) => call("add", { jobs }),
    pause: (id) => call("pause", { id }),
    stop: (id) => call("stop", { id }),
    resume: (id) => call("resume", { id }),
    keep: (id) => call("keep_anyway", { id }),
    remove: (id, files) => call("remove", { id, files }),
    reorder: (id, to) => call("reorder", { id, to }),
    reschedule: (id, startAt) => call("reschedule", { id, startAt }),
    caught: () => call("caught"),
    downloadCaught: (ids) => call("download_caught", { ids }),
    dropCaught: (ids) => call("drop_caught", { ids }),
    settings: () => call("settings"),
    saveSettings: (settings) => call("save_settings", { settings }),
    defaultSettings: () => call("default_settings"),
    tools: () => call("tools"),
    install: (tool) => call("install", { tool }),
    follows: () => call("follows"),
    follow: (follow) => call("follow", { follow }),
    unfollow: (id) => call("unfollow", { id }),
    checkFollow: (id) => call("check_follow", { id }),
    pauseFollow: (id, paused) => call("pause_follow", { id, paused }),
    listen(onEvent, onConnection) {
      void listen<ServerEvent>("ofa", (e) => onEvent(e.payload)).then(() => {
        onConnection(true);
        onEvent({ type: "resync" });
      });
    },
    desktop: {
      pickFolder: (start) => dialog.open({ directory: true, defaultPath: start }),
      pickMedia: async () =>
        (await dialog.open({
          multiple: true,
          filters: [{ name: "Video, sound and pictures", extensions: ["jpg", "jpeg", "png", "webp", "avif", "heic", "bmp", "tiff", "tif", "srt", "mp4", "mkv", "webm", "mov", "avi", "m4v", "flv", "ts", "wmv", "mpg", "mpeg", "3gp", "ogv", "mp3", "m4a", "aac", "opus", "ogg", "flac", "wav", "aiff", "wma"] }],
        })) ?? [],
      open: (id, index) => call("open_file", { id, index }),
      reveal: (id, index) => call("reveal_file", { id, index }),
      clipboard: () => clipboard.readText().catch(() => ""),
      async notify(title, body) {
        const granted = (await notification.isPermissionGranted()) || (await notification.requestPermission()) === "granted";
        if (granted) notification.sendNotification({ title, body });
      },
      inspect: (path) => call("inspect", { path }),
      phones: () => call("phones"),
      setPhones: (on) => call("set_phones", { on }),
      forgetPhones: () => call("forget_phones"),
      pickList: () => dialog.open({ filters: [{ name: "List of links", extensions: ["txt", "csv", "md", "urls"] }] }),
      readLinks: (path) => call("read_links", { path }),
      playable: (path) => convertFileSrc(path),
      browse: (url) => call("browse", { url }),
      onBrowse: (handler) => void listen<Browsed>("ofa-browse", (e) => handler(e.payload)),
      signedIn: () => call("signed_in"),
      forgetSignIns: () => call("forget_sign_ins"),
      whenDone: () => call("when_done"),
      setWhenDone: (what) => call("set_when_done", { what }),
      startsWithComputer: () => call("starts_with_computer"),
      setStartsWithComputer: (on) => call("set_starts_with_computer", { on }),
      newer: () => call("newer"),
      openSite: (url) => call("open_site", { url }),
      onLink(handler) {
        void listen<{ url: string; look: boolean }>("ofa-link", (e) => {
          handler(e.payload);
          void call("waiting_link");
        });
        void call<{ url: string; look: boolean } | null>("waiting_link").then((l) => l && handler(l), () => {});
      },
      onCountdown: (handler) => void listen<number>("ofa-countdown", (e) => handler(e.payload)),
      onSettings: (handler) => void listen("ofa-settings", () => handler()),
      onDrop(handler) {
        void getCurrentWebview().onDragDropEvent(({ payload }) => {
          if (payload.type === "enter") handler(payload.paths, true);
          else if (payload.type === "drop") handler(payload.paths, false);
          else if (payload.type === "leave") handler([], false);
        });
      },
    },
  };
}

export const bridge: Bridge = "__TAURI_INTERNALS__" in window ? await tauri() : http();
