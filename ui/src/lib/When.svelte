<!-- Now, or at a better time. For lists also how far apart. -->
<script lang="ts">
  import { fromMinutes, localDateTime, nextAt, whenText } from "./format";
  import Icon from "./Icon.svelte";
  import { app } from "./state.svelte";

  let { many = false, open = $bindable(false) }: { many?: boolean; open?: boolean } = $props();
  let choice = $state<"now" | "hour" | "night" | "morning" | "pick">("now");
  let picked = $state("");
  let every = $state(0);

  const night = $derived(app.settings?.hours.on ? app.settings.hours.from : 60);
  const start = $derived.by(() => {
    const t = new Date(app.now);
    if (choice === "hour") return Math.floor(t.getTime() / 1000) + 3600;
    if (choice === "night") return nextAt(night, t);
    if (choice === "morning") return nextAt(8 * 60, t);
    if (choice === "pick") return picked ? Math.floor(new Date(picked).getTime() / 1000) : null;
    return null;
  });
  export const label = () => (choice === "now" ? (every && many ? "One by one" : "") : start ? whenText(start) : "");
  export function reset() {
    choice = "now";
    every = 0;
    open = false;
  }
  /** When each of so many is to start; an error message if that cannot be. */
  export function times(count: number): (number | null)[] | string {
    if (choice === "pick" && (!start || start * 1000 <= Date.now())) return "Choose a time that has not passed yet";
    if (!every || count < 2) return Array.from({ length: count }, () => start);
    const base = start ?? Math.floor(Date.now() / 1000);
    return Array.from({ length: count }, (_, i) => (i === 0 && !start ? null : base + i * every * 60));
  }
  const options = $derived([
    ["now", "Now"], ["hour", "In an hour"], ["night", `Tonight, ${fromMinutes(night)}`], ["morning", "Tomorrow morning"], ["pick", "Pick a time"],
  ] as const);
  const gaps = [[0, "All together"], [30, "One every 30 minutes"], [60, "One every hour"], [360, "One every 6 hours"], [1440, "One a day"], [10080, "One a week"]] as const;
</script>

{#if open}
  <div class="when card stack rise">
    <div class="row"><Icon name="clock" /><h3 class="grow">When to start</h3></div>
    <div class="chips" role="group" aria-label="When to start">
      {#each options as [v, name] (v)}
        <button type="button" class="chip" aria-pressed={choice === v} onclick={() => { choice = v; if (v === "pick") picked ||= localDateTime(new Date(Date.now() + 3600_000)); }}>{name}</button>
      {/each}
    </div>
    <div class="pair">
      {#if choice === "pick"}<label class="field"><span>Date and time</span><input type="datetime-local" bind:value={picked} min={localDateTime(new Date())} /></label>{/if}
      {#if many}<label class="field"><span>Spread them out</span><select bind:value={every}>{#each gaps as [v, n] (v)}<option value={v}>{n}</option>{/each}</select></label>{/if}
    </div>
    {#if choice !== "now" || (every && many)}<p class="small muted">The app has to be running then. It can stay in the menu bar with its window closed.</p>{/if}
  </div>
{/if}

<style>
  h3 { font-size: 1rem; }
  .pair:empty { display: none; }
</style>
