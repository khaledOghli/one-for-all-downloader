const $ = (id) => document.getElementById(id);

async function start() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  const web = /^https?:/.test(tab?.url ?? "");
  const open = async (url) => {
    await chrome.tabs.update(tab.id, { url });
    window.close();
  };
  $("title").textContent = web ? tab.title : "This page cannot be downloaded";
  $("page").disabled = !web;
  const all = `tab-${tab?.id}`;
  const media = (await chrome.storage.session.get(all))[all] ?? [];
  $("page").addEventListener("click", () => open(handOver(tab.url, tab.title, media)));

  const allowed = await chrome.permissions.contains({ origins: ["<all_urls>"] });
  $("ask").hidden = allowed;
  $("none").hidden = !allowed || !web || media.length > 0;
  $("found").hidden = !media.length;
  for (const url of media) {
    const u = new URL(url);
    const name = decodeURIComponent(u.pathname.split("/").pop() || u.hostname);
    const kind = /\.(m3u8|mpd)$/i.test(u.pathname) ? "stream" : (/\.(\w{2,4})$/.exec(u.pathname)?.[1] ?? "media");
    const button = document.createElement("button");
    const text = document.createElement("span");
    const tag = document.createElement("b");
    text.textContent = name;
    tag.textContent = kind;
    button.title = url;
    button.append(text, tag);
    button.addEventListener("click", () => open(handOver(tab.url, tab.title, [url])));
    const li = document.createElement("li");
    li.append(button);
    $("list").append(li);
  }
  $("allow").addEventListener("click", async () => {
    // Nothing may be awaited before this, or the press no longer counts.
    const yes = await chrome.permissions.request({ origins: ["<all_urls>"] });
    $("ask").hidden = yes;
    $("none").hidden = !yes;
  });
}

start();
