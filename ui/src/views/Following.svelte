<script lang="ts">
  import { bridge } from "../lib/bridge";
  import Icon from "../lib/Icon.svelte";
  import { app } from "../lib/state.svelte";
  import type { Follow } from "../lib/types";

  let busy = $state<string | null>(null);
  const when = (f: Follow) => (f.checkedAt ? new Date(f.checkedAt * 1000).toLocaleString([], { dateStyle: "medium", timeStyle: "short" }) : "not yet");
  const filter = (f: Follow) => [f.only.with && `with “${f.only.with}”`, f.only.without && `without “${f.only.without}”`, f.only.min && `over ${f.only.min} min`, f.only.max && `up to ${f.only.max} min`].filter(Boolean).join(", ");
  const every = (h: number) => (h === 1 ? "every hour" : h < 24 ? `every ${h} hours` : h === 24 ? "every day" : `every ${Math.round(h / 24)} days`);

  async function check(f: Follow) {
    busy = f.id;
    const n = await app.attempt(() => bridge.checkFollow(f.id));
    busy = null;
    if (n !== undefined) app.say(n ? `${n} new, added to the queue` : "Nothing new");
  }
  const set = async (act: () => Promise<Follow[]>) => (app.follows = (await app.attempt(act)) ?? app.follows);
</script>

<section>
  <h2 class="display">Following</h2>
  <p class="lead">New videos from these channels and playlists are saved by themselves while the app is running.</p>
  {#if app.follows.length}
    <ul class="card">
      {#each app.follows as f (f.id)}
        <li>
          <div class="grow">
            <p class="cut"><strong>{f.title}</strong></p>
            <p class="fig muted info"><span>{f.paused ? "Paused" : every(f.hours)}</span><span>{f.found} saved</span><span>looked {when(f)}</span>{#if filter(f)}<span>{filter(f)}</span>{/if}</p>
            {#if f.lastError}<p class="small err">{f.lastError}</p>{/if}
          </div>
          <div class="row acts">
            <button class="btn" disabled={busy !== null} onclick={() => check(f)}>{busy === f.id ? "Looking…" : "Look now"}</button>
            <button class="btn plain icon" title={f.paused ? "Continue" : "Pause"} aria-label="{f.paused ? 'Continue' : 'Pause'} {f.title}" onclick={() => set(() => bridge.pauseFollow(f.id, !f.paused))}><Icon name={f.paused ? "play" : "pause"} /></button>
            <button class="btn plain icon" title="Stop following" aria-label="Stop following {f.title}" onclick={() => set(() => bridge.unfollow(f.id))}><Icon name="close" /></button>
          </div>
        </li>
      {/each}
    </ul>
  {:else}
    <div class="card stack">
      <p>Nothing yet. Look up a channel or playlist, then press <strong>Follow</strong>.</p>
      <button class="btn go" style="justify-self: start" onclick={() => app.go("get")}><Icon name="down" size={18} />Look one up</button>
    </div>
  {/if}
</section>

<style>
  section { display: grid; gap: 12px; align-content: start; grid-template-columns: minmax(0, 1fr); }
  ul { padding-block: 4px; }
  li { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 12px; padding-block: 12px; }
  li:not(:last-child) { border-block-end: 1px solid var(--line); }
  li .grow { min-inline-size: 200px; }
  .info { display: flex; flex-wrap: wrap; column-gap: 14px; line-height: 1.6; }
  .err { color: var(--danger); }
  .acts { gap: 0; }
</style>
