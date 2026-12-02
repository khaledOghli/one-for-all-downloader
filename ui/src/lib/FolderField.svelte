<script lang="ts">
  import { bridge } from "./bridge";
  import Icon from "./Icon.svelte";
  import { app } from "./state.svelte";
  import type { Listing } from "./types";

  /** A folder is chosen, never typed. */
  let { label, value = $bindable(), fallback = null }: { label: string; value: string | null; fallback?: string | null } = $props();

  let dialog = $state<HTMLDialogElement>();
  let at = $state<Listing | null>(null);
  let name = $state<string | null>(null);
  let busy = $state(false);
  const RECENT = "folders";
  let recent = $state<string[]>(JSON.parse(localStorage.getItem(RECENT) ?? "[]"));
  const path = $derived(value || fallback || "");
  const last = (p: string) => p.split(/[\\/]/).filter(Boolean).pop() ?? p;

  function take(p: string) {
    value = p;
    recent = [p, ...recent.filter((r) => r !== p)].slice(0, 4);
    localStorage.setItem(RECENT, JSON.stringify(recent));
  }
  async function go(p: string | null) {
    busy = true;
    at = (await app.attempt(() => bridge.folders!(p))) ?? at;
    busy = false;
    name = null;
  }
  async function choose() {
    if (bridge.desktop) {
      const p = await bridge.desktop.pickFolder(path || undefined);
      if (p) take(p);
      return;
    }
    await go(path || null);
    if (at) dialog?.showModal();
  }
  async function create() {
    if (!at || !name?.trim()) return;
    const p = await app.attempt(() => bridge.newFolder!(at!.path, name!));
    if (p) await go(p);
  }
  function done() {
    if (at) take(at.path);
    dialog?.close();
  }
</script>

<div class="field">
  <span class="label">{label}</span>
  <button type="button" class="pick" onclick={choose} title={path}>
    <Icon name="folder" size={24} />
    <span class="grow"><strong class="cut">{path ? last(path) : "Choose a folder"}</strong><small class="cut muted">{value ? path : fallback ? "The usual folder" : path}</small></span>
    <span class="go">Change</span>
  </button>
  {#if recent.filter((r) => r !== path).length || (fallback !== null && value)}
    <div class="chips">
      {#if fallback !== null && value}<button type="button" onclick={() => (value = null)}>The usual folder</button>{/if}
      {#each recent.filter((r) => r !== path).slice(0, 3) as r (r)}<button type="button" title={r} onclick={() => take(r)}>{last(r)}</button>{/each}
    </div>
  {/if}
</div>

<dialog bind:this={dialog} closedby="any" aria-label="Choose a folder">
  {#if at}
    <div class="top">
      <h2>Choose a folder</h2>
      <p class="fig muted where">{at.path}</p>
      <div class="chips places">{#each at.places as p (p.path)}<button type="button" aria-pressed={p.path === at.path} onclick={() => go(p.path)}>{p.name}</button>{/each}</div>
    </div>
    <ul aria-busy={busy}>
      {#if at.parent}<li><button type="button" onclick={() => go(at!.parent)}><Icon name="up" /><span>Up to {last(at.parent) || at.parent}</span></button></li>{/if}
      {#each at.folders as f (f.path)}<li><button type="button" onclick={() => go(f.path)}><Icon name="folder" /><span class="cut">{f.name}</span></button></li>{/each}
      {#if !at.folders.length}<li class="muted empty">There are no folders in here.</li>{/if}
    </ul>
    <div class="foot">
      {#if name !== null}
        <form class="row" onsubmit={(e) => { e.preventDefault(); void create(); }}>
          <!-- svelte-ignore a11y_autofocus -->
          <input type="text" aria-label="Name of the new folder" placeholder="Name" autofocus bind:value={name} /><button class="btn">Create</button>
        </form>
      {:else}<button type="button" class="btn plain" onclick={() => (name = "")} disabled={!at.writable}><Icon name="plus" size={18} />New folder</button>{/if}
      <span class="grow"></span>
      <button type="button" class="btn" onclick={() => dialog?.close()}>Cancel</button>
      <button type="button" class="btn go" disabled={!at.writable} onclick={done}>{at.writable ? `Save in ${last(at.path) || at.path}` : "Cannot save here"}</button>
    </div>
  {/if}
</dialog>

<style>
  .label { font-size: 0.875rem; font-weight: 600; }
  .pick { display: flex; align-items: center; gap: 12px; inline-size: 100%; min-block-size: 60px; padding: 8px 14px; text-align: start; border: 1.5px solid var(--line); border-radius: var(--r-s); background: var(--ground); }
  .pick .grow { display: grid; min-inline-size: 0; line-height: 1.35; }
  .pick .go { font-weight: 600; color: var(--stored); }
  .chips { display: flex; flex-wrap: wrap; gap: 6px; }
  .chips button { min-block-size: 36px; padding-inline: 12px; border: 1.5px solid var(--line); border-radius: 999px; background: none; font-size: 0.875rem; max-inline-size: 220px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .chips [aria-pressed="true"] { background: var(--signal); color: var(--on-signal); border-color: var(--signal); }
  dialog { inline-size: min(560px, calc(100vw - 24px)); block-size: min(640px, calc(100dvh - 24px)); padding: 0; }
  dialog[open] { display: flex; flex-direction: column; }
  .top { display: grid; gap: 10px; padding: 20px 20px 12px; border-block-end: 1px solid var(--line); }
  .where { overflow-wrap: anywhere; }
  .places { flex-wrap: nowrap; overflow-x: auto; overscroll-behavior: contain; padding-block-end: 4px; }
  .places button { flex: none; }
  ul { flex: 1; overflow-y: auto; overscroll-behavior: contain; padding: 6px 10px; }
  li button { display: flex; align-items: center; gap: 12px; inline-size: 100%; min-block-size: 46px; padding-inline: 10px; border: 0; border-radius: var(--r-s); background: none; text-align: start; }
  @media (hover: hover) { li button:hover { background: var(--sunken); } }
  li button :global(svg), .pick :global(svg) { flex: none; }
  .empty { padding: 16px 10px; }
  .foot { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; padding: 12px 20px max(16px, env(safe-area-inset-bottom)); border-block-start: 1px solid var(--line); }
  .foot .go { max-inline-size: 100%; overflow: hidden; text-overflow: ellipsis; }
  form { flex: 1 1 200px; }
</style>
