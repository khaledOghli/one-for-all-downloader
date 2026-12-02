export function bytes(n: number | null | undefined): string {
  if (n == null) return "";
  if (n < 1000) return `${n} B`;
  const units = ["kB", "MB", "GB", "TB"];
  let i = -1;
  do {
    n /= 1000;
    i++;
  } while (n >= 999.5 && i < units.length - 1);
  return `${n < 10 ? n.toFixed(1) : Math.round(n)} ${units[i]}`;
}

export function clock(seconds: number | null | undefined): string {
  if (seconds == null || !Number.isFinite(seconds)) return "";
  const s = Math.max(0, Math.round(seconds));
  const two = (n: number) => String(n).padStart(2, "0");
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  return h ? `${h}:${two(m)}:${two(s % 60)}` : `${m}:${two(s % 60)}`;
}

/** "90", "1:30", "1:02:03.5" → seconds; null when it is not a time. */
export function parseClock(text: string): number | null {
  const t = text.trim();
  if (!/^(\d+:){0,2}\d+([.,]\d+)?$/.test(t)) return null;
  const parts = t.replace(",", ".").split(":").map(Number);
  if (parts.slice(1).some((p) => p >= 60)) return null;
  return parts.reduce((total, p) => total * 60 + p, 0);
}

export function left(seconds: number | null): string {
  if (seconds == null) return "";
  if (seconds < 60) return `${Math.max(1, seconds)} s left`;
  if (seconds < 3600) return `${Math.ceil(seconds / 60)} min left`;
  return `${Math.floor(seconds / 3600)} h ${Math.ceil((seconds % 3600) / 60)} min left`;
}

/** Links in pasted text, one per line or separated by spaces; a phrase stays whole. */
export function splitInput(text: string): string[] {
  const lines = text.split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
  const isLink = (w: string) => /^https?:\/\//i.test(w);
  const items = lines.flatMap((line) => {
    const words = line.split(/\s+/);
    return words.length > 1 && words.every(isLink) ? words : [line];
  });
  return [...new Set(items)];
}

export function looksLikeLink(text: string): boolean {
  const t = text.trim();
  return t.length < 4096 && !/\s/.test(t) && /^https?:\/\/[^/]+\.[^/]+/i.test(t);
}

export function quality(height: number): string {
  return height >= 4320 ? "8K" : height >= 2160 ? "4K" : height >= 1440 ? "1440p" : `${height}p`;
}

/** Local date-time string an <input type="datetime-local"> understands. */
export function localDateTime(d: Date): string {
  return new Date(d.getTime() - d.getTimezoneOffset() * 60_000).toISOString().slice(0, 16);
}

/** "1-10, 15, 20-, -3" → positions from 0; null when it makes no sense. The same rules as in the engine. */
export function pickItems(text: string, count: number): number[] | null {
  const on = new Set<number>();
  for (const part of text.split(/[,;\s]+/).filter(Boolean)) {
    const m = /^(\d{1,7})?(-)?(\d{1,7})?$/.exec(part);
    if (!m || (!m[1] && !m[3]) || (!m[2] && m[3])) return null;
    const a = m[1] ? Number(m[1]) : m[2] ? Math.max(1, count - Number(m[3]) + 1) : 0;
    const b = !m[2] ? a : m[1] && m[3] ? Number(m[3]) : count;
    if (a < 1 || (m[3] !== undefined && Number(m[3]) < 1) || (a > b && b !== count)) return null;
    for (let i = a; i <= Math.min(b, count); i++) on.add(i - 1);
  }
  return [...on].sort((x, y) => x - y);
}

/** "01:30" ↔ minutes after midnight. */
export const toMinutes = (t: string) => Number(t.slice(0, 2)) * 60 + Number(t.slice(3, 5));
export const fromMinutes = (m: number) => `${String(Math.floor(m / 60)).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`;

/** The next time the clock shows this, in seconds. */
export function nextAt(minutes: number, after = new Date()): number {
  const d = new Date(after);
  d.setHours(Math.floor(minutes / 60), minutes % 60, 0, 0);
  if (d.getTime() <= after.getTime() + 60_000) d.setDate(d.getDate() + 1);
  return Math.floor(d.getTime() / 1000);
}

/** "today 23:00", "tomorrow 01:00", "Tue 01:00", "12 Dec 01:00". */
export function whenText(seconds: number, now = Date.now()): string {
  const d = new Date(seconds * 1000);
  const time = d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  const days = Math.round((new Date(d).setHours(0, 0, 0, 0) - new Date(now).setHours(0, 0, 0, 0)) / 86_400_000);
  const day = days === 0 ? "today" : days === 1 ? "tomorrow" : days > 1 && days < 7 ? d.toLocaleDateString([], { weekday: "short" }) : d.toLocaleDateString([], { day: "numeric", month: "short" });
  return `${day} ${time}`;
}

export function csv(rows: (string | number)[][]): string {
  // A leading =, +, - or @ would run as a formula in a spreadsheet.
  const cell = (v: string | number) => {
    const s = String(v);
    const safe = typeof v === "string" && /^[=+\-@\t\r]/.test(s) ? `'${s}` : s;
    return /[",\n]/.test(safe) ? `"${safe.replaceAll('"', '""')}"` : safe;
  };
  return rows.map((r) => r.map(cell).join(",")).join("\r\n");
}

/** What people see instead of the names of the programs the app uses inside. */
export function toolName(name: string): string {
  const plain: Record<string, string> = {
    "yt-dlp": "Site support",
    ffmpeg: "Video and sound tools",
    Deno: "Page reader",
    "gallery-dl": "Picture posts",
  };
  return plain[name] ?? "A part of the app";
}

/** The ending of a file name, without the dot: "report.PDF" → "pdf". */
export function extension(name: string): string {
  const dot = name.lastIndexOf(".");
  return dot > 0 && name.length - dot <= 9 ? name.slice(dot + 1).toLowerCase() : "";
}

/** What kind of file this is, in words people use. */
export function fileKind(name: string, mime?: string | null): string {
  const e = extension(name);
  const groups: [string, string[]][] = [
    ["PDF document", ["pdf"]],
    ["Archive", ["zip", "rar", "7z", "tar", "gz", "tgz", "xz", "bz2", "zst"]],
    ["Program", ["exe", "msi", "dmg", "pkg", "apk", "aab", "ipa", "deb", "rpm", "appimage", "jar"]],
    ["Disk image", ["iso", "img"]],
    ["Document", ["doc", "docx", "odt", "rtf", "pages"]],
    ["Spreadsheet", ["xls", "xlsx", "ods", "csv", "numbers"]],
    ["Presentation", ["ppt", "pptx", "odp", "key"]],
    ["Book", ["epub", "mobi", "azw3"]],
    ["Picture", ["jpg", "jpeg", "png", "gif", "webp", "heic", "avif", "svg", "bmp", "tif", "tiff"]],
    ["Video", ["mp4", "mov", "mkv", "webm", "avi", "m4v"]],
    ["Sound", ["mp3", "m4a", "aac", "flac", "wav", "ogg", "opus"]],
    ["Text", ["txt", "md", "json", "xml", "log"]],
    ["Font", ["ttf", "otf", "woff", "woff2"]],
    ["Torrent", ["torrent"]],
  ];
  const hit = groups.find(([, list]) => list.includes(e));
  if (hit) return hit[0];
  const top = mime?.split("/")[0];
  return top === "image" ? "Picture" : top === "video" ? "Video" : top === "audio" ? "Sound" : top === "text" ? "Text" : "File";
}
