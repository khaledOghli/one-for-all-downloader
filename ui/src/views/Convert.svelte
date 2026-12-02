<script lang="ts">
  import { ApiError, bridge } from "../lib/bridge";
  import { bytes, clock } from "../lib/format";
  import Icon from "../lib/Icon.svelte";
  import { groups, tasks, type Task } from "../lib/tasks";
  import OptionsForm from "../lib/OptionsForm.svelte";
  import { app, blankOptions } from "../lib/state.svelte";
  import type { LocalMedia, NewJob, Options } from "../lib/types";

  /** On the desktop a file has a path; elsewhere it is sent and has an id. */
  interface Item { key: number; name: string; size: number; path?: string; id?: string; info: LocalMedia | null; sent: number; stop?: AbortController }

  let files = $state<Item[]>([]);
  let options = $state<Options>(blankOptions());
  let over = $state(false);
  let join = $state(false);
  let picker = $state<HTMLInputElement>();
  let next = 0;
  let task = $state<Task | null>(null);
  let find = $state("");
  const found = $derived(tasks.filter((t) => `${t.name} ${t.note}`.toLowerCase().includes(find.trim().toLowerCase())));

  function choose(t: Task | null) {
    task = t;
    options = blankOptions();
    if (t) t.set(options);
    join = t?.join ?? false;
    // Sound files stay sound: a task for video and sound only names the change.
    if (t?.takes === "media" && soundOnly && options.output.type === "video") options.output = { type: "audio", format: "mp3", bitrate: null };
  }
  $effect(() => {
    const t = tasks.find((x) => x.id === app.tool);
    if (!t) return;
    app.tool = null;
    choose(t);
  });
  const base = (p: string) => p.split(/[\\/]/).pop() ?? p;
  const ready = $derived(files.filter((f) => f.info));
  const single = $derived(files.length === 1 ? files[0]!.info : null);
  const sending = $derived(files.some((f) => !f.info));
  const total = $derived(ready.reduce((s, f) => s + (f.info?.duration ?? 0), 0));
  const preview = $derived(files.length === 1 && single?.video && files[0]!.path ? bridge.desktop!.playable(files[0]!.path) : null);
  const soundOnly = $derived(ready.length > 0 && ready.every((f) => !f.info?.video));
  const pictures = $derived(ready.length > 0 && ready.every((f) => f.info?.still));
  const somePictures = $derived(ready.some((f) => f.info?.still));
  const together = $derived(files.length > 1 && (join || options.output.type === "pdf" || (somePictures && options.output.type === "video")));
  const what = $derived(task?.takes === "pictures" ? "pictures" : task?.takes === "sound" ? "sound files" : task?.takes === "video" ? "videos" : task?.takes === "any" ? "pictures and a song" : "files");
  const accepts = $derived(task?.takes === "pictures" ? "image/*" : task?.takes === "sound" ? "audio/*" : task?.takes === "video" ? "video/*,.mkv,.flv,.ts,.avi" : "video/*,audio/*,image/*,.mkv,.flv,.ts,.avi,.wma,.opus,.heic");

  async function add(paths: string[]) {
    for (const path of paths) {
      if (files.some((f) => f.path === path)) continue;
      const info = await app.attempt(() => bridge.desktop!.inspect(path));
      if (info) files.push({ key: next++, name: base(path), size: 0, path, info, sent: 1 });
    }
  }

  /** Two at a time: more would only make each of them slower. */
  async function send(list: File[]) {
    const waiting = list.map((file) => {
      files.push({ key: next++, name: file.name, size: file.size, info: null, sent: 0, stop: new AbortController() });
      return { file, key: next - 1 };
    });
    const one = async () => {
      for (let w = waiting.shift(); w; w = waiting.shift()) {
        const item = files.find((f) => f.key === w!.key);
        if (!item) continue;
        try {
          const u = await bridge.upload!(w.file, (p) => (item.sent = p), item.stop!.signal);
          item.id = u.id;
          item.info = u.media;
        } catch (e) {
          files = files.filter((f) => f.key !== item.key);
          if (e instanceof ApiError && e.code !== "canceled") app.say(`${w.file.name}: ${e.message}`, true);
        }
      }
    };
    await Promise.all([one(), one()]);
  }

  $effect(() => {
    if (task?.takes === "media" && soundOnly && options.output.type === "video") options.output = { type: "audio", format: "mp3", bitrate: null };
  });

  function remove(f: Item) {
    f.stop?.abort();
    if (f.id) void bridge.dropUpload?.(f.id).catch(() => {});
    files = files.filter((x) => x.key !== f.key);
  }
  function move(i: number, by: number) {
    const [f] = files.splice(i, 1);
    files.splice(i + by, 0, f!);
  }

  bridge.desktop?.onDrop((paths, hovering) => {
    over = hovering;
    if (!hovering && paths.length) {
      const list = paths.find((p) => /\.(txt|csv|md|urls)$/i.test(p));
      if (list) {
        app.go("get");
        void app.attempt(async () => (app.links = await bridge.desktop!.readLinks(list)));
        return;
      }
      app.go("convert");
      void add(paths);
    }
  });

  async function start() {
    const o = $state.snapshot(options) as Options;
    const list = $state.snapshot(files) as Item[];
    const job = (some: Item[], title: string, options: Options): NewJob => ({
      url: "",
      title,
      options,
      ...(some[0]!.path ? { input: some[0]!.path, more: some.slice(1).map((f) => f.path!) } : { uploads: some.map((f) => f.id!) }),
    });
    const stem = (n: string) => n.replace(/\.[^.]+$/, "");
    const jobs = together
      ? [job(list, options.output.type === "pdf" ? `${list.length} pages` : `${list.length} files in one`, { ...o, filename: o.filename || `${stem(list[0]!.name)}${options.output.type === "pdf" || somePictures ? "" : " (joined)"}` })]
      : list.map((f) => job([f], f.name, { ...o, filename: list.length > 1 || !o.filename ? stem(f.name) : o.filename }));
    if (await app.add(jobs)) {
      files = [];
      app.go("queue");
    }
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<section
  class="convert"
  class:over
  ondragover={(e) => { if (!bridge.desktop && e.dataTransfer?.types.includes("Files")) { e.preventDefault(); over = true; } }}
  ondragleave={() => (over = false)}
  ondrop={(e) => { over = false; if (!bridge.desktop && e.dataTransfer?.files.length) { e.preventDefault(); e.stopPropagation(); void send([...e.dataTransfer.files]); } }}
>
  {#if task}
    <div class="row head">
      <button class="btn plain icon" aria-label="All tools" title="All tools" onclick={() => choose(null)}><Icon name="left" /></button>
      <span class="badge"><Icon name={task.icon} size={22} /></span>
      <div class="grow"><h2>{task.name}</h2><p class="small muted">{task.note}</p></div>
    </div>
  {:else}
    <div class="hello"><h2 class="display">Convert and edit</h2><p class="lead">Choose what you want to do, or drop files in and choose afterwards. {app.info?.gpu === "none" ? "" : "Uses the graphics chip. "}Originals are never changed.</p></div>
  {/if}
  <button class="drop" class:slim={files.length > 0 || !task} onclick={async () => (bridge.desktop ? add(await bridge.desktop.pickMedia()) : picker?.click())}>
    <Icon name="plus" size={24} /><strong>{files.length ? "Add more" : `Choose ${what}`}</strong><span class="muted small hint">{bridge.desktop ? "or drop them anywhere in this window" : "or drop them here"}</span>
  </button>
  {#if !bridge.desktop}<input class="sr" type="file" accept={accepts} multiple tabindex="-1" aria-hidden="true" bind:this={picker} onchange={(e) => { const f = [...(e.currentTarget.files ?? [])]; e.currentTarget.value = ""; void send(f); }} />{/if}

  {#if !task && !files.length}
    <label class="field search"><span class="sr">Find a tool</span><input type="text" placeholder="Find a tool: MP3, GIF, silence, PDF" bind:value={find} /></label>
    {#each groups as g (g)}
      {@const list = found.filter((t) => t.group === g)}
      {#if list.length}
        <h3>{g}</h3>
        <ul class="gallery">
          {#each list as t (t.id)}<li><button onclick={() => choose(t)}><span class="badge"><Icon name={t.icon} size={20} /></span><span class="grow"><strong>{t.name}</strong><span class="small muted">{t.note}</span></span></button></li>{/each}
        </ul>
      {/if}
    {/each}
    {#if !found.length}<p class="muted">No tool is called that.</p>{/if}
  {/if}

  {#if files.length}
    {#if files.length > 1 && !somePictures && options.output.type !== "pdf"}
      <fieldset class="seg">
        <legend class="sr">What to do with them</legend>
        <label><input type="radio" name="join" checked={!join} onchange={() => (join = false)} /><span>Each on its own</span></label>
        <label><input type="radio" name="join" checked={join} onchange={() => (join = true)} /><span>Join into one</span></label>
      </fieldset>
    {/if}
    <ul class="card">
      {#each files as f, i (f.key)}
        <li>
          <div class="row">
            <Icon name={f.info?.still ? "image" : f.info?.video ? "media" : "audio"} />
            <div class="grow"><p class="cut">{together ? `${i + 1}. ` : ""}{f.name}</p>
              <p class="fig muted">{f.info ? [f.info.still ? "" : clock(f.info.duration), f.info.video && `${f.info.width}×${f.info.height} ${f.info.video}`, f.info.audio].filter(Boolean).join(" / ") : f.sent < 1 ? `Sending, ${Math.round(f.sent * 100)} % of ${bytes(f.size)}` : "Checking…"}</p></div>
            {#if together}
              <button class="btn plain icon" aria-label="Move {f.name} up" disabled={i === 0} onclick={() => move(i, -1)}><Icon name="up" /></button>
              <button class="btn plain icon" aria-label="Move {f.name} down" disabled={i === files.length - 1} onclick={() => move(i, 1)}><span class="down"><Icon name="up" /></span></button>
            {/if}
            <button class="btn plain icon" aria-label="Remove {f.name}" onclick={() => remove(f)}><Icon name="close" /></button>
          </div>
          {#if !f.info}<progress max="1" value={f.sent < 1 ? f.sent : undefined} aria-label="Sending {f.name}"></progress>{/if}
        </li>
      {/each}
    </ul>
  {/if}
  {#if files.length || task}
    <div class="card stack">
      <OptionsForm bind:options local pictures={pictures || task?.takes === "pictures"} editing={!!task} media={pictures ? null : single && !single.still ? { duration: single.duration, qualities: [], subtitles: [], chapters: [], hasVideo: !!single.video, audioLanguages: [], preview } : soundOnly ? { duration: null, qualities: [], subtitles: [], chapters: [], hasVideo: false, audioLanguages: [], preview: null } : null} />
      <div class="row wrap" style="justify-content: space-between">
        <span class="small muted">{together && total ? `${clock(total)} together. ` : ""}Originals are never changed.</span>
        <button class="btn go" disabled={sending || !files.length} onclick={start}><Icon name={task?.icon ?? "convert"} size={18} />{sending ? "Sending…" : task ? task.name : together ? "Put together" : `Convert${files.length > 1 ? ` ${files.length} files` : ""}`}</button>
      </div>
    </div>
  {/if}
</section>

<style>
  .convert { display: grid; grid-template-columns: minmax(0, 1fr); gap: 14px; align-content: start; }
  .hello { display: grid; gap: 4px; }
  .head { gap: 12px; }
  h2:not(.display) { font-size: 1.25rem; }
  h3 { font-size: 0.9375rem; padding-block-start: 8px; }
  .badge { display: grid; place-items: center; inline-size: 42px; block-size: 42px; border-radius: 12px; background: var(--tint); color: var(--stored); flex: none; }
  .gallery { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(100%, 246px), 1fr)); gap: 10px; }
  .gallery button { inline-size: 100%; block-size: 100%; min-block-size: 68px; display: flex; align-items: center; gap: 13px; text-align: start; padding: 12px 14px; border: 1px solid var(--line); border-radius: var(--r); background: var(--surface); box-shadow: var(--lift); line-height: 1.35; transition: border-color 160ms, transform 140ms var(--out); }
  .gallery .grow { display: grid; }
  .gallery button:active { transform: scale(0.985); }
  @media (hover: hover) { .gallery button:hover { border-color: var(--edge); } }
  .drop { display: grid; justify-items: center; gap: 4px; padding: 44px 16px; border: 1.5px dashed var(--edge); border-radius: var(--r); background: none; transition: background-color 160ms, border-color 160ms; }
  .drop.slim { display: flex; flex-wrap: wrap; align-items: center; justify-content: center; gap: 4px 10px; padding: 16px; }
  .drop :global(svg) { color: var(--stored); }
  .over .drop { background: var(--tint); border-color: var(--stored); }
  @media (hover: hover) { .drop:hover { border-color: var(--stored); } }
  @media (hover: none) { .hint { display: none; } }
  li { padding-block: 6px; }
  .gallery li { padding: 0; }
  .card > li:not(:last-child) { border-block-end: 1px solid var(--line); }
  ul.card { padding-block: 8px; }
  .row { gap: 8px; }
  progress { inline-size: 100%; accent-color: var(--stored); }
  .down { display: grid; rotate: 180deg; }
</style>
