<script lang="ts">
  import text from "../../../docs/PRIVACY.md?raw";

  /** Just enough Markdown for the policy: headings, lists, paragraphs, bold. */
  type Block = { kind: "h1" | "h2" | "p" | "ul"; items: string[] };
  const blocks: Block[] = [];
  for (const raw of text.split(/\n{2,}/)) {
    const lines = raw.trim().split("\n");
    if (!lines[0]) continue;
    if (lines[0].startsWith("# ")) blocks.push({ kind: "h1", items: [lines[0].slice(2)] });
    else if (lines[0].startsWith("## ")) blocks.push({ kind: "h2", items: [lines[0].slice(3)] });
    else if (lines[0].startsWith("- ")) {
      const items: string[] = [];
      for (const l of lines) if (l.startsWith("- ")) items.push(l.slice(2)); else items[items.length - 1] += ` ${l.trim()}`;
      blocks.push({ kind: "ul", items });
    } else blocks.push({ kind: "p", items: [lines.map((l) => l.trim()).join(" ")] });
  }
  /** Bold parts, kept as text: nothing here is HTML. */
  const parts = (s: string) => s.split(/\*\*(.+?)\*\*/).map((t, i) => ({ t, bold: i % 2 === 1 }));
</script>

<article class="policy">
  {#each blocks as b, i (i)}
    {#if b.kind === "h1"}<h2 class="display">{b.items[0]}</h2>
    {:else if b.kind === "h2"}<h3>{b.items[0]}</h3>
    {:else if b.kind === "ul"}<ul>{#each b.items as item, j (j)}<li>{#each parts(item) as p, k (k)}{#if p.bold}<strong>{p.t}</strong>{:else}{p.t}{/if}{/each}</li>{/each}</ul>
    {:else}<p>{#each parts(b.items[0] ?? "") as p, k (k)}{#if p.bold}<strong>{p.t}</strong>{:else}{p.t}{/if}{/each}</p>{/if}
  {/each}
</article>

<style>
  .policy { max-inline-size: 68ch; display: grid; gap: 12px; line-height: 1.6; }
  h3 { margin-block-start: 14px; font-size: 1.0625rem; }
  ul { display: grid; gap: 8px; padding-inline-start: 1.2em; }
</style>
