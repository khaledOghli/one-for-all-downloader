<script lang="ts">
  import { bridge } from "../lib/bridge";
  import { bytes, csv } from "../lib/format";
  import JobRow from "../lib/JobRow.svelte";
  import RemoveDialog from "../lib/RemoveDialog.svelte";
  import { whenText } from "../lib/format";
  import Icon from "../lib/Icon.svelte";
  import { app, stateLabel } from "../lib/state.svelte";
  import type { Job, WhenDone } from "../lib/types";

  let { compact = false }: { compact?: boolean } = $props();
  let remover = $state<RemoveDialog>();
  let query = $state("");
  let sort = $state("new");
  let filter = $state("all");

  const size = (j: Job) => j.files.reduce((s, f) => s + f.size, 0);
  const order: Record<string, (a: Job, b: Job) => number> = {
    new: () => 0,
    old: (a, b) => a.createdAt - b.createdAt || a.id.localeCompare(b.id),
    name: (a, b) => a.title.localeCompare(b.title),
    big: (a, b) => size(b) - size(a),
  };
  const matches = $derived(
    app.list.filter((j) => {
      if (!compact && query && !`${j.title} ${j.site}`.toLowerCase().includes(query.toLowerCase())) return false;
      if (compact || filter === "all") return true;
      return filter === "done" ? j.state === "done" : filter === "failed" ? j.state === "failed" : j.state !== "done" && j.state !== "failed";
    }),
  );
  const sorted = $derived(compact || sort === "new" ? matches : matches.toSorted(order[sort]));
  const working = $derived(sorted.filter((j) => j.state === "running" || j.state === "processing"));
  const line = $derived(app.line.filter((j) => sorted.includes(j)));
  const planned = $derived(app.planned.filter((j) => sorted.includes(j)));
  const stuck = $derived(sorted.filter((j) => j.state === "paused" || j.state === "failed"));
  const sections = $derived(
    [
      { name: "Running", jobs: working, note: "" },
      { name: "Up next", jobs: line, note: app.resting && line.some((j) => !j.urgent) ? "Waiting for the hours you chose" : "" },
      { name: "Planned", jobs: planned, note: planned[0] ? `Next ${whenText(planned[0].startAt ?? 0, app.now)}` : "" },
      { name: "Stopped", jobs: stuck, note: "" },
    ].filter((s) => s.jobs.length),
  );
  let pages = $state(1);
  const SHOWN = 100;
  const done = $derived(sorted.filter((j) => j.state === "done"));
  const busy = $derived(app.list.filter((j) => j.state === "running" || j.state === "processing" || j.state === "queued"));
  const waiting = $derived(app.list.filter((j) => j.state === "paused"));
  const failed = $derived(app.list.filter((j) => j.state === "failed"));

  const each = (jobs: Job[], act: (id: string) => Promise<void>) => app.attempt(async () => void (await Promise.all(jobs.map((j) => act(j.id)))));

  function save() {
    const rows = sorted.map((j) => [j.title, j.site, j.url, stateLabel[j.state], size(j), new Date(j.createdAt * 1000).toISOString(), j.files.map((f) => f.path ?? f.name).join("; ")]);
    const blob = new Blob([csv([["Title", "Site", "Link", "State", "Bytes", "Added", "Files"], ...rows])], { type: "text/csv" });
    const a = document.createElement("a");
    a.href = URL.createObjectURL(blob);
    a.download = "downloads.csv";
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 1000);
  }
</script>

<section class="queue" class:compact aria-label="Queue">
  <div class="row wrap top">
    <h2 class:display={!compact} class="grow">Queue</h2>
    {#if app.active.length}<span class="fig muted" aria-live="off">{app.active.length} running{app.speed ? `, ${bytes(Math.round(app.speed))}/s` : ""}</span>{/if}
    {#if busy.length > 1}<button class="btn plain" onclick={() => each(busy, bridge.pause)}><Icon name="pause" size={18} />Pause all</button>{/if}
    {#if waiting.length > 1}<button class="btn plain" onclick={() => each(waiting, bridge.resume)}><Icon name="play" size={18} />Continue all</button>{/if}
    {#if failed.length > 1 && !compact}<button class="btn plain" onclick={() => each(failed, bridge.resume)}><Icon name="retry" size={18} />Retry failed</button>{/if}
  </div>

  {#if !compact && app.list.length}
    <div class="tools">
      <label class="field find"><span class="sr">Find</span><input type="text" bind:value={query} placeholder="Find a title or site" /></label>
      <select aria-label="Show" bind:value={filter}><option value="all">Everything</option><option value="open">Not finished</option><option value="done">Saved</option><option value="failed">Failed</option></select>
      <select aria-label="Sort" bind:value={sort}><option value="new">Newest first</option><option value="old">Oldest first</option><option value="name">By title</option><option value="big">Largest first</option></select>
      {#if bridge.desktop}
        <select aria-label="When everything is done" value={app.whenDone} onchange={async (e) => (app.whenDone = (await app.attempt(() => bridge.desktop!.setWhenDone(e.currentTarget.value as WhenDone))) ?? app.whenDone)}>
          <option value="nothing">When done: nothing</option><option value="quit">When done: quit</option><option value="sleep">When done: sleep</option><option value="shutDown">When done: shut down</option>
        </select>
      {/if}
      <button class="btn" onclick={save}>Export list</button>
    </div>
  {/if}

  {#if !app.list.length}
    <div class="none"><Icon name="queue" size={28} /><p>{compact ? "What you download shows up here, piece by piece." : "Nothing here yet. Paste a link to begin."}</p>{#if !compact}<a class="btn go" href="#/">Download something</a>{/if}</div>
  {:else if !sorted.length}
    <p class="muted none">Nothing matches.</p>
  {/if}
  {#each sections as s (s.name)}
    <div class="row sub"><h3 class="grow">{s.name} <span class="muted">{s.jobs.length}</span></h3>{#if s.note}<span class="small muted">{s.note}</span>{/if}</div>
    <ul class="card list">{#each compact ? s.jobs.slice(0, 20) : s.jobs.slice(0, SHOWN * pages) as job, i (job.id)}<JobRow {job} first={i === 0} last={i === s.jobs.length - 1} onremove={(j) => remover?.ask(j)} />{/each}</ul>
  {/each}
  {#if done.length}
    <div class="row sub"><h3 class="grow">Saved <span class="muted">{done.length}</span></h3></div>
    <ul class="card list">{#each compact ? done.slice(0, 20) : done.slice(0, SHOWN * pages) as job (job.id)}<JobRow {job} onremove={(j) => remover?.ask(j)} />{/each}</ul>
  {/if}
  {#if !compact && sorted.length > SHOWN * pages}<button class="btn" style="justify-self: center" onclick={() => pages++}>Show more</button>{/if}
</section>
<RemoveDialog bind:this={remover} />

<style>
  .queue { display: grid; grid-template-columns: minmax(0, 1fr); gap: 10px; align-content: start; min-inline-size: 0; }
  .top { min-block-size: 44px; }
  .compact h2 { font-size: 1.125rem; }
  h3 { font-size: 0.9375rem; }
  h3 .muted { font-weight: 500; margin-inline-start: 4px; }
  .sub { padding-block-start: 10px; padding-inline: 4px; }
  .list { padding: 2px 16px; min-inline-size: 0; }
  .tools { display: grid; gap: 10px; grid-template-columns: repeat(auto-fit, minmax(min(100%, 150px), 1fr)); align-items: end; }
  .none { display: grid; justify-items: start; gap: 12px; padding-block: 20px; max-inline-size: 42ch; color: var(--muted); }
</style>
