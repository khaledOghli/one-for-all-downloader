<script lang="ts">
  import { blankEdit } from "./state.svelte";
  import type { Corner, Edit, Options, Shape } from "./types";

  let { options = $bindable(), audioOnly = false, subtitles = false, start = false }: { options: Options; audioOnly?: boolean; subtitles?: boolean; start?: boolean } = $props();

  const turns = ["As it is", "Quarter right", "Upside down", "Quarter left"];
  const shapes: [Shape, string][] = [["keep", "As it is"], ["wide", "Wide 16:9"], ["square", "Square"], ["portrait", "Portrait 4:5"], ["tall", "Tall 9:16, for stories"]];
  const fills = [["crop", "Cut off"], ["blur", "Blurred edges"], ["bars", "Black edges"]] as const;
  const plays = [["forward", "Forwards"], ["backward", "Backwards"], ["boomerang", "There and back"]] as const;
  const corners: [Corner, string][] = [["bottomRight", "Bottom right"], ["bottom", "Bottom"], ["bottomLeft", "Bottom left"], ["topRight", "Top right"], ["top", "Top"], ["topLeft", "Top left"], ["middle", "Middle"]];
  const speeds = [0.25, 0.5, 0.75, 1, 1.25, 1.5, 1.75, 2, 3, 4];
  const volumes = [0.25, 0.5, 0.75, 1, 1.25, 1.5, 2, 3, 4];
  const fades = [0, 0.5, 1, 2, 3, 5, 10];
  const signed = (n: number, unit: string) => (n === 0 ? "As it is" : `${n > 0 ? "+" : ""}${n} ${unit}`);
  const e = $derived(options.edit);
  const plain = blankEdit();
  const differs = (keys: (keyof Edit)[]) => keys.filter((k) => e[k] !== plain[k]).length;
  const picture: (keyof Edit)[] = ["turn", "mirror", "shape", "brightness", "contrast", "saturation", "sharpen", "steady", "cutBars", "fps"];
  const sound: (keyof Edit)[] = ["volume", "mute", "cleanSound", "mono", "pitch", "bass", "karaoke"];
  const time: (keyof Edit)[] = ["speed", "fadeIn", "fadeOut", "play", "loops", "cutSilence"];
  const writing: (keyof Edit)[] = ["text", "burnSubtitles"];
  const changed = $derived(differs([...sound, ...time, ...(audioOnly ? [] : [...picture, ...writing])]));
</script>

{#snippet count(keys: (keyof Edit)[])}{@const n = differs(keys)}{#if n}<span class="tag on">{n}</span>{/if}{/snippet}

<details open={start}>
  <summary>Edit{#if changed}<span class="tag on">{changed} changed</span>{/if}</summary>
  <div class="groups">
    <details open={start && differs(time) > 0}>
      <summary>Time{@render count(time)}</summary>
      <div class="pair">
        <label class="field"><span>Speed</span><select bind:value={options.edit.speed}>{#each speeds as s (s)}<option value={s}>{s === 1 ? "Normal" : `${s}×`}</option>{/each}</select></label>
        <label class="field"><span>Direction</span><select bind:value={options.edit.play}>{#each plays as [v, n] (v)}<option value={v}>{n}</option>{/each}</select></label>
        <label class="field"><span>Repeat</span><select bind:value={options.edit.loops}>{#each [1, 2, 3, 4, 5, 10, 20] as n (n)}<option value={n}>{n === 1 ? "Once" : `${n} times`}</option>{/each}</select></label>
        <label class="field"><span>Fade in</span><select bind:value={options.edit.fadeIn}>{#each fades as n (n)}<option value={n}>{n ? `${n} s` : "No"}</option>{/each}</select></label>
        <label class="field"><span>Fade out</span><select bind:value={options.edit.fadeOut}>{#each fades as n (n)}<option value={n}>{n ? `${n} s` : "No"}</option>{/each}</select></label>
      </div>
      <label class="check"><input type="checkbox" bind:checked={options.edit.cutSilence} /><span>Take out silent moments</span><small>Pauses of three quarters of a second and longer.</small></label>
    </details>
    {#if !audioOnly}
      <details open={start && differs(picture) > 0}>
        <summary>Picture{@render count(picture)}</summary>
        <div class="pair">
          <label class="field"><span>Turn</span><select bind:value={options.edit.turn}>{#each turns as t, i (t)}<option value={i}>{t}</option>{/each}</select></label>
          <label class="field"><span>Shape</span><select bind:value={options.edit.shape}>{#each shapes as [v, n] (v)}<option value={v}>{n}</option>{/each}</select></label>
          {#if e.shape !== "keep"}<label class="field"><span>What does not fit</span><select bind:value={options.edit.fill}>{#each fills as [v, n] (v)}<option value={v}>{n}</option>{/each}</select></label>{/if}
          <label class="field"><span>Pictures per second</span><select bind:value={options.edit.fps}>{#each [0, 10, 15, 24, 25, 30, 50, 60] as f (f)}<option value={f}>{f ? f : "As they are"}</option>{/each}</select></label>
        </div>
        <div class="pair sliders">
          <label class="field"><span>Brightness {Math.round(e.brightness * 100)} %</span><input type="range" min="-0.5" max="0.5" step="0.02" bind:value={options.edit.brightness} /></label>
          <label class="field"><span>Contrast {Math.round(e.contrast * 100)} %</span><input type="range" min="0.5" max="1.8" step="0.05" bind:value={options.edit.contrast} /></label>
          <label class="field"><span>Colour {Math.round(e.saturation * 100)} %</span><input type="range" min="0" max="2.5" step="0.05" bind:value={options.edit.saturation} /></label>
        </div>
        <div class="checks">
          <label class="check"><input type="checkbox" bind:checked={options.edit.mirror} /><span>Mirror left and right</span></label>
          <label class="check"><input type="checkbox" bind:checked={options.edit.cutBars} /><span>Cut off black bars</span></label>
          <label class="check"><input type="checkbox" bind:checked={options.edit.sharpen} /><span>Sharpen</span></label>
          <label class="check"><input type="checkbox" bind:checked={options.edit.steady} /><span>Steady</span></label>
        </div>
      </details>
    {/if}
    <details open={start && differs(sound) > 0}>
      <summary>Sound{@render count(sound)}</summary>
      <div class="pair">
        <label class="field"><span>Volume</span><select disabled={!audioOnly && e.mute} bind:value={options.edit.volume}>{#each volumes as v (v)}<option value={v}>{v === 1 ? "As it is" : `${v * 100} %`}</option>{/each}</select></label>
        <label class="field"><span>Pitch</span><select bind:value={options.edit.pitch}>{#each Array.from({ length: 25 }, (_, i) => 12 - i) as n (n)}<option value={n}>{signed(n, Math.abs(n) === 1 ? "semitone" : "semitones")}</option>{/each}</select></label>
        <label class="field"><span>Bass</span><select bind:value={options.edit.bass}>{#each [12, 9, 6, 3, 0, -3, -6, -12] as n (n)}<option value={n}>{signed(n, "dB")}</option>{/each}</select></label>
      </div>
      <div class="checks">
        <label class="check"><input type="checkbox" bind:checked={options.edit.cleanSound} /><span>Take out noise</span></label>
        <label class="check"><input type="checkbox" bind:checked={options.edit.karaoke} /><span>Take out the voice</span></label>
        <label class="check"><input type="checkbox" bind:checked={options.edit.mono} /><span>One channel</span></label>
        {#if !audioOnly}<label class="check"><input type="checkbox" bind:checked={options.edit.mute} /><span>Remove the sound</span></label>{/if}
      </div>
    </details>
    {#if !audioOnly}
      <details open={start && differs(writing) > 0}>
        <summary>Writing{@render count(writing)}</summary>
        <div class="pair">
          <label class="field"><span>Text on the picture</span><input type="text" maxlength="200" placeholder="Nothing" bind:value={options.edit.text} /></label>
          <label class="field"><span>Place</span><select bind:value={options.edit.corner}>{#each corners as [v, n] (v)}<option value={v}>{n}</option>{/each}</select></label>
        </div>
        {#if subtitles}<label class="check"><input type="checkbox" bind:checked={options.edit.burnSubtitles} /><span>Draw the subtitles into the picture</span><small>For apps that do not show subtitles.</small></label>{/if}
      </details>
    {/if}
    {#if changed}<button type="button" class="btn plain" style="justify-self: start" onclick={() => (options.edit = blankEdit())}>Undo all edits</button>{/if}
  </div>
</details>

<style>
  .groups { display: grid; gap: 2px; padding-inline-start: 18px; border-inline-start: 1px solid var(--line); margin-inline-start: 6px; }
  .groups > details[open] { padding-block-end: 12px; }
  .sliders { padding-block-start: 12px; }
  .checks { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 190px), 1fr)); column-gap: 16px; padding-block-start: 6px; }
</style>
