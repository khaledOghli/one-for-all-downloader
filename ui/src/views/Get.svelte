<script lang="ts">
  import { ApiError, bridge } from "../lib/bridge";
  import { bytes, clock, extension, fileKind, looksLikeLink, pickItems, splitInput, toolName } from "../lib/format";
  import Icon, { type IconName } from "../lib/Icon.svelte";
  import Manifold from "../lib/Manifold.svelte";
  import SafetyNote from "../lib/SafetyNote.svelte";
  import OptionsForm from "../lib/OptionsForm.svelte";
  import { advice, app, blankOptions, entryJob } from "../lib/state.svelte";
  import Shelf from "../lib/Shelf.svelte";
  import { tasks } from "../lib/tasks";
  import Thumb from "../lib/Thumb.svelte";
  import Tools from "../lib/Tools.svelte";
  import When from "../lib/When.svelte";
  import type { Collection, Entry, EntryKind, ErrorCode, NewJob, Options, Resolved } from "../lib/types";

  let input = $state("");
  let searchOn = $state("youtube");
  let busy = $state(false);
  let progress = $state("");
  let result = $state<Resolved | null>(null);
  let problem = $state<{ code: ErrorCode; message: string; link: string | null } | null>(null);
  let options = $state<Options>(blankOptions());
  let chosen = $state<Record<number, boolean>>({});
  let kinds = $state<EntryKind | "all">("all");
  let later = $state(false);
  let when = $state<When>();
  let range = $state("");
  let rangeBad = $state(false);
  let backwards = $state(false);
  let join = $state(false);
  let m3u = $state(false);
  let only = $state({ with: "", without: "", min: 0, max: 0 });
  let skipped = $state<string[]>([]);
  let field = $state<HTMLTextAreaElement>();
  let offered = $state("");
  let run = 0;
  let find = $state("");
  let special = $state<Record<number, string>>({});
  let picker = $state<HTMLInputElement>();

  const lines = $derived(splitInput(input));
  const searching = $derived(lines.length === 1 && !/^\S+\.\S+$/.test(lines[0] ?? ""));
  const icons: Record<EntryKind, IconName> = { media: "media", video: "media", image: "image", audio: "audio", document: "file", archive: "file" };
  const kindNames: Record<EntryKind, string> = { media: "Players", video: "Video", image: "Pictures", audio: "Audio", document: "Documents", archive: "Archives" };
  const list = $derived(result?.kind === "collection" ? result.entries.map((e, i) => ({ e, i })) : []);
  const present = $derived([...new Set(list.map((x) => x.e.kind))]);
  const shown = $derived((backwards ? list.toReversed() : list).filter((x) => (kinds === "all" || x.e.kind === kinds) && (!find || `${x.e.title} ${x.e.uploader ?? ""}`.toLowerCase().includes(find.toLowerCase()))));
  const picked = $derived(list.filter((x) => chosen[x.i]));
  const length = $derived(picked.reduce((s, x) => s + (x.e.duration ?? 0), 0));
  const before = $derived(result && result.kind !== "collection" ? app.saved(result.url) : undefined);
  const needsOptions = $derived(list.some((x) => x.e.kind === "media"));
  const allShown = $derived(shown.length > 0 && shown.every((x) => chosen[x.i]));

  function show(r: Resolved | null) {
    result = r;
    kinds = "all";
    find = "";
    special = {};
    following = false;
    when?.reset();
    range = "";
    rangeBad = false;
    backwards = join = m3u = false;
    options = app.defaults();
    if (r?.kind === "collection") {
      // Search results are alternatives; everything else is usually wanted whole.
      chosen = Object.fromEntries(r.entries.map((_, i) => [i, r.source === "playlist"]));
    }
  }

  async function look(wholePage = false) {
    if (!lines.length || busy) return;
    const id = ++run;
    busy = true;
    problem = null;
    skipped = [];
    show(null);
    try {
      const r = lines.length > 1 ? await lookAll(id) : await bridge.resolve(lines[0]!, wholePage, searchOn);
      if (id !== run) return;
      if (app.settings?.oneClick && r.kind !== "collection") {
        options = app.defaults();
        result = r;
        await download();
      } else show(r);
    } catch (e) {
      if (id !== run) return;
      const err = e instanceof ApiError ? e : new ApiError("unknown", String(e));
      problem = played?.locked ? { code: "drm", message: "The site encrypts this video", link: lines[0]! } : { code: err.code as ErrorCode, message: err.message, link: searching ? null : lines[0]! };
      if (problem.code !== "drm" && played?.media.length) usePlayed();
    } finally {
      if (id === run) {
        busy = false;
        progress = "";
      }
    }
  }

  /** Several links become one list; three are looked up at a time. */
  async function lookAll(id: number): Promise<Collection> {
    const found: Entry[][] = lines.map(() => []);
    let next = 0;
    let done = 0;
    const links = [...lines];
    const failed: string[] = [];
    const worker = async () => {
      while (next < links.length && id === run) {
        const i = next++;
        try {
          const r = await bridge.resolve(links[i]!, false, searchOn);
          found[i] =
            r.kind === "collection" ? r.entries
            : r.kind === "media" ? [{ url: r.url, title: r.title, kind: "media", duration: r.duration, thumbnail: r.thumbnail, uploader: r.uploader ?? r.site, item: null }]
            : [{ url: r.url, title: r.name, kind: "document", duration: null, thumbnail: null, uploader: null, item: null }];
        } catch (e) {
          failed.push(`${links[i]}: ${e instanceof Error ? e.message : e}`);
        }
        if (id === run) progress = `${++done} of ${links.length}`;
      }
    };
    await Promise.all([worker(), worker(), worker()]);
    skipped = failed;
    const entries = found.flat();
    if (!entries.length) throw new ApiError("unsupported", "None of these links lead to something that can be saved.");
    return { kind: "collection", url: "", title: `${links.length} links`, site: "", source: "playlist", entries };
  }

  const played = $derived(app.browsed && lines.length === 1 && lines[0] === app.browsed.url ? app.browsed : null);
  /** What the browser window's players loaded, for sites nothing else can read. */
  function usePlayed() {
    if (!played) return;
    const many = played.media.length > 1;
    const name = (url: string) => decodeURIComponent(new URL(url).pathname.split("/").pop() || "video");
    problem = null;
    show({
      kind: "collection", url: played.url, title: played.title || "What was playing", site: new URL(played.url).hostname, source: "page",
      entries: played.media.map((m) => ({ url: m.url, title: many ? `${played.title || "Video"} (${name(m.url)})` : played.title || name(m.url), kind: "media" as const, duration: null, thumbnail: null, uploader: name(m.url), item: null, referer: m.from })),
    });
    // The likeliest one comes first; the rest are usually the same in other sizes.
    chosen = { 0: true };
  }

  function stop() {
    run++;
    busy = false;
    progress = "";
  }

  async function download() {
    const o = $state.snapshot(options) as Options;
    if (!result) return;
    let jobs: NewJob[];
    if (result.kind === "media") jobs = [{ url: result.url, title: o.filename || result.title, site: result.site, thumbnail: result.thumbnail, options: o }];
    else if (result.kind === "file") jobs = [{ url: result.url, title: result.name, options: { ...blankOptions(), output: { type: "file" as const } } }];
    else {
      const c = result;
      const group = app.settings?.groupCollections && c.source !== "search" && c.url && !c.entries[0]?.referer ? c.title : null;
      const order = backwards ? picked.toReversed() : picked;
      const batch = join || m3u ? { id: crypto.randomUUID(), title: c.title, join, list: m3u } : null;
      jobs = order.map(({ e, i }, n) => {
        const j = entryJob(e, { ...o, group }, c);
        if (group && c.source === "playlist" && app.settings?.numberPlaylists) j.options.index = n + 1;
        if (batch && e.kind === "media") {
          j.batch = batch;
          j.options.index ??= n + 1;
        }
        if (e.referer) j.options.filename ||= e.title;
        if (special[i] && e.kind === "media") Object.assign(j.options, specials.find((x) => x.id === special[i])!.on());
        return j;
      });
    }
    const times = when?.times(jobs.length) ?? [];
    if (typeof times === "string") return app.say(times, true);
    if (await app.add(jobs.map((j, i) => ({ ...j, startAt: times[i] ?? null })))) {
      result = null;
      input = "";
      field?.focus();
    }
  }

  /** One item of a list may need something else than the rest. */
  const height = (h: number) => () => ({ output: { type: "video" as const, container: "mp4" as const, maxHeight: h, compatible: true }, maxMb: null });
  const audio = (format: "mp3" | "m4a" | "flac" | "wav") => () => ({ output: { type: "audio" as const, format, bitrate: null }, maxMb: null });
  const specials = [
    ...[2160, 1440, 1080, 720, 480, 360].map((h) => ({ id: `v${h}`, name: h === 2160 ? "4K video" : `${h}p video`, on: height(h) })),
    ...(["mp3", "m4a", "flac", "wav"] as const).map((f) => ({ id: f, name: f.toUpperCase(), on: audio(f) })),
  ];

  async function takeFile(text: string) {
    const found = [...text.matchAll(/https?:\/\/[^\s"'<>,;]+/gi)].map((m) => m[0]);
    if (!found.length) return app.say("There are no links in that file", true);
    input = [...new Set(found)].join("\n");
    await look();
  }
  async function pickList() {
    if (!bridge.desktop) return picker?.click();
    const path = await bridge.desktop.pickList();
    const text = path && (await app.attempt(() => bridge.desktop!.readLinks(path)));
    if (text) await takeFile(text);
  }

  let following = $state(false);
  let hours = $state(24);
  let latest = $state(0);
  async function follow() {
    if (result?.kind !== "collection") return;
    const c = result;
    const all = await app.attempt(() => bridge.follow({ url: c.url, title: c.title, options: $state.snapshot(options) as Options, hours, latest, only: $state.snapshot(only) }));
    if (!all) return;
    app.follows = all;
    following = false;
    app.say(`Following ${c.title}`);
  }
  const canFollow = $derived(result?.kind === "collection" && result.source === "playlist" && !!result.url && !app.info?.hosted);

  /** Choosing from a list without ticking every box. */
  const already = $derived(new Set(app.list.filter((j) => j.state === "done").map((j) => j.url)));
  function choose(keep: (x: (typeof list)[number], i: number) => boolean) {
    chosen = Object.fromEntries(list.map((x, i) => [x.i, keep(x, i)]));
  }
  function useRange(text: string) {
    range = text;
    const hit = pickItems(text, list.length);
    rangeBad = hit === null;
    if (hit && text.trim()) {
      const set = new Set(hit);
      choose((_, i) => set.has(i));
    }
  }
  const savedHere = $derived(list.filter((x) => already.has(x.e.url)).length);
  /** Good to have on the first screen. */
  const starters = tasks.filter((t) => ["mp3", "small", "cut", "join", "reel", "silence", "gif", "pdf"].includes(t.id));

  async function offer() {
    if (!app.settings?.watchClipboard || !bridge.desktop || input || app.view !== "get") return;
    const text = (await bridge.desktop.clipboard()).trim();
    if (looksLikeLink(text) && text !== offered) {
      offered = text;
      input = text;
      void look();
    }
  }
  $effect(() => {
    addEventListener("focus", offer);
    return () => removeEventListener("focus", offer);
  });

  // Anywhere in the window: paste a link, or drop one from another app.
  $effect(() => {
    const free = () => app.view === "get" && !busy;
    const typing = (t: EventTarget | null) => t instanceof HTMLElement && !!t.closest("input, textarea, select, [contenteditable]");
    const take = (text: string) => {
      if (!splitInput(text).every(looksLikeLink) || !text.trim()) return false;
      input = text.trim();
      void look();
      return true;
    };
    const onPaste = (e: ClipboardEvent) => {
      const inField = e.target === field && !input;
      if (free() && (inField || !typing(e.target)) && take(e.clipboardData?.getData("text") ?? "")) e.preventDefault();
    };
    const onDrop = (e: DragEvent) => {
      const file = e.dataTransfer?.files[0];
      if (file && /\.(txt|csv|md|urls)$/i.test(file.name) && file.size < 4e6) {
        e.preventDefault();
        if (free()) void file.text().then(takeFile);
        return;
      }
      const text = e.dataTransfer?.getData("text/uri-list") || e.dataTransfer?.getData("text") || "";
      if (!text) return;
      e.preventDefault();
      if (free()) take(text.split("\n").filter((l) => !l.startsWith("#")).join("\n"));
    };
    const onOver = (e: DragEvent) => e.dataTransfer?.types.some((t) => t.startsWith("text/")) && e.preventDefault();
    addEventListener("paste", onPaste);
    addEventListener("drop", onDrop);
    addEventListener("dragover", onOver);
    return () => {
      removeEventListener("paste", onPaste);
      removeEventListener("drop", onDrop);
      removeEventListener("dragover", onOver);
    };
  });

  $effect(() => {
    const text = app.draft;
    if (!text || busy) return;
    app.draft = null;
    show(null);
    problem = null;
    input = text;
    field?.focus();
  });

  $effect(() => {
    const url = app.request;
    if (!url || busy) return;
    app.request = null;
    input = url;
    void look();
  });

  $effect(() => {
    const text = app.links;
    if (!text || busy) return;
    app.links = null;
    void takeFile(text);
  });

  async function paste() {
    const text = await (bridge.desktop ? bridge.desktop.clipboard() : navigator.clipboard.readText()).catch(() => "");
    if (!text.trim()) return app.say("There is no text on the clipboard", true);
    input = text.trim();
    if (splitInput(text).every(looksLikeLink)) void look();
    else field?.focus();
  }

  function keys(e: KeyboardEvent) {
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      void look();
    }
  }
  const setAll = (on: boolean) => shown.forEach((x) => (chosen[x.i] = on));
</script>

<section class="get" class:home={!busy && !problem && !result}>
  {#if !busy && !problem && !result}
    <div class="hello">
      <h2 class="display">Save anything, from anywhere</h2>
      <p class="lead">Paste one link or a hundred: videos, music, or any file, checked before it is kept. Or type what you are looking for.</p>
    </div>
    <div class="strands"><Manifold /></div>
  {/if}
  <form class="intake" onsubmit={(e) => { e.preventDefault(); void look(); }}>
    <label for="intake" class="sr">Links, one per line, or words to search for</label>
    <!-- svelte-ignore a11y_autofocus -->
    <textarea id="intake" bind:this={field} bind:value={input} onkeydown={keys} rows="1" autofocus spellcheck="false" autocapitalize="off" autocomplete="off" placeholder="Paste a link, or search" disabled={busy}></textarea>
    {#if busy}
      <button type="button" class="btn" onclick={stop}>Stop</button>
    {:else if !input}
      <button type="button" class="btn go" onclick={paste}><Icon name="paste" />Paste</button>
    {:else}
      <button class="btn go" disabled={!lines.length}><Icon name="down" />{lines.length > 1 ? `Look up ${lines.length} links` : searching && lines.length ? "Search" : "Look up"}</button>
    {/if}
  </form>
  <div class="row wrap under small">
    {#if searching}
      <label class="row">Search for <select class="mini" bind:value={searchOn}><option value="youtube">Videos</option><option value="soundcloud">Music</option></select></label>
    {:else if lines.length === 1}
      <button class="chip" disabled={busy} onclick={() => look(true)}><Icon name="grid" size={16} />Everything on this page</button>
    {:else if !lines.length}
      <button class="chip" onclick={pickList}><Icon name="file" size={16} />Links from a file</button>
      {#if bridge.desktop && app.settings}
        <button class="chip" aria-pressed={app.settings.catch !== "off"} onclick={async () => { const s = $state.snapshot(app.settings)!; const saved = await app.attempt(() => bridge.saveSettings({ ...s, catch: s.catch === "off" ? "ask" : "off" })); if (saved) { app.settings = saved; app.say(saved.catch === "off" ? "Copied links are left alone" : "Copy a link anywhere, it is collected here"); } }}><Icon name="inbox" size={16} />Collect copied links</button>
      {/if}
      <input class="sr" type="file" accept=".txt,.csv,.md,.urls" tabindex="-1" aria-hidden="true" bind:this={picker} onchange={async (e) => { const f = e.currentTarget.files?.[0]; e.currentTarget.value = ""; if (f) await takeFile(await f.text()); }} />
    {/if}
    <p class="muted grow" aria-live="polite">{busy ? `Looking${progress ? `, ${progress}` : "…"}` : ""}</p>
  </div>

  {#if busy}
    <div class="card ghost" aria-hidden="true"><div></div><div></div><div></div></div>
  {:else if problem}
    <div class="card stack rise" role="alert">
      <h2>{problem.message}</h2>
      {#if advice(problem.code, !!app.info?.hosted)}<p>{advice(problem.code, !!app.info?.hosted)}</p>{/if}
      {#if problem.link && problem.code !== "drm" && lines.length === 1}
        <div class="row wrap">
          <button class="btn" onclick={() => look()}><Icon name="retry" size={18} />Try again</button>
          {#if bridge.desktop && problem.link && problem.code !== "invalid"}
            {@const link = problem.link}
            <button class="btn go" onclick={() => app.attempt(() => bridge.desktop!.browse(link))}><Icon name="open" size={18} />{problem.code === "loginRequired" ? "Sign in to the site" : "Play it in a window"}</button>
          {/if}
          <button class="btn" onclick={() => look(true)}>Everything on this page</button>
        </div>
      {/if}
    </div>
  {:else if result?.kind === "media"}
    {@const m = result}
    <article class="card media rise">
      <Thumb src={m.thumbnail} icon={m.hasVideo ? "media" : "audio"} duration={m.live ? "Live" : clock(m.duration)} />
      <div class="about">
        <h2>{m.title}</h2>
        <p class="muted small">{[m.uploader, m.site].filter(Boolean).join(", ")}</p>
      </div>
      <div class="opts"><OptionsForm bind:options media={m} /></div>
    </article>
  {:else if result?.kind === "file"}
    <article class="card row rise file">
      <span class="badge" aria-hidden="true"><Icon name="file" size={22} />{#if extension(result.name)}<b>{extension(result.name)}</b>{/if}</span>
      <div class="grow"><h2 class="cut" title={result.name}>{result.name}</h2>
        <p class="small muted">{[fileKind(result.name, result.mime), bytes(result.size), result.resumable ? "can be paused" : "cannot be paused"].filter(Boolean).join(" · ")}</p>
        {#if result.safety}<SafetyNote safety={result.safety} before />{/if}
        <p class="small muted">It is checked again once it has arrived.</p></div>
    </article>
  {:else if result?.kind === "collection"}
    <article class="card stack rise">
      <div class="row wrap"><h2 class="grow">{result.title}</h2><span class="fig muted">{list.length} found</span>{#if canFollow}<button class="btn" aria-expanded={following} onclick={() => (following = !following)}><Icon name="follow" size={18} />Follow</button>{/if}</div>
      {#if following}
        <div class="followed rise">
          <label class="field"><span>Look for new ones</span><select bind:value={hours}><option value={1}>Every hour</option><option value={6}>Every 6 hours</option><option value={24}>Every day</option><option value={168}>Every week</option></select></label>
          <label class="field"><span>And get now</span><select bind:value={latest}><option value={0}>Nothing, only new ones</option><option value={1}>The latest one</option><option value={5}>The latest 5</option><option value={20}>The latest 20</option></select></label>
          <label class="field"><span>Only with these words</span><input type="text" placeholder="All" bind:value={only.with} /></label>
          <label class="field"><span>Not with these words</span><input type="text" placeholder="None" bind:value={only.without} /></label>
          <label class="field"><span>Length</span><select value="{only.min}-{only.max}" onchange={(e) => { const [a, b] = e.currentTarget.value.split("-").map(Number); only.min = a!; only.max = b!; }}><option value="0-0">Any</option><option value="2-0">Longer than 2 minutes</option><option value="10-0">Longer than 10 minutes</option><option value="0-10">Up to 10 minutes</option><option value="0-60">Up to an hour</option></select></label>
          <button class="btn go" onclick={follow}>Follow with the format below</button>
        </div>
      {/if}
      {#if skipped.length}<details class="small"><summary>{skipped.length} could not be read</summary><ul>{#each skipped as s (s)}<li class="muted" style="overflow-wrap:anywhere">{s}</li>{/each}</ul></details>{/if}
      {#if needsOptions}<OptionsForm bind:options simple group />{/if}
      <div class="pickers">
        <label class="check all"><input type="checkbox" checked={allShown} onchange={(e) => setAll(e.currentTarget.checked)} /><span>{kinds === "all" ? "All" : `All ${kindNames[kinds].toLowerCase()}`}</span></label>
        {#if list.length > 4}
          <label class="field range"><span class="sr">Which ones, for example 1-10, 15, 20-</span><input type="text" inputmode="text" placeholder="1-10, 15, 20-" aria-invalid={rangeBad} value={range} oninput={(e) => useRange(e.currentTarget.value)} /></label>
        {/if}
        {#if list.length > 8}<label class="field find"><span class="sr">Find in this list</span><input type="text" placeholder="Find in this list" bind:value={find} /></label>{/if}
        {#if present.length > 1}
          <select class="mini" aria-label="Show" bind:value={kinds}><option value="all">Everything</option>{#each present as k (k)}<option value={k}>{kindNames[k]}</option>{/each}</select>
        {/if}
        <div class="chips">
          <button type="button" class="chip" aria-pressed={backwards} onclick={() => (backwards = !backwards)}>Last first</button>
          {#if list.length > 4}<button type="button" class="chip" onclick={() => choose((x) => !chosen[x.i])}>Invert</button>{/if}
          {#if list.length > 10}<button type="button" class="chip" onclick={() => choose((_, i) => i < 10)}>First 10</button>{/if}
          {#if savedHere}<button type="button" class="chip" onclick={() => choose((x) => !!chosen[x.i] && !already.has(x.e.url))}>Without the {savedHere} saved</button>{/if}
          {#if list.some((x) => (x.e.duration ?? 99) < 62)}<button type="button" class="chip" onclick={() => choose((x) => !!chosen[x.i] && (x.e.duration ?? 99) >= 62)}>Without shorts</button>{/if}
        </div>
      </div>
      {#if needsOptions && picked.length > 1 && !app.info?.hosted}
        <div class="after">
          <label class="check"><input type="checkbox" bind:checked={join} /><span>Put them into one file afterwards</span><small>A chapter for each. The single files stay.</small></label>
          <label class="check"><input type="checkbox" bind:checked={m3u} /><span>Add a playlist file</span><small>Players open it and play everything in order.</small></label>
        </div>
      {/if}
      <ul class="entries">
        {#if !shown.length}<li class="muted" style="padding-block: 16px">Nothing matches.</li>{/if}
        {#each shown as { e, i } (i)}
          <li>
            <label>
              <input type="checkbox" bind:checked={chosen[i]} />
              <span class="pic"><Thumb src={e.thumbnail} icon={icons[e.kind]} duration={clock(e.duration)} /></span>
              <span class="grow"><span class="name">{e.title}{#if already.has(e.url)} <span class="tag on">Saved</span>{/if}</span>{#if e.uploader}<span class="small muted cut">{e.uploader}</span>{/if}</span>
            </label>
            {#if e.kind === "media" && chosen[i]}
              <select class="mini" aria-label="Format of {e.title}" bind:value={special[i]}><option value={undefined}>As above</option>{#each specials as x (x.id)}<option value={x.id}>{x.name}</option>{/each}</select>
            {/if}
          </li>
        {/each}
      </ul>
    </article>
  {:else if app.setup.active && !app.info?.hosted}
    <div class="card stack rise">
      <h2>Getting ready</h2>
      <p class="muted">Setting up for the first time. You can paste a link already, it starts when everything is here.</p>
      <label class="row">{app.setup.name ? toolName(app.setup.name) : ""}<progress class="grow" max="100" value={app.setup.percent || undefined}></progress><span class="fig">{app.setup.percent}%</span></label>
    </div>
  {:else if app.missing.length && !app.info?.hosted}
    <div class="card stack rise">
      <h2>Some parts of the app are missing</h2>
      <p class="muted">{app.setup.error ? `${app.setup.error}. Trying again every half a minute, or start it here.` : "They come straight from their makers and are checked before use."}</p>
      <Tools only={app.missing} />
    </div>
  {:else}
    {#if !input}
      <Shelf />
      {#if !app.info?.hosted && app.resting && app.line.length}<p class="card row small"><Icon name="moon" /><span class="grow">{app.line.length} waiting for the hours you chose.</span><a class="btn plain" href="#/queue">Show</a></p>{/if}
      <div class="starters">
        <div class="row"><h3 class="grow">Already have a file?</h3><a class="btn plain" href="#/convert">All tools</a></div>
        <ul>
          {#each starters as t (t.id)}
            <li><button onclick={() => { app.tool = t.id; app.go("convert"); }}><Icon name={t.icon} size={22} /><strong>{t.name}</strong><span class="small muted">{t.note}</span></button></li>
          {/each}
        </ul>
      </div>
    {/if}

  {/if}

  {#if result && result.kind !== "file" && played?.media.length && !(result.kind === "collection" && result.entries[0]?.referer)}
    <p class="small again">Not what you wanted? <button class="btn plain" onclick={usePlayed}>Use what the page was playing</button></p>
  {/if}
  {#if before}
    <p class="small rise again"><Icon name="check" size={18} /> You saved this on {new Date((before.finishedAt ?? before.createdAt) * 1000).toLocaleDateString([], { dateStyle: "medium" })}{before.files[0]?.about ? ` as ${before.files[0].about}` : ""}. Downloading again makes another copy.</p>
  {/if}
  {#if result}
    <div class="dock">
    <When bind:this={when} bind:open={later} many={result.kind === "collection" && picked.length > 1} />
    <div class="finish">
      <button class="btn plain" aria-expanded={later} onclick={() => (later = !later)}><Icon name="clock" size={18} /><span class="first">{when?.label() || "Start now"}</span></button>
      <span class="grow fig">{result.kind === "collection" && length ? clock(length) : ""}</span>
      <button class="btn plain cancel" aria-label="Cancel" onclick={() => show(null)}><Icon name="close" /><span>Cancel</span></button>
      <button class="btn go" disabled={result.kind === "collection" && !picked.length} onclick={download}>
        <Icon name="down" size={18} />{result.kind === "collection" ? `Download ${picked.length || ""}`.trim() : when?.label() ? "Schedule" : "Download"}
      </button>
    </div>
    </div>
  {/if}
</section>

<style>
  .file { align-items: center; gap: 16px; }
  .badge { position: relative; display: grid; place-items: center; inline-size: 56px; block-size: 64px; flex: none; border-radius: var(--r-s); background: var(--tint); color: var(--stored); }
  .badge b { position: absolute; inset-block-end: 6px; font-size: 10px; letter-spacing: 0.06em; text-transform: uppercase; }
  .badge:has(b) :global(svg) { margin-block-end: 14px; }
  .get { display: grid; grid-template-columns: minmax(0, 1fr); gap: 14px; align-content: start; }
  .hello { display: grid; gap: 6px; justify-items: center; text-align: center; padding-block: clamp(4px, 4vh, 44px) 10px; }
  .strands { margin-block: 0 -15px; }
  .home .under { justify-content: center; }
  .home .under p { display: none; }
  .intake { display: flex; align-items: flex-end; gap: 8px; padding: 8px; background: var(--surface); border-radius: 18px; border: 1.5px solid var(--edge); box-shadow: var(--lift); transition: border-color 160ms, box-shadow 160ms; }
  .intake:focus-within { border-color: var(--stored); box-shadow: 0 0 0 4px var(--tint); }
  .intake textarea { flex: 1; min-inline-size: 0; border: 0; background: none; resize: none; field-sizing: content; max-block-size: 220px; padding: 10px 14px; font-size: 1.125rem; line-height: 1.5; min-block-size: 48px; outline: none; overflow-wrap: anywhere; }
  .intake .btn { min-block-size: 48px; padding-inline: 20px; border-radius: 12px; }
  .under { min-block-size: 44px; gap: 8px; }
  .mini { inline-size: auto; min-block-size: 44px; }
  h2 { font-size: 1.1875rem; overflow-wrap: anywhere; }
  h2.display { font-size: clamp(1.75rem, 1.3rem + 2.2vw, 2.75rem); font-weight: 720; font-stretch: 114%; letter-spacing: -0.035em; }
  h3 { font-size: 1rem; }
  .media { display: grid; gap: 16px 20px; grid-template-columns: minmax(0, 1fr); }
  .about { display: grid; gap: 6px; align-content: center; }
  .again { display: flex; align-items: center; gap: 8px; padding-inline: 8px; }
  .again :global(svg) { flex: none; }
  .pickers { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 10px; border-block-end: 1px solid var(--line); padding-block-end: 12px; }
  .all { padding-block: 0; min-block-size: 44px; align-items: center; margin-inline-end: 6px; }
  .all input { margin: 0; }
  .range { flex: 0 1 160px; }
  .find { flex: 1 1 160px; max-inline-size: 260px; }
  .after { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 240px), 1fr)); column-gap: 20px; }
  .entries { margin-block-start: -8px; }
  .entries li { display: flex; align-items: center; gap: 8px; content-visibility: auto; contain-intrinsic-size: auto 78px; }
  .entries label { flex: 1; min-inline-size: 0; display: flex; align-items: center; gap: 12px; padding-block: 8px; }
  .entries input { inline-size: 20px; block-size: 20px; flex: none; accent-color: var(--stored); margin: 0 2px; }
  .entries select { font-size: 0.875rem; }
  .pic { inline-size: 104px; flex: none; }
  .name { display: -webkit-box; -webkit-box-orient: vertical; line-clamp: 2; -webkit-line-clamp: 2; overflow: hidden; line-height: 1.35; font-weight: 550; overflow-wrap: anywhere; }
  .entries .cut { display: block; }
  .dock { position: sticky; inset-block-end: 12px; display: grid; grid-template-columns: minmax(0, 1fr); gap: 8px; z-index: 2; }
  .dock :global(.when) { box-shadow: var(--float); border-radius: 18px; background: var(--raised); }
  .finish { display: flex; align-items: center; gap: 8px; padding: 8px; background: var(--raised); border: 1px solid var(--line); border-radius: 18px; box-shadow: var(--float); }
  .finish .btn { min-block-size: 48px; }
  .finish .go { padding-inline: 22px; }
  .first::first-letter { text-transform: uppercase; }
  .first { display: inline-block; overflow: hidden; text-overflow: ellipsis; }
  .finish > .btn:first-child { min-inline-size: 0; flex: 0 1 auto; }
  .cancel :global(svg) { display: none; }
  progress { accent-color: var(--stored); min-inline-size: 120px; }
  .followed { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 170px), 1fr)); gap: 12px; align-items: end; padding: 16px; background: var(--sunken); border-radius: var(--r-s); }
  .starters { display: grid; gap: 6px; padding-block-start: 10px; }
  .starters ul { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(100%, 158px), 1fr)); gap: 10px; }
  .starters li button { inline-size: 100%; block-size: 100%; display: grid; gap: 2px; justify-items: start; align-content: start; text-align: start; padding: 14px; border: 1px solid var(--line); border-radius: var(--r); background: var(--surface); box-shadow: var(--lift); line-height: 1.35; transition: border-color 160ms, transform 140ms var(--out); }
  .starters li button :global(svg) { color: var(--stored); margin-block-end: 6px; }
  .starters li button:active { transform: scale(0.98); }
  @media (hover: hover) { .starters li button:hover { border-color: var(--edge); } }
  .ghost { display: grid; gap: 12px; }
  .ghost div { block-size: 18px; border-radius: 6px; background: var(--sunken); }
  .ghost div:first-child { block-size: 150px; }
  .ghost div:last-child { inline-size: 60%; }
  @media (prefers-reduced-motion: no-preference) {
    .ghost div { animation: breathe 1.2s ease-in-out infinite alternate; }
    @keyframes breathe { to { opacity: 0.5; } }
  }
  @media (min-width: 620px) {
    .media { grid-template-columns: 220px minmax(0, 1fr); }
    .opts { grid-column: 1 / -1; }
  }
  @media (max-width: 520px) {
    .intake { flex-direction: column; align-items: stretch; }
    .pic { inline-size: 76px; }
    .finish > .grow { display: none; }
    .finish > .btn:first-child { flex: 1 1 auto; }
    .finish .btn { padding-inline: 12px; }
    .entries li { flex-wrap: wrap; }
    .entries select { margin-inline-start: 34px; }
    .cancel span { display: none; }
    .cancel :global(svg) { display: block; }
    .starters ul { grid-template-columns: 1fr 1fr; }
  }
  @media (max-width: 860px) { .dock { inset-block-end: calc(76px + env(safe-area-inset-bottom)); } }
</style>
