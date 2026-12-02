<script lang="ts">
  import Icon, { type IconName } from "./Icon.svelte";
  let { src, icon = "media", duration = "" }: { src: string | null; icon?: IconName; duration?: string } = $props();
  let broken = $state<string | null>(null);
</script>

<div class="thumb">
  {#if src && broken !== src}
    <img {src} alt="" loading="lazy" decoding="async" referrerpolicy="no-referrer" onerror={() => (broken = src)} />
  {:else}
    <Icon name={icon} size={24} />
  {/if}
  {#if duration}<span class="fig">{duration}</span>{/if}
</div>

<style>
  .thumb { position: relative; display: grid; place-items: center; overflow: hidden; aspect-ratio: 16/9; inline-size: 100%; background: var(--sunken); color: var(--muted); border-radius: var(--r-s); }
  img { position: absolute; inset: 0; inline-size: 100%; block-size: 100%; object-fit: cover; }
  span { position: absolute; inset-block-end: 5px; inset-inline-end: 5px; padding: 1px 5px; border-radius: 4px; background: rgb(7 20 17 / 0.85); color: #fff; font-size: 0.6875rem; }
</style>
