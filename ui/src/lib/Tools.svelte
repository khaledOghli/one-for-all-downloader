<script lang="ts">
  import { bridge } from "./bridge";
  import { app } from "./state.svelte";
  import type { ToolStatus } from "./types";
  import { toolName } from "./format";

  let { only = null }: { only?: ToolStatus[] | null } = $props();
  let busy = $state<string | null>(null);
  const about: Record<ToolStatus["tool"], string> = {
    ytDlp: "Understands more than a thousand sites.",
    ffmpeg: "Joins and converts video and audio.",
    js: "Lets the app read sites that build their pages with scripts.",
    galleryDl: "Adds picture posts and albums.",
  };
  const manual = (t: ToolStatus) => `Install ${t.name} with your package manager`;
  const plain = (t: ToolStatus) => toolName(t.name);

  async function install(t: ToolStatus) {
    busy = t.tool;
    const done = await app.attempt(() => bridge.install(t.tool));
    busy = null;
    if (done) {
      app.tools = done;
      app.say(`${plain(t)} is ready`);
    }
  }
</script>

{#if !(only ?? app.tools).length}<p class="muted" style="padding-block: 12px">Checking…</p>{/if}
<ul>
  {#each only ?? app.tools as t (t.tool)}
    <li class="row wrap">
      <div class="grow">
        <p><strong>{plain(t)}</strong> <span class="small muted">{t.version ? "ready" : "not here yet"}</span>{#if t.bundled}{" "}<span class="small muted">came with the app</span>{/if}</p>
        <p class="small muted">{about[t.tool]}</p>
        {#if !t.version && !t.installable && !app.info?.hosted}<p class="fig">{manual(t)}</p>{/if}
      </div>
      {#if t.installable && (!t.version || t.updatable)}
        <button class="btn" class:go={!t.version} disabled={busy !== null} onclick={() => install(t)}>{busy === t.tool ? "Downloading…" : t.version ? "Update" : "Install"}</button>
      {/if}
    </li>
  {/each}
</ul>
{#if app.missing.length}<button class="btn plain" onclick={async () => (app.tools = (await app.attempt(() => bridge.tools())) ?? app.tools)}>Check again</button>{/if}

<style>
  li { padding-block: 12px; }
  li:not(:last-child) { border-block-end: 1px solid var(--line); }
</style>
