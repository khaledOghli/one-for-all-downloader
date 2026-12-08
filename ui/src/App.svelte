<script lang="ts">
  import { bridge } from "./lib/bridge";
  import Install from "./lib/Install.svelte";
  import Icon, { type IconName } from "./lib/Icon.svelte";
  import { bytes, whenText } from "./lib/format";
  import { app, type View } from "./lib/state.svelte";
  import Convert from "./views/Convert.svelte";
  import Following from "./views/Following.svelte";
  import Get from "./views/Get.svelte";
  import Queue from "./views/Queue.svelte";
  import Settings from "./views/Settings.svelte";
  import Privacy from "./views/Privacy.svelte";

  void app.start();
  let wide = $state(matchMedia("(min-width: 1280px)").matches);
  $effect(() => {
    const q = matchMedia("(min-width: 1280px)");
    const set = () => (wide = q.matches);
    q.addEventListener("change", set);
    return () => q.removeEventListener("change", set);
  });

  const tabs = $derived<[View, string, IconName][]>([
    ["get", "Download", "down"],
    ["queue", "Queue", "queue"],
    ["convert", "Convert", "convert"],
    ...(app.info && !app.info.hosted ? [["following", "Following", "follow"] as [View, string, IconName]] : []),
    ...(app.info && !app.info.hosted && !app.info.remote ? [["settings", "Settings", "settings"] as [View, string, IconName]] : []),
  ]);
  $effect(() => {
    const n = app.active.length;
    document.title = n ? `(${n}) One for All` : "One for All";
  });
  const keep = $derived(Math.round((app.info?.hosted?.keepSeconds ?? 0) / 60));
  const names = { nothing: "", quit: "quit", sleep: "put this computer to sleep", shutDown: "shut this computer down" };
  let countdown = $state<HTMLDialogElement>();
  $effect(() => {
    if (app.countdown > 0 && !countdown?.open) countdown?.showModal();
    else if (app.countdown === 0) countdown?.close();
  });
  async function stay() {
    app.whenDone = (await app.attempt(() => bridge.desktop!.setWhenDone("nothing"))) ?? app.whenDone;
    app.countdown = 0;
  }
  const status = $derived(
    app.active.length ? `${app.active.length} running` : app.resting && app.line.length ? "Waiting for its hours" : app.line.length ? `${app.line.length} waiting` : app.planned.length ? `Next ${whenText(app.planned[0]!.startAt ?? 0, app.now)}` : "Nothing running",
  );
</script>

<div class="frame" class:split={wide && app.view === "get" && app.list.length > 0}>
  <header>
    <a class="brand" href="#/" aria-label="One for All, start page"><img src="/icon.svg" alt="" width="36" height="36" /><h1>One for All</h1></a>
    <nav aria-label="Main">
      {#each tabs as [v, name, icon] (v)}
        <a href={v === "get" ? "#/" : `#/${v}`} aria-current={app.view === v ? "page" : undefined}>
          <Icon name={icon} size={21} /><span>{name}</span>{#if v === "queue" && app.open.length}<b>{app.open.length}</b>{/if}{#if v === "get" && app.caught.length}<b>{app.caught.length}</b>{/if}
        </a>
      {/each}
    </nav>
    <a class="policy-link small muted" href="#/privacy" aria-current={app.view === "privacy" ? "page" : undefined}>Privacy</a>
    <a class="status" href="#/queue">
      <span class="dot" class:on={app.active.length > 0}></span>
      <span class="grow"><strong>{status}</strong>{#if app.speed}<span class="muted fig">{bytes(Math.round(app.speed))}/s</span>{/if}</span>
    </a>
  </header>

  <div class="page">
    {#if !app.connected && !app.failure}<p class="offline" role="status">Reconnecting. Downloads keep running.</p>{/if}
    {#if app.newer}
      <p class="newer" role="status">
        <span class="grow">Version {app.newer.version} is out.</span>
        <button class="btn" onclick={() => { localStorage.setItem("later", app.newer!.version); app.newer = null; }}>Later</button>
        <button class="btn go" onclick={() => void app.attempt(() => bridge.desktop!.openSite(app.newer!.page))}>Get it</button>
      </p>
    {/if}
    {#if app.unpaired}
      <main><div class="card stack"><h2>Connect this phone</h2><p>On your computer, open One for All, go to Settings, Phone, and press <strong>Show the code</strong>. Then point this phone’s camera at it.</p></div></main>
    {:else if app.failure}
      <main><div class="card stack"><h2>One for All could not start</h2><p>{app.failure}</p><button class="btn go" style="justify-self: start" onclick={() => location.reload()}>Try again</button></div></main>
    {:else if app.info}
      <main>
        <div hidden={app.view !== "get"}><Get /><div class="install"><Install /></div></div>
        {#if app.view === "queue"}<Queue />{/if}
        <div hidden={app.view !== "convert"}><Convert /></div>
        {#if app.view === "following" && !app.info.hosted}<Following />{/if}
        {#if app.view === "settings" && !app.info.hosted && !app.info.remote}<Settings />{/if}
        {#if app.view === "privacy"}<Privacy />{/if}
        {#if app.info.hosted && app.view === "get"}
          <p class="small muted note">Finished files stay here for {keep >= 120 ? `${Math.round(keep / 60)} hours` : `${keep} minutes`}, only for you, then they are deleted. Save only what you have the right to keep. <a href="#/privacy">Privacy</a></p>
        {/if}
      </main>
      {#if wide && app.view === "get" && app.list.length > 0}<aside><Queue compact /></aside>{/if}
    {/if}
  </div>

  <div class="toast" role="status" aria-live="polite">{#if app.toast}<p class="rise" class:error={app.toast.error}>{app.toast.text}</p>{/if}</div>
</div>

<dialog bind:this={countdown} oncancel={(e) => { e.preventDefault(); void stay(); }}>
  <h2>All done</h2>
  <p>One for All will {names[app.whenDone]} in <strong class="fig big">{app.countdown}</strong> seconds.</p>
  <div class="row"><button class="btn go grow" onclick={stay}>Stay on</button></div>
</dialog>

<style>
  .frame { display: grid; grid-template-columns: 232px minmax(0, 1fr); min-block-size: 100dvh; }
  header { position: sticky; inset-block-start: 0; block-size: 100dvh; display: flex; flex-direction: column; gap: 20px; padding: 24px 14px 16px; border-inline-end: 1px solid var(--line); background: var(--surface); }
  .brand { display: flex; align-items: center; gap: 11px; color: inherit; text-decoration: none; border-radius: var(--r-s); padding-inline: 6px; }
  h1 { font-size: 1.1875rem; font-weight: 750; font-stretch: 112%; letter-spacing: -0.03em; }
  nav { display: grid; gap: 3px; }
  nav a { display: flex; align-items: center; gap: 12px; min-block-size: 44px; padding-inline: 12px; border-radius: var(--r-s); color: var(--muted); text-decoration: none; font-weight: 600; transition: background-color 160ms, color 160ms; }
  nav a span { flex: 1; }
  nav a[aria-current] { background: var(--tint); color: var(--stored); }
  nav b { font-size: 0.75rem; font-variant-numeric: tabular-nums; min-inline-size: 22px; text-align: center; background: var(--signal); color: var(--on-signal); border-radius: 99px; padding: 1px 7px; font-weight: 700; }
  @media (hover: hover) { nav a:not([aria-current]):hover { background: var(--sunken); color: var(--ink); } .status:hover { background: var(--sunken); } }
  @media (max-width: 860px) { .policy-link { display: none; } }
  .policy-link { margin-block-start: auto; padding-inline: 12px; min-block-size: 32px; display: flex; align-items: center; text-decoration: none; }
  .status { display: flex; align-items: center; gap: 11px; padding: 10px 12px; border-radius: var(--r-s); color: inherit; text-decoration: none; min-block-size: 44px; line-height: 1.35; font-size: 0.875rem; }
  .status .grow { display: grid; }
  .status strong { font-weight: 600; }
  .dot { inline-size: 9px; block-size: 9px; border-radius: 50%; background: var(--edge); flex: none; }
  .dot.on { background: var(--stored); }
  .page { display: grid; grid-template-columns: minmax(0, 1fr); align-content: start; gap: 16px 36px; inline-size: 100%; max-inline-size: 960px; margin-inline: auto; padding: 28px clamp(16px, 3vw, 40px) 40px; }
  .split .page { max-inline-size: 1440px; grid-template-columns: minmax(0, 1.35fr) minmax(0, 1fr); align-items: start; }
  .split .offline, .split .newer { grid-column: 1 / -1; }
  aside { position: sticky; inset-block-start: 28px; max-block-size: calc(100dvh - 56px); overflow-y: auto; overscroll-behavior: contain; padding-inline-end: 4px; }
  .offline { background: var(--signal); color: var(--on-signal); padding: 8px 14px; border-radius: var(--r-s); font-weight: 600; }
  .newer { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; background: var(--surface); border: 1px solid var(--line); padding: 8px 8px 8px 14px; border-radius: var(--r-s); font-weight: 600; margin-block-end: 16px; }
  .install { padding-block-start: 12px; }
  .install:empty { display: none; }
  .note { padding-block-start: 16px; max-inline-size: 64ch; }
  .big { font-size: 1.125rem; }
  .toast { position: fixed; inset-inline: 16px; inset-block-end: 20px; display: grid; justify-items: center; pointer-events: none; z-index: 10; }
  .toast p { background: var(--ink); color: var(--ground); padding: 11px 18px; border-radius: 12px; font-weight: 600; max-inline-size: 60ch; overflow-wrap: anywhere; box-shadow: var(--float); }
  .toast .error { background: var(--danger); color: var(--surface); }
  @media (prefers-reduced-motion: no-preference) {
    .dot.on { animation: pulse 1.6s ease-in-out infinite alternate; }
    @keyframes pulse { to { opacity: 0.4; } }
  }
  @media (max-width: 860px) {
    .frame { grid-template-columns: minmax(0, 1fr); align-content: start; }
    header { position: static; block-size: auto; border: 0; background: none; padding: max(16px, env(safe-area-inset-top)) clamp(16px, 4vw, 28px) 0; }
    .status { display: none; }
    .page { padding: 16px clamp(16px, 4vw, 28px) calc(96px + env(safe-area-inset-bottom)); }
    nav { position: fixed; inset-inline: 0; inset-block-end: 0; z-index: 5; display: flex; gap: 0; justify-content: space-around; padding: 6px 8px calc(6px + env(safe-area-inset-bottom)); background: var(--surface); border-block-start: 1px solid var(--line); }
    nav a { flex: 1; min-inline-size: 0; flex-direction: column; justify-content: center; gap: 2px; padding-inline: 2px; font-size: 0.75rem; min-block-size: 54px; position: relative; }
    nav a span { flex: none; max-inline-size: 100%; overflow: hidden; text-overflow: ellipsis; }
    nav a[aria-current] { background: none; }
    nav b { position: absolute; inset-block-start: 2px; inset-inline-start: calc(50% + 8px); }
    .toast { inset-block-end: calc(84px + env(safe-area-inset-bottom)); }
  }
</style>
