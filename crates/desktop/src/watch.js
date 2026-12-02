// Runs in every page and frame of the browser window. Notes the addresses of
// what its players load, so "Download" also works where no extractor does.
(() => {
  const found = new Map(); // address -> how sure we are that it is the video
  let locked = false;
  const ADS = /doubleclick|googlesyndication|dclk|imasdk|adservice|amazon-adsystem|adsafeprotected|\/(ads?|vast|preroll)\//i;
  const note = (raw, sure) => {
    try {
      const u = new URL(raw, document.baseURI);
      if (!/^https?:$/.test(u.protocol) || u.href.length > 6000 || ADS.test(u.href)) return;
      // The first playlist a player asks for is the one that lists the rest.
      found.set(u.href, Math.max(sure, found.get(u.href) ?? 0));
      if (found.size > 60) found.delete(found.keys().next().value);
    } catch {}
  };
  const byName = (raw) => {
    const path = String(raw).split(/[?#]/)[0];
    if (/\.(m3u8|mpd)$/i.test(path)) note(raw, 5);
    else if (/\.(mp4|webm|mov|m4v|mkv|mp3|m4a|ogg|flac)$/i.test(path) && !/(seg|frag|chunk|init)[^/]*$/i.test(path) && !/\/range\/|[?&](range|bytestart|byterange)=/i.test(raw)) note(raw, 1);
  };
  const byType = (raw, type) => {
    if (/mpegurl|dash\+xml/i.test(type)) note(raw, 5);
  };
  // What scripts fetch. Wrapped, never changed: the page gets the same answer.
  const fetchWas = window.fetch;
  if (fetchWas) {
    window.fetch = function (...args) {
      const p = Reflect.apply(fetchWas, this, args);
      p.then((r) => { byName(r.url); byType(r.url, r.headers.get("content-type") ?? ""); }, () => {});
      return p;
    };
  }
  const openWas = XMLHttpRequest.prototype.open;
  XMLHttpRequest.prototype.open = function (...args) {
    this.addEventListener("load", () => { byName(this.responseURL); byType(this.responseURL, this.getResponseHeader("content-type") ?? ""); });
    return Reflect.apply(openWas, this, args);
  };
  // What elements load by themselves, frames included.
  try {
    new PerformanceObserver((l) => l.getEntries().forEach((e) => byName(e.name))).observe({ type: "resource", buffered: true });
  } catch {}
  // A few seconds without end are usually an advert or a decoration.
  const weigh = (v) => (/^https?:/.test(v.currentSrc) ? note(v.currentSrc, v.duration > 45 || v.duration === Infinity ? 4 : 2) : undefined);
  const played = (e) => { if (e.target instanceof HTMLMediaElement) weigh(e.target); };
  for (const name of ["loadedmetadata", "playing"]) document.addEventListener(name, played, true);
  // Encrypted on purpose. Nothing useful can be saved, so say so.
  document.addEventListener("encrypted", () => (locked = true), true);

  const mine = () => {
    document.querySelectorAll("video, audio").forEach(weigh);
    return [...found].map(([url, sure]) => ({ url, sure, from: location.href }));
  };
  if (window.top !== window) {
    addEventListener("message", (e) => {
      if (e.data === "ofa-report" && e.source === window.top) window.top.postMessage({ ofa: mine(), locked }, "*");
    });
    return;
  }

  const collect = () => new Promise((done) => {
    const all = mine();
    let closed = locked;
    const take = (e) => {
      if (!Array.isArray(e.data?.ofa)) return;
      closed ||= e.data.locked === true;
      for (const m of e.data.ofa.slice(0, 60)) if (typeof m?.url === "string" && typeof m.from === "string") all.push({ url: m.url, sure: Number(m.sure) || 0, from: m.from });
    };
    addEventListener("message", take);
    const ask = (w) => { for (let i = 0; i < w.frames.length; i++) { w.frames[i].postMessage("ofa-report", "*"); try { ask(w.frames[i]); } catch {} } };
    ask(window);
    setTimeout(() => { removeEventListener("message", take); done({ all, closed }); }, 250);
  });

  addEventListener("DOMContentLoaded", () => {
    const host = document.createElement("div");
    host.style.cssText = "all:initial;position:fixed;right:20px;bottom:20px;z-index:2147483647";
    const root = host.attachShadow({ mode: "closed" });
    const button = document.createElement("button");
    button.textContent = "Download this page";
    button.style.cssText = "font:600 15px system-ui,sans-serif;min-height:48px;padding:0 20px;border:0;border-radius:9px;background:#ffc83d;color:#1d1600;cursor:pointer;box-shadow:0 4px 18px rgb(0 0 0 / .35)";
    button.addEventListener("click", async (e) => {
      if (!e.isTrusted) return;
      const { all, closed } = await collect();
      const media = all.sort((a, b) => b.sure - a.sure).slice(0, 12);
      location.href = "ofa-download:" + encodeURIComponent(JSON.stringify({ title: document.title.slice(0, 160), media, locked: closed }));
    });
    const back = document.createElement("button");
    back.textContent = "←";
    back.setAttribute("aria-label", "Back");
    back.style.cssText = button.style.cssText + ";background:#0e2a25;color:#e4f0ea;margin-right:8px";
    back.addEventListener("click", () => history.back());
    if (history.length > 1) root.append(back);
    root.append(button);
    document.documentElement.append(host);
  });
})();
