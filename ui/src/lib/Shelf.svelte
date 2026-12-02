<!-- Links that were copied somewhere, waiting for a decision. -->
<script lang="ts">
  import { bridge } from "./bridge";
  import { clock } from "./format";
  import Icon from "./Icon.svelte";
  import { app } from "./state.svelte";
  import Thumb from "./Thumb.svelte";
  import type { Caught } from "./types";

  let busy = $state(false);
  const ready = $derived(app.caught.filter((c) => c.kind === "media" || c.kind === "file"));
  const about = (c: Caught) =>
    c.kind === "looking" ? "Looking it up" : c.kind === "failed" ? (c.error ?? "Could not be read") : c.kind === "list" ? `${c.site}, ${c.count} items` : [c.site, clock(c.duration)].filter(Boolean).join(", ");
  async function get(list: Caught[]) {
    busy = true;
    const n = await app.attempt(() => bridge.downloadCaught(list.map((c) => c.id)));
    busy = false;
    if (n) app.say(n === 1 ? "Added to the queue" : `${n} added to the queue`);
  }
  const drop = (list: Caught[]) => app.attempt(() => bridge.dropCaught(list.map((c) => c.id)));
</script>

{#if app.caught.length}
  <section class="card stack rise" aria-label="Collected links">
    <div class="row wrap">
      <Icon name="inbox" /><h2 class="grow">Collected links</h2>
      <button class="btn plain" onclick={() => drop(app.caught)}>Clear</button>
      {#if ready.length > 1}<button class="btn go" disabled={busy} onclick={() => get(ready)}><Icon name="down" size={18} />Download {ready.length}</button>{/if}
    </div>
    <ul>
      {#each app.caught as c (c.id)}
        <li>
          <span class="pic"><Thumb src={c.thumbnail} icon={c.kind === "file" ? "file" : c.kind === "list" ? "queue" : "media"} /></span>
          <div class="grow"><p class="name">{c.title ?? c.url}</p><p class="small muted" class:err={c.kind === "failed"}>{about(c)}</p></div>
          {#if c.kind === "media" || c.kind === "file"}
            <button class="btn plain icon" title="Choose the format" aria-label="Choose the format of {c.title}" onclick={() => { void drop([c]); app.lookUp(c.url); }}><Icon name="settings" /></button>
            <button class="btn icon" title="Download" aria-label="Download {c.title}" disabled={busy} onclick={() => get([c])}><Icon name="down" /></button>
          {:else if c.kind !== "looking"}
            <button class="btn plain" onclick={() => { void drop([c]); app.lookUp(c.url); }}>{c.kind === "list" ? "Choose" : "Try again"}</button>
          {/if}
          <button class="btn plain icon" title="Remove" aria-label="Remove {c.title ?? c.url}" onclick={() => drop([c])}><Icon name="close" /></button>
        </li>
      {/each}
    </ul>
  </section>
{/if}

<style>
  h2 { font-size: 1.0625rem; }
  ul { max-block-size: 420px; overflow-y: auto; overscroll-behavior: contain; margin-inline: -8px; padding-inline: 8px; }
  li { display: flex; align-items: center; gap: 12px; padding-block: 8px; }
  li:not(:last-child) { border-block-end: 1px solid var(--line); }
  .pic { inline-size: 76px; flex: none; }
  .name { font-weight: 600; line-height: 1.35; display: -webkit-box; -webkit-box-orient: vertical; line-clamp: 2; -webkit-line-clamp: 2; overflow: hidden; overflow-wrap: anywhere; }
  .err { color: var(--danger); }
  @media (max-width: 520px) { .pic { display: none; } li { gap: 4px; } }
</style>
