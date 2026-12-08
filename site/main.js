// Fills the download cards from downloads.js and points the big button at this
// visitor's system. Works without it too: every card links to #get.
(() => {
  const cfg = window.OFA;
  if (!cfg) return;
  const d = cfg.downloads;

  const ua = navigator.userAgent;
  const touchMac = /Macintosh/.test(ua) && navigator.maxTouchPoints > 1; // iPad asking for the desktop site
  const os = /Android/i.test(ua) ? "android"
    : /iPhone|iPad|iPod/.test(ua) || touchMac ? "iphone"
    : /Mac/.test(ua) ? "mac"
    : /Win/.test(ua) ? "windows"
    : /Linux|CrOS/.test(ua) ? "linux" : null;
  const names = { mac: "Mac", windows: "Windows", android: "Android", iphone: "iPhone", linux: "Linux", extension: "the browser" };

  const fileName = (path) => decodeURIComponent(path.split("/").pop());
  const link = (entry, text, primary) => {
    const a = document.createElement("a");
    a.className = primary ? "button primary" : "button";
    a.href = entry.file;
    a.setAttribute("download", fileName(entry.file));
    a.textContent = text;
    return a;
  };

  for (const el of document.querySelectorAll("[data-version]")) el.textContent = cfg.version;
  for (const el of document.querySelectorAll("[data-needs]")) el.textContent = d[el.dataset.needs]?.needs ?? "";

  for (const el of document.querySelectorAll("[data-act]")) {
    const key = el.dataset.act;
    const entry = d[key];
    if (entry?.source) {
      // iPhone: AltStore adds the source and installs from it; the .ipa is for SideStore and by hand.
      const add = document.createElement("a");
      add.className = key === os ? "button primary" : "button";
      add.href = `altstore://source?url=${encodeURIComponent(entry.source)}`;
      add.textContent = "Add to AltStore";
      el.append(add, " ", link(entry, "Download the .ipa", false));
    } else if (entry?.file) {
      el.append(link(entry, key === "extension" ? "Download the extension" : `Download for ${names[key]}`, key === os || (!os && key === "mac")));
      if (entry.size) {
        const s = document.createElement("span");
        s.className = "size";
        s.textContent = `${entry.size} · version ${cfg.version}`;
        el.append(s);
      }
    } else {
      const s = document.createElement("span");
      s.className = "soon";
      s.textContent = "Coming soon";
      el.append(s);
    }
  }

  // Second choices inside a card: Intel Macs, older Android phones, the Linux .deb.
  const also = { macIntel: "Mac with an Intel chip?", androidOld: "Older phone? Get the version for", linuxDeb: "Ubuntu, Debian or Mint? The" };
  const alsoLink = { macIntel: "Get the Intel version", androidOld: "phones from before 2017", linuxDeb: ".deb package" };
  for (const el of document.querySelectorAll("[data-also]")) {
    const entry = d[el.dataset.also];
    if (!entry?.file) {
      el.hidden = true;
      continue;
    }
    const a = document.createElement("a");
    a.href = entry.file;
    a.setAttribute("download", fileName(entry.file));
    a.textContent = alsoLink[el.dataset.also];
    el.append(`${also[el.dataset.also]} `, a, entry.size ? ` (${entry.size}).` : ".");
  }

  // Mark the card for this device and aim the big button at it.
  const card = os && document.querySelector(`.system[data-os="${os}"]`);
  if (card) {
    card.classList.add("here");
    const tag = document.createElement("span");
    tag.className = "here-tag";
    tag.textContent = "This device";
    card.querySelector("h3").append(tag);
  }
  const main = document.getElementById("main-download");
  const label = document.getElementById("main-label");
  const meta = document.getElementById("main-meta");
  const mine = os && d[os];
  if (mine?.source) {
    main.href = `altstore://source?url=${encodeURIComponent(mine.source)}`;
    label.textContent = "Add to AltStore";
    meta.textContent = `Free · version ${cfg.version} · needs AltStore, see below`;
  } else if (mine?.file) {
    main.href = mine.file;
    main.setAttribute("download", fileName(mine.file));
    label.textContent = `Download for ${names[os]}`;
    meta.textContent = `Free · ${mine.size} · version ${cfg.version}`;
  } else if (os) {
    label.textContent = `Coming soon for ${names[os]}`;
    meta.textContent = "See every system below";
  } else {
    label.textContent = "Choose your system";
  }
})();
