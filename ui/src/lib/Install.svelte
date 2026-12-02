<script lang="ts">
  import { bridge } from "./bridge";
  import Icon from "./Icon.svelte";
  import { app } from "./state.svelte";

  type Prompt = Event & { prompt(): Promise<void>; userChoice: Promise<{ outcome: string }> };
  const direct = (navigator as { install?: () => Promise<unknown> }).install;
  let saved = $state<Prompt | null>(null);
  let available = $state(!bridge.desktop && isSecureContext && typeof direct === "function" && !matchMedia("(display-mode: standalone)").matches);
  let busy = $state(false);

  $effect(() => {
    const keep = (e: Event) => {
      e.preventDefault();
      saved = e as Prompt;
      available = true;
    };
    addEventListener("beforeinstallprompt", keep);
    return () => removeEventListener("beforeinstallprompt", keep);
  });

  async function install() {
    if (busy) return;
    busy = true;
    try {
      // Called straight from the click, or the browser refuses.
      if (direct) await direct.call(navigator);
      else if (saved) {
        const p = saved;
        saved = null;
        await p.prompt();
        if ((await p.userChoice).outcome !== "accepted") return;
      }
      available = false;
    } catch (e) {
      if ((e as Error).name !== "AbortError") app.say("It could not be installed here", true);
    } finally {
      busy = false;
    }
  }
</script>

{#if available}<button class="btn" aria-disabled={busy} onclick={install}><Icon name="down" size={18} />Install app</button>{/if}
