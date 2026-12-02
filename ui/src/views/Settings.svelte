<script lang="ts">
  import { bridge } from "../lib/bridge";
  import FolderField from "../lib/FolderField.svelte";
  import OptionsForm from "../lib/OptionsForm.svelte";
  import { app } from "../lib/state.svelte";
  import Phone from "../lib/Phone.svelte";
  import { setTheme, theme, type Theme } from "../lib/theme";
  import { chime } from "../lib/sound";
  import { fromMinutes, toMinutes } from "../lib/format";
  import Icon, { type IconName } from "../lib/Icon.svelte";
  import { blankOptions, fill } from "../lib/state.svelte";
  import type { Settings, Watched } from "../lib/types";

  const parts: { id: string; name: string; icon: IconName; show: boolean }[] = [
    { id: "saving", name: "Saving", icon: "folder", show: true },
    { id: "format", name: "Usual format", icon: "media", show: true },
    { id: "links", name: "Copied links", icon: "inbox", show: true },
    { id: "hours", name: "Schedule", icon: "clock", show: true },
    { id: "watch", name: "Watched folders", icon: "convert", show: true },
    { id: "net", name: "Connection", icon: "down", show: true },
    { id: "private", name: "Private media", icon: "open", show: true },
    { id: "phone", name: "Phone", icon: "phone", show: !!bridge.desktop },
    { id: "look", name: "App", icon: "settings", show: true },
  ];
  let part = $state("saving");
  const days = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
  const mac = /Mac/.test(navigator.userAgent);
  let login = $state(false);
  $effect(() => void bridge.desktop?.startsWithComputer().then((v) => (login = v), () => {}));
  async function setLogin(on: boolean) {
    login = (await app.attempt(() => bridge.desktop!.setStartsWithComputer(on))) ?? login;
  }
  /** What a watched folder turns things into, in a few words. */
  const results = [
    ["mp4", "MP4, plays everywhere", { type: "video", container: "mp4", maxHeight: null, compatible: true, codec: "auto" }],
    ["small", "MP4, half the size", { type: "video", container: "mp4", maxHeight: null, compatible: true, codec: "h265" }],
    ["mp3", "MP3", { type: "audio", format: "mp3", bitrate: null }],
    ["m4a", "M4A", { type: "audio", format: "m4a", bitrate: null }],
    ["flac", "FLAC", { type: "audio", format: "flac", bitrate: null }],
    ["jpg", "JPG pictures", { type: "image", format: "jpg", at: 0, every: 0, sheet: false, width: 0 }],
    ["webp", "WebP pictures", { type: "image", format: "webp", at: 0, every: 0, sheet: false, width: 0 }],
  ] as const;
  const resultOf = (w: Watched) => results.find(([, , o]) => JSON.stringify(o) === JSON.stringify(w.options.output))?.[0] ?? "mp4";
  const addWatched = () => (s.watched = [...s.watched, { path: "", paused: false, options: blankOptions() }]);
  let s = $state(ready($state.snapshot(app.settings) as Settings));
  function ready(x: Settings): Settings {
    return { ...x, defaults: fill(x.defaults), watched: x.watched.map((w) => ({ ...w, options: fill(w.options) })) };
  }
  let mbps = $state(app.settings?.speedLimit ? String(app.settings.speedLimit / 1e6) : "");
  const sorted = (x: unknown) => JSON.stringify(x, (_, v) => (v && typeof v === "object" && !Array.isArray(v) ? Object.fromEntries(Object.entries(v).sort()) : v));
  const changed = $derived(sorted({ ...s, speedLimit: limit(), phone: app.settings?.phone }) !== sorted(app.settings ? ready($state.snapshot(app.settings) as Settings) : null));
  let look = $state<Theme>(theme());
  let signedIn = $state(false);
  let site = $state("");
  const refresh = async () => (signedIn = (await bridge.desktop?.signedIn().catch(() => false)) ?? false);
  $effect(() => {
    void refresh();
    addEventListener("focus", refresh);
    return () => removeEventListener("focus", refresh);
  });
  async function reset() {
    const standard = await app.attempt(() => bridge.defaultSettings());
    if (!standard) return;
    s = ready({ ...standard, downloadDir: s.downloadDir, watched: s.watched });
    mbps = "";
    app.say("Standard settings filled in. Save to keep them.");
  }
  const cap = (b: string) => b[0]!.toUpperCase() + b.slice(1);

  function limit() {
    const n = Number(mbps.replace(",", "."));
    return Number.isFinite(n) && n > 0 ? Math.round(n * 1e6) : 0;
  }
  async function save() {
    const next = { ...($state.snapshot(s) as Settings), phone: app.settings?.phone ?? false, speedLimit: limit(), proxy: s.proxy?.trim() || null, watched: s.watched.filter((w) => w.path) };
    const saved = await app.attempt(() => bridge.saveSettings(next));
    if (saved) {
      app.settings = saved;
      s = ready(structuredClone(saved));
      app.say("Settings saved");
    }
  }
</script>

<form class="settings" onsubmit={(e) => { e.preventDefault(); void save(); }}>
  <h2 class="display">Settings</h2>
  <div class="parts" role="tablist" aria-label="Settings">
    {#each parts.filter((p) => p.show) as p (p.id)}
      <button type="button" role="tab" class="chip" class:on={part === p.id} aria-selected={part === p.id} aria-controls="part" onclick={() => (part = p.id)}><Icon name={p.icon} size={16} />{p.name}</button>
    {/each}
  </div>

  <div class="card stack" id="part" role="tabpanel" aria-label={parts.find((p) => p.id === part)?.name}>
  {#if part === "saving"}
    <FolderField label="Download folder" bind:value={s.downloadDir} />
    <div class="list">
      <label class="switch"><span>A folder for each playlist</span><input type="checkbox" role="switch" bind:checked={s.groupCollections} /></label>
      <label class="switch"><span>A folder for the parts or chapters of one video</span><input type="checkbox" role="switch" bind:checked={s.partFolders} /></label>
      <label class="switch"><span>A folder for each format<small>MP4, MP3 and so on.</small></span><input type="checkbox" role="switch" bind:checked={s.formatFolders} /></label>
      <label class="switch"><span>Number the files of a playlist</span><input type="checkbox" role="switch" bind:checked={s.numberPlaylists} /></label>
      <label class="switch"><span>Number parts and chapters</span><input type="checkbox" role="switch" bind:checked={s.numberParts} /></label>
      <label class="switch"><span>Resolution in the file name<small>Like “Title [1080p].mp4”.</small></span><input type="checkbox" role="switch" bind:checked={s.qualityInName} /></label>
      <label class="switch"><span>Take finished downloads off the list<small>The files stay where they are.</small></span><input type="checkbox" role="switch" bind:checked={s.clearFinished} /></label>
    </div>
  {:else if part === "format"}
    <OptionsForm bind:options={s.defaults} simple />
    <label class="switch"><span>Download right after looking up<small>Skips the options and uses this format.</small></span><input type="checkbox" role="switch" bind:checked={s.oneClick} /></label>
  {:else if part === "links"}
    {#if bridge.desktop}
      <fieldset class="stack">
        <legend class="label">When I copy a link in any app</legend>
        <div class="seg">
          {#each [["off", "Nothing"], ["ask", "Collect it"], ["get", "Download it"]] as [v, n] (v)}<label><input type="radio" name="catch" checked={s.catch === v} onchange={() => (s.catch = v as Settings["catch"])} /><span>{n}</span></label>{/each}
        </div>
      </fieldset>
      <p class="small muted">Only links to sites and files this app can save are looked at, and nothing is asked of a site until you copied one. Sign-in, password and one-time links are left alone, and so is what a password manager copies. {mac ? "macOS may ask once whether the app may paste; choose Always Allow." : ""}</p>
      <div class="list">
        <label class="switch"><span>Pick up a copied link when I open this window</span><input type="checkbox" role="switch" bind:checked={s.watchClipboard} /></label>
        <label class="switch"><span>Key combination<small>{mac ? "⌥ ⇧ ⌘ D" : "Ctrl Alt Shift D"} downloads the copied link from any app.</small></span><input type="checkbox" role="switch" bind:checked={s.hotkey} /></label>
      </div>
    {/if}
    <div class="stack">
      <h3>A button for your browser</h3>
      <p class="small">Drag this to your bookmarks bar. On any page, press it to bring the page here.</p>
      <div class="row wrap"><!-- eslint-disable-next-line --><a class="btn" href={bridge.desktop ? "javascript:location.href='oneforall://get?url='+encodeURIComponent(location.href)" : `javascript:window.open('${location.origin}/?url='+encodeURIComponent(location.href))`} onclick={(e) => { e.preventDefault(); app.say("Drag it to your bookmarks bar"); }}><Icon name="down" size={18} />Download this page</a></div>
      {#if bridge.desktop}<p class="small muted">There is also an extension for Chrome, Edge and Firefox in the folder “extension” of the project. It finds the videos a page plays.</p>{/if}
    </div>
  {:else if part === "hours"}
    <label class="switch"><span>Only download at certain hours<small>Useful for cheaper or faster internet at night. Start now always works.</small></span><input type="checkbox" role="switch" bind:checked={s.hours.on} /></label>
    {#if s.hours.on}
      <div class="pair">
        <label class="field"><span>From</span><input type="time" value={fromMinutes(s.hours.from)} onchange={(e) => e.currentTarget.value && (s.hours.from = toMinutes(e.currentTarget.value))} /></label>
        <label class="field"><span>Until</span><input type="time" value={fromMinutes(s.hours.to)} onchange={(e) => e.currentTarget.value && (s.hours.to = toMinutes(e.currentTarget.value))} /></label>
        <label class="field"><span>At other times</span><select bind:value={s.hours.slow}><option value={0}>Wait</option>{#each [0.1, 0.25, 0.5, 1, 2] as m (m)}<option value={m * 1e6}>Go on at {m} MB/s</option>{/each}</select></label>
      </div>
      <fieldset><legend class="label">On</legend><div class="chips">{#each days as d, i (d)}<label class="chip"><input class="sr" type="checkbox" checked={((s.hours.days >> i) & 1) === 1} onchange={() => (s.hours.days ^= 1 << i)} />{d}</label>{/each}</div></fieldset>
    {/if}
    <div class="list">
      <label class="switch"><span>Go on with unfinished downloads when the app opens</span><input type="checkbox" role="switch" bind:checked={s.carryOn} /></label>
      {#if bridge.desktop}
        <label class="switch"><span>Stay in the menu bar when the window is closed<small>So planned downloads and followed channels go on.</small></span><input type="checkbox" role="switch" bind:checked={s.background} /></label>
        <label class="switch"><span>Open when the computer starts</span><input type="checkbox" role="switch" checked={login} onchange={(e) => setLogin(e.currentTarget.checked)} /></label>
        <label class="switch"><span>Keep the computer awake while downloading</span><input type="checkbox" role="switch" bind:checked={s.keepAwake} /></label>
      {/if}
    </div>
  {:else if part === "watch"}
    <p class="small muted">Whatever lands in one of these folders is converted by itself. What is already in them is left alone, and originals stay.</p>
    {#each s.watched as w, i (i)}
      <div class="watched stack">
        <FolderField label="Folder" bind:value={w.path} />
        <div class="row wrap">
          <label class="field grow"><span>Turn into</span><select value={resultOf(w)} onchange={(e) => { const r = results.find(([v]) => v === e.currentTarget.value); if (r) w.options.output = { ...r[2] }; }}>{#each results as [v, n] (v)}<option value={v}>{n}</option>{/each}</select></label>
          <label class="switch"><span>On</span><input type="checkbox" role="switch" checked={!w.paused} onchange={(e) => (w.paused = !e.currentTarget.checked)} /></label>
          <button type="button" class="btn plain icon" aria-label="Stop watching {w.path}" title="Remove" onclick={() => (s.watched = s.watched.filter((_, k) => k !== i))}><Icon name="close" /></button>
        </div>
      </div>
    {/each}
    <button type="button" class="btn" style="justify-self: start" onclick={addWatched}><Icon name="plus" size={18} />Watch a folder</button>
  {:else if part === "net"}
    <div class="pair">
      <label class="field"><span>Downloads at once</span><input type="number" min="1" max="20" bind:value={s.parallel} /></label>
      <label class="field"><span>Connections per file</span><input type="number" min="1" max="32" bind:value={s.connections} /></label>
      <label class="field"><span>Speed limit (MB/s)</span><input type="text" inputmode="decimal" placeholder="None" bind:value={mbps} /></label>
    </div>
    <label class="field"><span>Proxy</span><input type="text" spellcheck="false" autocomplete="off" placeholder="socks5://host:port" value={s.proxy ?? ""} oninput={(e) => (s.proxy = e.currentTarget.value || null)} /></label>
  {:else if part === "private"}
    {#if bridge.desktop}
      <p>Sign in to a site in a window of this app. Downloads then use that sign-in, and “Download this page” in the window brings a page here.</p>
      <div class="row wrap">
        <input class="grow" type="text" aria-label="Address of the site" placeholder="instagram.com" spellcheck="false" bind:value={site} />
        <button type="button" class="btn" disabled={!site.trim()} onclick={() => app.attempt(() => bridge.desktop!.browse(site))}>Open and sign in</button>
        {#if signedIn}<button type="button" class="btn danger" onclick={async () => { await app.attempt(() => bridge.desktop!.forgetSignIns()); await refresh(); app.say("Signed out everywhere"); }}>Forget sign-ins</button>{/if}
      </div>
    {/if}
    <label class="field"><span>Use the sign-in from</span>
      <select value={s.cookiesFrom ?? ""} onchange={(e) => (s.cookiesFrom = e.currentTarget.value || null)}>
        <option value="">{bridge.desktop ? "The window above" : "No browser"}</option>
        {#each app.info?.browsers ?? [] as b (b)}<option value={b}>{cap(b)}</option>{/each}
      </select>
    </label>
    <p class="small muted">For media you can already see when signed in. The cookies are read on this computer and only sent to the site they belong to. Some sites limit accounts that download a lot.</p>
  {:else if part === "phone"}
    <Phone />
  {:else if part === "look"}
    <div class="pair">
      <label class="field"><span>Colours</span><select bind:value={look} onchange={() => setTheme(look)}><option value="system">Like the system</option><option value="light">Light</option><option value="dark">Dark</option></select></label>
      <label class="field"><span>Play a sound</span><select bind:value={s.sound} onchange={() => s.sound !== "off" && chime(true)}><option value="off">Never</option><option value="each">After every download</option><option value="all">When everything is done</option></select></label>
    </div>
    {#if bridge.desktop}<label class="switch"><span>Tell me when a download finishes</span><input type="checkbox" role="switch" bind:checked={s.notify} /></label>{/if}
    <div class="row wrap"><button type="button" class="btn" onclick={reset}>Standard settings</button><a class="small" href="#/privacy">Privacy policy</a><span class="small muted">One for All {app.info?.version}{app.info && app.info.gpu !== "none" ? `, ${app.info.gpu} conversion` : ""}</span></div>
  {/if}
  </div>
  {#if changed}<div class="bar rise"><span class="grow">You have unsaved changes</span><button type="button" class="btn plain" onclick={() => { s = ready($state.snapshot(app.settings) as Settings); mbps = app.settings?.speedLimit ? String(app.settings.speedLimit / 1e6) : ""; }}>Undo</button><button class="btn go">Save</button></div>{/if}
</form>

<style>
  .settings { display: grid; grid-template-columns: minmax(0, 1fr); gap: 16px; align-content: start; }
  h3 { font-size: 1rem; }
  .parts { display: flex; flex-wrap: wrap; gap: 8px; }
  .parts .on { background: var(--tint); border-color: var(--stored); color: var(--stored); }
  .list > .switch:not(:last-child) { border-block-end: 1px solid var(--line); }
  fieldset legend { padding-block-end: 8px; }
  .watched { padding: 16px; background: var(--sunken); border-radius: var(--r-s); }
  .watched .row { align-items: end; }
  .bar { position: sticky; inset-block-end: 12px; display: flex; align-items: center; gap: 8px; padding: 8px 8px 8px 18px; background: var(--raised); border: 1px solid var(--line); border-radius: 18px; box-shadow: var(--float); }
  @media (max-width: 860px) {
    .bar { inset-block-end: calc(76px + env(safe-area-inset-bottom)); }
    .parts { flex-wrap: nowrap; overflow-x: auto; scrollbar-width: none; margin-inline: calc(-1 * clamp(16px, 4vw, 28px)); padding-inline: clamp(16px, 4vw, 28px); padding-block: 4px; }
    .parts .chip { flex: none; }
  }
</style>
