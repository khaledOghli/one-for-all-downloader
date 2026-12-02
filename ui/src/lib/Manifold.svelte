<!-- The app's mark, drawn large: everything flows into the one field. -->
<script lang="ts">
  let { busy = false }: { busy?: boolean } = $props();
  const sources = ["Video", "Playlists", "Music", "Live", "Channels", "Pictures", "Podcasts", "Documents", "Any page"];
  const W = 900;
  const x = (i: number) => 56 + (i * (W - 112)) / (sources.length - 1);
  const to = (i: number) => W / 2 + (i - (sources.length - 1) / 2) * 13;
</script>

<svg viewBox="0 0 {W} 132" aria-hidden="true" class:busy>
  {#each sources as s, i (s)}
    <text x={x(i)} y="13" text-anchor="middle">{s}</text>
    <path class="strand" pathLength="1" style:--i={Math.abs(i - 4)} d="M{x(i)} 24C{x(i)} 92 {to(i)} 58 {to(i)} 132" />
  {/each}
</svg>

<style>
  svg { inline-size: 100%; block-size: auto; overflow: visible; }
  text { font: 550 13.500px var(--body); fill: var(--muted); }
  .strand { fill: none; stroke: var(--stored); stroke-width: 2; stroke-linecap: round; opacity: 0.55; }
  @media (prefers-reduced-motion: no-preference) {
    .strand { stroke-dasharray: 1; animation: draw 900ms var(--out) both; animation-delay: calc(var(--i) * 55ms); }
    @keyframes draw { from { stroke-dashoffset: 1; } to { stroke-dashoffset: 0; } }
  }
  @media (max-width: 620px) { svg { display: none; } }
</style>
