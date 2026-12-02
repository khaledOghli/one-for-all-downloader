<!-- The file as it arrives: one cell per piece, lit while a connection is on it. -->
<script lang="ts">
  import type { Job } from "./types";

  let { job }: { job: Job } = $props();
  let canvas = $state<HTMLCanvasElement>();
  let width = $state(0);
  let scheme = $state(0);

  const share = $derived(job.progress.total ? Math.min(1, job.progress.downloaded / job.progress.total) : null);
  const pieces = $derived(job.state === "processing" ? null : job.progress.pieces);
  // Without a real map, cells show the share that is done.
  const count = $derived(pieces?.length ?? Math.max(1, Math.min(96, Math.floor(width / 5))));
  // Big files have many pieces; they wrap like blocks on a disk.
  const rows = $derived(pieces && width ? Math.min(4, Math.ceil((count * 5) / width)) : 1);
  const columns = $derived(Math.ceil(count / rows));
  const height = $derived(rows === 1 ? 10 : rows * 8 - 1);
  const unknown = $derived(share === null && (job.state === "running" || job.state === "processing"));

  $effect(() => {
    const query = matchMedia("(prefers-color-scheme: dark)");
    const bump = () => scheme++;
    query.addEventListener("change", bump);
    return () => query.removeEventListener("change", bump);
  });

  $effect(() => {
    void scheme;
    if (!canvas || !width) return;
    const ratio = devicePixelRatio || 1;
    canvas.width = Math.round(width * ratio);
    canvas.height = Math.round(height * ratio);
    const g = canvas.getContext("2d");
    if (!g) return;
    g.scale(ratio, ratio);
    const css = getComputedStyle(canvas);
    const color = (n: string) => css.getPropertyValue(n).trim();
    const [waiting, flight, stored, danger] = [color("--sunken"), color("--flight"), color("--stored"), color("--danger")];
    const step = width / columns;
    const gap = step > 4 ? 1.5 : step > 2.5 ? 0.75 : 0;
    const tall = rows === 1 ? height : 7;
    const filled = job.state === "done" ? count : (share ?? 0) * count;
    for (let i = 0; i < count; i++) {
      const c = pieces ? pieces[i] : i + 1 <= filled ? "#" : i < filled && job.state !== "paused" ? ">" : ".";
      const moving = (c === ">" && job.state !== "paused") || (job.state === "processing" && c === "#");
      g.fillStyle = job.state === "failed" && c !== "." ? danger : moving ? flight : c === "#" ? stored : waiting;
      g.globalAlpha = job.state === "paused" && c !== "." ? 0.55 : 1;
      g.beginPath();
      g.roundRect((i % columns) * step, Math.floor(i / columns) * 8, Math.max(1, step - gap), tall, Math.min(1.5, step / 4));
      g.fill();
    }
  });
</script>

<div
  class="strip" class:unknown bind:clientWidth={width} style:block-size="{height}px" role="progressbar" aria-label="Progress of {job.title}"
  aria-valuemin="0" aria-valuemax="100" aria-valuenow={share === null ? undefined : Math.round(share * 100)}
>
  <canvas bind:this={canvas}></canvas>
</div>

<style>
  .strip { position: relative; overflow: hidden; inline-size: 100%; }
  canvas { position: absolute; inset: 0; inline-size: 100%; block-size: 100%; }
  .unknown::after { content: ""; position: absolute; inset-block: 0; inline-size: 22%; background: var(--flight); border-radius: 2px; }
  @media (prefers-reduced-motion: no-preference) {
    .unknown::after { animation: sweep 1.4s linear infinite; }
    @keyframes sweep { from { transform: translateX(-100%); } to { transform: translateX(460%); } }
  }
</style>
