<script lang="ts">
  import { bridge } from "./bridge";
  import { app } from "./state.svelte";
  import type { Invitation } from "./types";

  let on = $state(false);
  let invitation = $state<Invitation | null>(null);
  let busy = $state(false);
  let shown = $state(false);
  $effect(() => {
    void bridge.desktop?.phones().then((i) => {
      invitation = i;
      on = app.settings?.phone ?? false;
    });
  });
  async function toggle(want: boolean) {
    busy = true;
    const result = await app.attempt(async () => ({ i: await bridge.desktop!.setPhones(want) }));
    busy = false;
    on = result ? want : !want;
    invitation = result?.i ?? null;
    if (app.settings && result) app.settings.phone = want;
    if (!want) shown = false;
  }
  async function forget() {
    invitation = (await app.attempt(() => bridge.desktop!.forgetPhones())) ?? null;
    app.say("Every phone has to scan the new code");
  }
</script>

<label class="check"><input type="checkbox" checked={on} disabled={busy} onchange={(e) => toggle(e.currentTarget.checked)} /><span>Use this app from my phone</span><small>In the same Wi-Fi, while this app is open. Only phones that scanned the code get in. Use it in networks you trust: what is sent is not encrypted.</small></label>
{#if on && invitation}
  {#if shown}
    <div class="code">
      <svg viewBox="-3 -3 {invitation.size + 6} {invitation.size + 6}" role="img" aria-label="Code to scan with your phone" shape-rendering="crispEdges"><rect x="-3" y="-3" width={invitation.size + 6} height={invitation.size + 6} fill="#fff" /><path d={invitation.path} fill="#0b1d1a" /></svg>
      <div class="stack">
        <ol><li>Open the camera of your phone and point it at the code.</li><li>Open the link it shows.</li><li>Use the browser’s menu to add it to your home screen.</li></ol>
        <p class="small muted">If your computer asks whether the app may accept connections, choose Allow. Keep the code to yourself. Whoever has it can use this app.</p>
        <div class="row wrap"><button type="button" class="btn" onclick={() => (shown = false)}>Hide the code</button><button type="button" class="btn danger" onclick={forget}>Forget all phones</button></div>
      </div>
    </div>
  {:else}
    <button type="button" class="btn go" style="justify-self: start" onclick={() => (shown = true)}>Show the code</button>
  {/if}
{:else if on}
  <p class="small muted">This computer is not in a home or office network right now, so a phone cannot reach it.</p>
{/if}

<style>
  .code { display: flex; flex-wrap: wrap; gap: 16px; align-items: flex-start; }
  svg { inline-size: 200px; block-size: 200px; flex: none; border-radius: var(--r-s); }
  .code > div { flex: 1 1 220px; }
  ol { margin: 0; padding-inline-start: 1.2em; }
  .btn.danger { color: var(--danger); }
</style>
