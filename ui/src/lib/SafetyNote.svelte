<script lang="ts">
  // Whether a file looks safe, why, and its fingerprint (docs/SAFETY.md).
  import Icon from "./Icon.svelte";
  import type { Safety } from "./types";

  let { safety, before = false }: { safety: Safety; before?: boolean } = $props();
  const head = $derived(safety.level === "danger" ? "Dangerous" : safety.level === "careful" ? "Be careful" : before ? "Nothing suspicious in its name" : "Looks safe");
  let open = $state(false);
</script>

<div class="safety {safety.level}">
  <p class="small"><Icon name="shield" size={16} /><strong>{head}</strong>{#if safety.reasons[0] && safety.level !== "safe"}<span>{safety.reasons[0]}</span>{/if}</p>
  {#if safety.sha256 || safety.reasons.length > 1}
    <button class="link small" aria-expanded={open} onclick={() => (open = !open)}>{open ? "Less" : "Details"}</button>
  {/if}
  {#if open}
    <div class="more small rise">
      {#if safety.reasons.length > 1}<ul>{#each safety.reasons.slice(1) as r (r)}<li>{r}</li>{/each}</ul>{/if}
      {#if safety.kind}<p class="muted">The content is: {safety.kind}</p>{/if}
      {#if safety.sha256}
        <p class="muted fig hash">SHA-256 {safety.sha256}</p>
        <!-- Only the fingerprint goes to VirusTotal, and only when this is pressed. -->
        <a class="link" href="https://www.virustotal.com/gui/file/{safety.sha256}" target="_blank" rel="noopener noreferrer">Look it up on VirusTotal</a>
      {/if}
    </div>
  {/if}
</div>

<style>
  .safety { display: grid; gap: 4px; justify-items: start; }
  .safety p { display: flex; gap: 6px; align-items: baseline; flex-wrap: wrap; margin: 0; }
  .safety :global(svg) { align-self: center; flex: none; }
  .safe { color: var(--muted); }
  .careful strong { color: var(--ink); }
  .danger, .danger strong { color: var(--danger); }
  .more { display: grid; gap: 4px; }
  .more ul { margin: 0; padding-inline-start: 18px; }
  .hash { overflow-wrap: anywhere; margin: 0; }
</style>
