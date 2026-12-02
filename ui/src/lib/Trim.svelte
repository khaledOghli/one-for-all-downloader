<script lang="ts">
  import { clock, parseClock } from "./format";
  import Icon from "./Icon.svelte";
  import type { Chapter, Clip } from "./types";

  let { clips = $bindable(), duration = null, preview = null, chapters = [] }: { clips: Clip[]; duration?: number | null; preview?: string | null; chapters?: Chapter[] } = $props();

  const uid = $props.id();
  let video = $state<HTMLVideoElement>();
  let playable = $state(true);
  let wanted = $state(false);
  let at = $state(0);
  let paused = $state(true);
  let seeking = false;
  const end = $derived(duration ?? 0);
  const share = (n: number) => `${end ? Math.min(100, (n / end) * 100) : 0}%`;
  const isChapter = (c: Chapter) => clips.findIndex((x) => x.start === c.start && x.end === c.end);

  function seek(n: number) {
    at = n;
    if (video && playable) video.currentTime = n;
  }
  function setTime(text: string, set: (n: number) => void, input: HTMLInputElement) {
    const n = parseClock(text);
    input.setAttribute("aria-invalid", String(n === null));
    if (n !== null) set(n);
  }
  function add() {
    const start = end && at >= end ? 0 : at;
    clips.push({ start, end: Math.min(start + 30, end || start + 30), name: null });
  }
  function mark(c: Clip, side: "start" | "end") {
    c[side] = Math.round(at * 10) / 10;
    c.name = null;
    // A part that ends before it starts is never what was meant.
    if (c.end <= c.start) {
      if (side === "start") c.end = Math.min(c.start + 10, end || c.start + 10);
      else c.start = Math.max(0, c.end - 10);
    }
  }
  function toggle(c: Chapter, on: boolean) {
    const i = isChapter(c);
    if (on && i < 0) {
      clips.push({ start: c.start, end: c.end, name: c.title || null });
      clips.sort((a, b) => a.start - b.start);
    } else if (!on && i >= 0) clips.splice(i, 1);
  }
</script>

<fieldset class="field">
  <legend class="label">Keep only parts of it</legend>
  {#if end > 0 && preview && playable}
    {#if wanted}
      <!-- svelte-ignore a11y_media_has_caption -->
      <video bind:this={video} src={preview} preload="metadata" playsinline bind:paused ontimeupdate={() => { if (!seeking && video) at = video.currentTime; }} onerror={() => (playable = false)} onclick={() => (paused ? video?.play() : video?.pause())}></video>
    {:else}
      <button type="button" class="btn" style="justify-self: start" onclick={() => (wanted = true)}><Icon name="play" size={18} />Watch to find the moment</button>
    {/if}
  {/if}
  {#if wanted && !playable}<p class="small muted">This site does not let the video play here. Type the times instead.</p>{/if}
  {#if end > 0 && (wanted || clips.length)}
    <div class="seek">
      {#if wanted && playable}<button type="button" class="btn plain icon" aria-label={paused ? "Play" : "Pause"} onclick={() => (paused ? video?.play() : video?.pause())}><Icon name={paused ? "play" : "pause"} /></button>{/if}
      <div class="grow">
        <input id="{uid}-at" type="range" aria-label="Position" min="0" max={end} step="0.1" value={at} aria-valuetext={clock(at)} oninput={(e) => { seeking = true; seek(Number(e.currentTarget.value)); }} onchange={() => (seeking = false)} />
        <div class="kept" aria-hidden="true">{#each clips as c, i (i)}<i style:inset-inline-start={share(c.start)} style:inline-size={share(c.end - c.start)}></i>{/each}</div>
      </div>
      <span class="fig">{clock(at)} / {clock(end)}</span>
    </div>
  {/if}
  {#each clips as c, i (i)}
    <div class="part">
      <input type="text" inputmode="numeric" aria-label="Part {i + 1} starts at" value={clock(c.start)} onchange={(e) => setTime(e.currentTarget.value, (n) => (c.start = n), e.currentTarget)} />
      {#if end > 0}<button type="button" class="btn plain" onclick={() => mark(c, "start")}>Start here</button>{/if}
      <span class="muted">to</span>
      <input type="text" inputmode="numeric" aria-label="Part {i + 1} ends at" value={clock(c.end)} onchange={(e) => setTime(e.currentTarget.value, (n) => (c.end = n), e.currentTarget)} />
      {#if end > 0}<button type="button" class="btn plain" onclick={() => mark(c, "end")}>End here</button>{/if}
      <input class="name" type="text" aria-label="Name of part {i + 1}" placeholder="Name (optional)" value={c.name ?? ""} oninput={(e) => (c.name = e.currentTarget.value || null)} />
      <button type="button" class="btn plain icon" aria-label="Remove part {i + 1}" onclick={() => clips.splice(i, 1)}><Icon name="close" /></button>
    </div>
  {/each}
  <button type="button" class="btn" style="justify-self: start" onclick={add}><Icon name="plus" size={18} />Add a part</button>
  {#if chapters.length}
    <details>
      <summary>Choose from {chapters.length} chapters</summary>
      <div class="chapters">
        {#each chapters as c (c.start)}
          <label class="check"><input type="checkbox" checked={isChapter(c) >= 0} onchange={(e) => toggle(c, e.currentTarget.checked)} /><span class="cut">{c.title || "Untitled"}</span><small class="fig">{clock(c.start)} to {clock(c.end)}</small></label>
        {/each}
      </div>
    </details>
  {/if}
</fieldset>

<style>
  video { inline-size: 100%; max-block-size: 340px; background: #000; border-radius: var(--r-s); cursor: pointer; }
  .seek, .part { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .seek .grow { min-inline-size: 140px; }
  input[type="range"] { inline-size: 100%; block-size: 32px; margin: 0; padding: 0; min-block-size: 0; border: 0; background: none; accent-color: var(--stored); }
  .kept { position: relative; block-size: 6px; border-radius: 3px; background: var(--sunken); overflow: hidden; }
  .kept i { position: absolute; inset-block: 0; background: var(--stored); min-inline-size: 3px; }
  .part input { inline-size: 92px; flex: none; }
  .part .name { flex: 1 1 130px; }
  .part .btn:not(.icon) { padding-inline: 8px; }
  .chapters { max-block-size: 260px; overflow-y: auto; overscroll-behavior: contain; }
  summary { font-weight: 600; padding-block: 10px; border-radius: 4px; }
</style>
