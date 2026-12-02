<script lang="ts">
  import { bridge } from "./bridge";
  import { bytes, fileKind, left, localDateTime, nextAt, whenText } from "./format";
  import Icon, { type IconName } from "./Icon.svelte";
  import Thumb from "./Thumb.svelte";
  import PieceStrip from "./PieceStrip.svelte";
  import SafetyNote from "./SafetyNote.svelte";
  import { advice, app, blankOptions, stateLabel } from "./state.svelte";
  import type { Job, Move } from "./types";

  let { job, onremove, first = true, last = true }: { job: Job; onremove: (j: Job) => void; first?: boolean; last?: boolean } = $props();

  const p = $derived(job.progress);
  const percent = $derived(p.total ? Math.min(100, Math.floor((p.downloaded / p.total) * 100)) : null);
  const size = $derived(job.files.reduce((s, f) => s + f.size, 0));
  const details = $derived.by(() => {
    switch (job.state) {
      case "running":
        return [p.step ?? (p.total ? `${bytes(p.downloaded)} of ${bytes(p.total)}` : p.downloaded ? bytes(p.downloaded) : "Starting"), p.speed ? `${bytes(Math.round(p.speed))}/s` : "", left(p.eta)];
      case "processing":
        return [p.step ?? "Converting", p.eta ? left(p.eta) : ""];
      case "paused":
        return ["Paused", p.total && p.pieces ? `${bytes(p.downloaded)} of ${bytes(p.total)}` : ""];
      case "scheduled":
        return [job.startAt ? `${job.attempt ? "Trying again" : "Starts"} ${whenText(job.startAt, app.now)}` : "Scheduled"];
      case "done":
        return [bytes(size), job.files.length > 1 ? `${job.files.length} files` : (job.files[0]?.about ?? (job.files[0] && job.options.output.type === "file" ? fileKind(job.files[0].name) : job.files[0]?.name.split(".").pop()?.toUpperCase()) ?? "")];
      case "queued":
        return [app.resting && !job.urgent && !job.input ? "Waiting for its hours" : "Waiting"];
      default:
        return [stateLabel[job.state]];
    }
  });
  const icon = $derived<IconName>(job.input ? "convert" : job.options.output.type === "audio" ? "audio" : job.options.output.type === "file" ? "file" : job.options.output.type === "gif" || job.options.output.type === "image" ? "image" : job.options.output.type === "text" ? "text" : job.options.output.type === "compress" ? "squeeze" : "media");
  const viaYtDlp = $derived(job.options.output.type !== "file" && !job.input);
  const hint = $derived(job.error && (viaYtDlp || job.error.code !== "unknown") ? advice(job.error.code, !!app.info?.hosted) : "");
  const output = $derived(job.options.output);
  /** Saved with its original codec, which this device may not be able to play. */
  const fixable = $derived(!!bridge.desktop && job.state === "done" && output.type === "video" && !output.compatible && !!job.files[0]?.path);
  const makePlayable = () =>
    app.add([{ url: "", input: job.files[0]!.path!, title: `${job.title} (plays everywhere)`, options: { ...blankOptions(), filename: `${job.files[0]!.name.replace(/\.[^.]+$/, "")} (plays everywhere)` } }]);
  const playable = $derived(job.state === "done" && !bridge.desktop && !!bridge.fileUrl && /\.(mp4|m4v|webm|mov|mp3|m4a|aac|opus|ogg|flac|wav)$/i.test(job.files[0]?.name ?? ""));
  let menu = $state(false);
  let playing = $state(false);
  let when = $state("");
  const waits = $derived(job.state === "queued" || job.state === "scheduled" || job.state === "paused");
  const move = (to: Move) => app.attempt(() => bridge.reorder(job.id, to));
  async function plan(seconds: number) {
    await app.attempt(() => bridge.reschedule(job.id, seconds));
    menu = false;
  }

  async function copy() {
    try {
      await navigator.clipboard.writeText(job.url);
      app.say("Link copied");
    } catch {
      app.say("The link could not be copied", true);
    }
    menu = false;
  }
  // Handing a file to another app needs the whole file first, and a second tap
  // when that takes longer than the browser remembers the first one.
  let ready = $state<File | null>(null);
  let fetching = $state(false);
  const sharable = $derived(!bridge.desktop && job.state === "done" && job.files.length === 1 && (job.files[0]?.size ?? 0) < 300e6 && typeof navigator.canShare === "function");
  async function share() {
    if (!ready) {
      fetching = true;
      const f = job.files[0]!;
      ready = (await app.attempt(async () => {
        const blob = await (await fetch(bridge.fileUrl!(job.id, 0))).blob();
        return new File([blob], f.name, { type: blob.type });
      })) ?? null;
      fetching = false;
    }
    if (!ready) return;
    if (!navigator.canShare({ files: [ready] })) return app.say("This browser cannot share that kind of file", true);
    try {
      await navigator.share({ files: [ready] });
    } catch (e) {
      if ((e as Error).name === "NotAllowedError") app.say("Ready. Press Share once more.");
    }
  }
  const working = $derived(job.state === "running" || job.state === "processing");
</script>

<li class="job">
  <div class="head">
    {#if job.state === "done" && (job.thumbnail || playable)}
      {#if playable}
        <button class="pic" aria-label="{playing ? 'Close' : 'Play'} {job.title}" aria-expanded={playing} onclick={() => (playing = !playing)}><Thumb src={job.thumbnail} {icon} /><span class="play"><Icon name={playing ? "close" : "play"} size={18} /></span></button>
      {:else}
        <span class="pic"><Thumb src={job.thumbnail} {icon} /></span>
      {/if}
    {:else}
      <span class="kind"><Icon name={icon} size={18} /></span>
    {/if}
    <div class="grow">
      <p class="title" title={job.title}>{job.title}</p>
      <p class="fig muted info">
        <span>{job.site}</span>{#each details.filter(Boolean) as d, i (i)}<span>{d}</span>{/each}
      </p>
    </div>
    {#if percent !== null && job.state !== "done" && job.state !== "failed"}<span class="fig pct">{percent}%</span>{/if}
    <div class="row acts">
      {#if job.state === "done" && job.files.length}
        {#if bridge.desktop}
          <button class="btn plain icon" title="Open" aria-label="Open {job.title}" onclick={() => app.attempt(() => bridge.desktop!.open(job.id, 0))}><Icon name="open" /></button>
          <button class="btn plain icon" title="Show in folder" aria-label="Show {job.title} in its folder" onclick={() => app.attempt(() => bridge.desktop!.reveal(job.id, 0))}><Icon name="folder" /></button>
        {:else if job.files.length === 1 && bridge.fileUrl}
          {#if sharable}<button class="btn plain icon" title="Share" aria-label="Share {job.title}" disabled={fetching} onclick={share}><Icon name="share" /></button>{/if}
          <a class="btn plain icon" title="Save to this device" aria-label="Save {job.title} to this device" href={bridge.fileUrl(job.id, 0)} download><Icon name="down" /></a>
        {/if}
      {:else if working || job.state === "queued"}
        {#if job.state === "queued" && (app.resting && !job.urgent)}<button class="btn plain icon" title="Start now" aria-label="Start {job.title} now" onclick={() => app.attempt(() => bridge.resume(job.id))}><Icon name="play" /></button>{/if}
        {#if p.live && job.state === "running"}<button class="btn" onclick={() => app.attempt(() => bridge.stop(job.id))}>Stop and save</button>{/if}
        <button class="btn plain icon" title="Pause" aria-label="Pause {job.title}" onclick={() => app.attempt(() => bridge.pause(job.id))}><Icon name="pause" /></button>
      {:else if job.state === "failed"}
        <button class="btn plain icon" title="Retry" aria-label="Retry {job.title}" onclick={() => app.attempt(() => bridge.resume(job.id))}><Icon name="retry" /></button>
      {:else}
        <button class="btn plain icon" title={job.state === "scheduled" ? "Start now" : "Continue"} aria-label="{job.state === 'scheduled' ? 'Start' : 'Continue'} {job.title}" onclick={() => app.attempt(() => bridge.resume(job.id))}><Icon name="play" /></button>
      {/if}
      {#if job.url || waits}<button class="btn plain icon" title="More" aria-label="More for {job.title}" aria-expanded={menu} onclick={() => (menu = !menu)}><Icon name="more" /></button>{/if}
      <button class="btn plain icon" title="Remove" aria-label="Remove {job.title}" onclick={() => onremove(job)}><Icon name="close" /></button>
    </div>
  </div>
  {#if job.state !== "done" && job.state !== "failed" && job.state !== "scheduled"}<PieceStrip {job} />{/if}
  {#if menu}
    <div class="menu rise">
      {#if job.state === "queued" && !(first && last)}
        <div class="chips">
          <button class="chip" disabled={first} onclick={() => move("first")}>Next one</button>
          <button class="chip" disabled={first} onclick={() => move("up")}><Icon name="up" size={16} />Earlier</button>
          <button class="chip" disabled={last} onclick={() => move("down")}><span class="flip"><Icon name="up" size={16} /></span>Later</button>
          <button class="chip" disabled={last} onclick={() => move("last")}>Last one</button>
        </div>
      {/if}
      {#if waits}
        <div class="chips">
          <button class="chip" onclick={() => plan(Math.floor(Date.now() / 1000) + 3600)}><Icon name="clock" size={16} />In an hour</button>
          <button class="chip" onclick={() => plan(nextAt(app.settings?.hours.on ? app.settings.hours.from : 60))}><Icon name="moon" size={16} />Tonight</button>
          <input type="datetime-local" aria-label="Start at" bind:value={when} min={localDateTime(new Date())} onchange={() => when && plan(Math.floor(new Date(when).getTime() / 1000))} />
        </div>
      {/if}
      {#if job.url}<div class="row wrap">
      {#if job.options.output.type !== "file"}<button class="btn" onclick={() => app.lookUp(job.url)}><Icon name="convert" size={18} />Save in another format</button>{/if}
      <button class="btn" onclick={copy}><Icon name="link" size={18} />Copy link</button>
      <a class="btn" href={job.url} target="_blank" rel="noopener noreferrer"><Icon name="open" size={18} />Open page</a>
      </div>{/if}
    </div>
  {/if}
  {#if playing && playable}
    {#if /\.(mp4|m4v|webm|mov)$/i.test(job.files[0]!.name)}
      <!-- svelte-ignore a11y_media_has_caption -->
      <video class="rise" src={bridge.fileUrl!(job.id, 0)} controls autoplay playsinline></video>
    {:else}
      <audio src={bridge.fileUrl!(job.id, 0)} controls autoplay></audio>
    {/if}
  {/if}
  {#if job.note && job.state === "done"}<p class="small muted">{job.note}</p>{/if}
  {#if job.safety && (job.state === "done" || job.error?.code === "dangerous")}<SafetyNote safety={job.safety} />{/if}
  {#if job.state === "failed" && job.error?.code === "dangerous"}
    <button class="btn" style="justify-self: start" onclick={() => app.attempt(() => bridge.keep(job.id))}>Save anyway</button>
  {/if}
  {#if fixable}<p class="small muted">Won’t open? <button class="link" onclick={makePlayable}>Make a copy that plays everywhere</button></p>{/if}
  {#if job.error && job.state !== "done"}
    <p class="small err"><strong>{job.error.message}</strong>{#if hint}{" "}<span class="muted">{hint}</span>{/if}</p>
    {#if bridge.desktop && job.state === "failed" && job.url && viaYtDlp && job.error.code !== "drm" && job.error.code !== "diskFull"}
      <button class="btn" style="justify-self: start" onclick={() => app.attempt(() => bridge.desktop!.browse(job.url))}><Icon name="open" size={18} />{job.error.code === "loginRequired" ? "Sign in to the site" : "Play it in a window"}</button>
    {/if}
  {/if}
  {#if job.state === "done" && job.files.length > 1 && bridge.fileUrl}
    <ul class="files small">
      {#each job.files as f, i (f.name)}<li><a class="cut" href={bridge.fileUrl(job.id, i)} download>{f.name}</a><span class="fig muted" style="white-space: nowrap">{bytes(f.size)}</span></li>{/each}
    </ul>
  {/if}
</li>

<style>
  .job { display: grid; grid-template-columns: minmax(0, 1fr); gap: 8px; padding-block: 10px 14px; content-visibility: auto; contain-intrinsic-size: auto 84px; }
  .job:not(:last-child) { border-block-end: 1px solid var(--line); }
  .menu { display: grid; gap: 10px; padding-block: 4px 6px; }
  .menu input { inline-size: auto; min-block-size: 36px; padding-block: 2px; font-size: 0.875rem; }
  .chip:disabled { opacity: 0.45; cursor: default; }
  .flip { display: grid; rotate: 180deg; }
  .head { display: flex; align-items: center; gap: 10px; min-inline-size: 0; }
  .kind { color: var(--muted); display: grid; place-items: center; inline-size: 40px; block-size: 40px; border-radius: 11px; background: var(--sunken); flex: none; }
  .pic { position: relative; flex: none; inline-size: 84px; padding: 0; border: 0; background: none; border-radius: var(--r-s); }
  .play { position: absolute; inset: 0; margin: auto; inline-size: 32px; block-size: 32px; display: grid; place-items: center; border-radius: 50%; background: rgb(7 20 17 / 0.8); color: #fff; }
  video { inline-size: 100%; max-block-size: 60vh; border-radius: var(--r-s); background: #000; }
  audio { inline-size: 100%; }
  .title { font-weight: 600; line-height: 1.35; display: -webkit-box; -webkit-box-orient: vertical; line-clamp: 2; -webkit-line-clamp: 2; overflow: hidden; overflow-wrap: anywhere; }
  .info { display: flex; flex-wrap: wrap; column-gap: 14px; line-height: 1.6; }
  .pct { font-size: 0.875rem; font-weight: 600; }
  .acts { gap: 0; margin-inline-end: -10px; }
  .job { container-type: inline-size; }
  /* Four buttons beside it would leave no room for the title. */
  @container (max-width: 370px) {
    .head { flex-wrap: wrap; }
    .head > .grow { flex: 1 1 0; min-inline-size: 150px; }
    .acts { flex-basis: 100%; justify-content: flex-end; margin-block: -2px -6px; }
  }
  .err { overflow-wrap: anywhere; }
  .err strong { color: var(--danger); font-weight: 600; }
  .link { border: 0; background: none; padding: 4px 0; font-weight: 600; color: var(--ink); text-decoration: underline; text-underline-offset: 3px; }
  .files li { display: flex; justify-content: space-between; gap: 12px; padding-block: 4px; }
  .files a { color: inherit; flex: 1; }
</style>
