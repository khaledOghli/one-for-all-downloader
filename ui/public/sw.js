// Opens the app without a connection. Never touches the API or saved files.
const CACHE = "ofa-1";
addEventListener("install", (e) => e.waitUntil(caches.open(CACHE).then((c) => c.addAll(["/", "/icon.svg", "/theme.js"])).then(() => skipWaiting())));
addEventListener("activate", (e) => e.waitUntil(caches.keys().then((all) => Promise.all(all.filter((k) => k !== CACHE).map((k) => caches.delete(k)))).then(() => clients.claim())));
addEventListener("fetch", (e) => {
  const url = new URL(e.request.url);
  if (e.request.method !== "GET" || url.origin !== location.origin || url.pathname.startsWith("/api/")) return;
  const keep = (key) => (r) => {
    if (r.ok && r.type === "basic") {
      const copy = r.clone();
      e.waitUntil(caches.open(CACHE).then((c) => c.put(key, copy)));
    }
    return r;
  };
  if (url.pathname.startsWith("/assets/")) {
    // Their names change with their contents.
    e.respondWith(caches.match(e.request).then((hit) => hit ?? fetch(e.request).then(keep(e.request))));
  } else if (e.request.mode === "navigate") {
    // Not under its own address: a shared link is in there.
    e.respondWith(fetch(e.request).then(keep("/")).catch(() => caches.match("/")));
  }
});
