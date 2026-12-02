if (typeof importScripts === "function") importScripts("shared.js");

const key = (tab) => `tab-${tab}`;
// Answers arrive at the same time; one change after the other keeps them all.
let turn = Promise.resolve();
const inTurn = (work) => (turn = turn.then(work, work));

async function badge(tab, n) {
  try {
    await chrome.action.setBadgeBackgroundColor({ color: "#14705a" });
    await chrome.action.setBadgeText({ tabId: tab, text: n ? String(n) : "" });
  } catch {
    // The tab is gone.
  }
}

async function remember(tab, url) {
  const all = (await chrome.storage.session.get(key(tab)))[key(tab)] ?? [];
  // The same stream is asked for again and again, with other numbers behind it.
  const same = (a, b) => a.split("?")[0] === b.split("?")[0];
  if (all.some((x) => same(x, url))) return;
  const next = [url, ...all].slice(0, 20);
  await chrome.storage.session.set({ [key(tab)]: next });
  await badge(tab, next.length);
}

async function forget(tab) {
  await chrome.storage.session.remove(key(tab));
  await badge(tab, 0);
}

// Only sees sites the person allowed in the popup.
chrome.webRequest.onHeadersReceived.addListener(
  (d) => {
    if (d.tabId < 0 || d.statusCode >= 400) return;
    const head = (n) => d.responseHeaders?.find((h) => h.name.toLowerCase() === n)?.value ?? null;
    const length = head("content-range")?.split("/")[1] ?? head("content-length");
    if (isMedia({ url: d.url, type: head("content-type") ?? "", size: length && /^\d+$/.test(length) ? Number(length) : null })) inTurn(() => remember(d.tabId, d.url));
  },
  { urls: ["<all_urls>"], types: ["media", "xmlhttprequest", "other", "object"] },
  ["responseHeaders"],
);
chrome.webRequest.onBeforeRequest.addListener((d) => void inTurn(() => forget(d.tabId)), { urls: ["<all_urls>"], types: ["main_frame"] });
chrome.tabs.onRemoved.addListener((tab) => void inTurn(() => forget(tab)));

chrome.runtime.onInstalled.addListener(async () => {
  await chrome.contextMenus.removeAll();
  chrome.contextMenus.create({ id: "link", title: "Download link with One for All", contexts: ["link"] });
  chrome.contextMenus.create({ id: "media", title: "Download with One for All", contexts: ["video", "audio", "image"] });
  chrome.contextMenus.create({ id: "page", title: "Download page with One for All", contexts: ["page"] });
});

chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  const src = info.srcUrl?.startsWith("http") ? info.srcUrl : null;
  const page = info.menuItemId === "link" ? info.linkUrl : (info.pageUrl ?? tab?.url);
  if (!page?.startsWith("http")) return;
  const target = info.mediaType === "image" && src ? handOver(src, "", []) : handOver(page, tab?.title ?? "", info.menuItemId === "media" && src ? [src] : []);
  // Opening the app's own address leaves the page where it is.
  await chrome.tabs.update(tab.id, { url: target });
});
