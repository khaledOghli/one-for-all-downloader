// What both halves need. Pure, so it can be tested without a browser.
const MEDIA = /^(video|audio)\/|mpegurl|dash\+xml/i;
const PIECE = /mp2t|iso\.segment/i;

/** Whether an answer is a whole video, song or stream, rather than a piece of one. */
function isMedia({ url, type, size }) {
  let path;
  try {
    const u = new URL(url);
    if (u.protocol !== "https:" && u.protocol !== "http:") return false;
    path = u.pathname.toLowerCase();
  } catch {
    return false;
  }
  if (/\.(ts|m4s|cmfv|cmfa|vtt|srt|key)$/.test(path) || PIECE.test(type)) return false;
  if (/\.(m3u8|mpd)$/.test(path) || /mpegurl|dash\+xml/i.test(type)) return true;
  return MEDIA.test(type) && (size === null || size > 200_000);
}

/** The address that opens the app. It only ever shows what it is given; the person decides there. */
function handOver(page, title, media) {
  const q = new URLSearchParams({ url: page });
  if (title) q.set("title", title.slice(0, 160));
  for (const m of (media ?? []).slice(0, 6)) q.append("media", m);
  return `oneforall://get?${q}`;
}

if (typeof module !== "undefined") module.exports = { isMedia, handOver };
