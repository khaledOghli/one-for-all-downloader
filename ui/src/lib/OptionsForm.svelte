<script lang="ts">
  import { bytes, clock, parseClock, quality } from "./format";
  import FolderField from "./FolderField.svelte";
  import { app } from "./state.svelte";
  import EditForm from "./EditForm.svelte";
  import Trim from "./Trim.svelte";
  import type { AudioFormat, Container, MediaInfo, Options } from "./types";

  let { options = $bindable(), media = null, local = false, simple = false, group = false, pictures = false, bare = false, editing = false }: { options: Options; media?: Pick<MediaInfo, "duration" | "qualities" | "subtitles" | "chapters" | "hasVideo" | "audioLanguages" | "preview"> | null; local?: boolean; simple?: boolean; group?: boolean; /** The files are pictures. */ pictures?: boolean; /** The task is chosen already. */ bare?: boolean; editing?: boolean } = $props();

  const uid = $props.id();
  const containers: [Container, string][] = [["mp4", "MP4"], ["mkv", "MKV"], ["mov", "MOV"], ["webm", "WebM"], ["avi", "AVI"], ["original", "Original"]];
  const audio: [AudioFormat, string][] = [["mp3", "MP3"], ["m4a", "M4A"], ["opus", "Opus"], ["flac", "FLAC"], ["wav", "WAV"], ["aac", "AAC"], ["alac", "Apple Lossless"], ["aiff", "AIFF"], ["wma", "WMA"], ["ogg", "Ogg Vorbis"], ["ac3", "Dolby AC-3"], ["m4b", "Audiobook (M4B)"], ["m4r", "iPhone ringtone"], ["original", "Original"]];
  const lossless = ["flac", "alac", "wav", "aiff", "original"];
  const heights = $derived(
    media?.qualities.length
      ? media.qualities.map((q) => ({ h: q.height, label: quality(q.height), note: [q.fps > 30 ? `${q.fps} fps` : "", q.hdr ? "HDR" : "", q.size ? bytes(q.size) : ""].filter(Boolean).join(", ") }))
      : [2160, 1440, 1080, 720, 480, 360].map((h) => ({ h, label: quality(h), note: "" })),
  );
  type Kind = "video" | "compress" | "audio" | "gif" | "image" | "text" | "pdf";
  const kinds = $derived<Kind[]>(pictures ? ["image", "pdf", "video"] : media && !media.hasVideo ? ["audio", ...(local || simple ? [] : ["text" as const])] : simple ? ["video", "compress", "audio", "text"] : ["video", "compress", "audio", "gif", "image", "text"]);
  const levels = [["light", "Light", "no visible change"], ["balanced", "Balanced", "looks the same"], ["strong", "Strong", "a little softer"], ["smallest", "Smallest", "fine on a phone"]] as const;
  const stored = [["auto", "H.265", "Plays on devices from about 2017 on."], ["av1", "AV1, smallest", "Macs and iPhones play it only from 2023 on."], ["h264", "H.264, oldest devices", "Larger, but plays on anything."]] as const;
  const codecs = [["auto", "Plays everywhere (H.264)"], ["h265", "Half the size (H.265)"], ["av1", "Smallest (AV1)"]] as const;
  /** What most people come for, in one tap. */
  const presets = [
    { name: "Best", note: "highest quality", on: () => ({ output: { type: "video", container: "mp4", maxHeight: null, compatible: true, codec: "auto" }, maxMb: null }) },
    { name: "Phone", note: "720p", on: () => ({ output: { type: "video", container: "mp4", maxHeight: 720, compatible: true, codec: "auto" }, maxMb: null }) },
    { name: "Share", note: "under 10 MB", on: () => ({ output: { type: "compress", level: "balanced", codec: "auto", everywhere: false, fast: false }, maxMb: 10 }) },
    { name: "Music", note: "MP3", on: () => ({ output: { type: "audio", format: "mp3", bitrate: null }, maxMb: null }) },
  ] as const;
  const same = (p: (typeof presets)[number]) => {
    const want = p.on();
    return JSON.stringify(want.output) === JSON.stringify(options.output) && (want.maxMb ?? null) === (options.maxMb ?? null);
  };
  function use(p: (typeof presets)[number]) {
    Object.assign(options, structuredClone(p.on()) as Partial<Options>);
  }
  const names = $derived<Record<Kind, string>>({ video: pictures ? "Slide show" : "Video", compress: "Smaller", audio: "Sound", gif: "GIF", image: pictures ? "Pictures" : "Picture", text: "Text", pdf: "PDF" });
  const end = $derived(media?.duration ?? 0);

  function pick(kind: Kind) {
    if (options.output.type === kind) return;
    if (kind !== "video" && kind !== "compress") options.maxMb = null;
    if (kind === "video") options.output = { type: "video", container: "mp4", maxHeight: null, compatible: true, codec: "auto" };
    else if (kind === "compress") options.output = { type: "compress", level: "balanced", codec: "auto", everywhere: false, fast: false };
    else if (kind === "audio") options.output = { type: "audio", format: "mp3", bitrate: null };
    else if (kind === "gif") options.output = { type: "gif", start: 0, end: Math.min(5, end || 5), fps: 15, width: 480, repeat: true, webp: false };
    else if (kind === "image") options.output = { type: "image", format: "jpg", at: 0, every: 0, sheet: false, width: 0 };
    else if (kind === "text") options.output = { type: "text", timed: false };
    else options.output = { type: "pdf" };
  }
  const how = (o: Extract<Options["output"], { type: "image" }>) => (o.sheet ? "sheet" : o.every > 0 ? "every" : "one");
  function setHow(o: Extract<Options["output"], { type: "image" }>, v: string) {
    o.sheet = v === "sheet";
    o.every = v === "every" ? 5 : 0;
  }
  $effect(() => {
    if (!kinds.includes(options.output.type as Kind) && options.output.type !== "file") pick(kinds[0]!);
  });

  function setTime(text: string, set: (n: number) => void, input: HTMLInputElement) {
    const n = parseClock(text);
    input.setAttribute("aria-invalid", String(n === null));
    if (n !== null) set(n);
  }
  function toggleSub(lang: string, on: boolean) {
    options.subtitles = on ? [...options.subtitles, lang] : options.subtitles.filter((l) => l !== lang);
    options.autoSubtitles = options.subtitles.some((l) => media?.subtitles.find((s) => s.lang === l)?.auto);
  }
  const tagFields = [["title", "Title"], ["artist", "Artist"], ["album", "Album"], ["albumArtist", "Album artist"], ["genre", "Genre"], ["track", "Track number"], ["year", "Year"]] as const;
  /** For lists, where nobody knows yet which languages there are. */
  const common = [["en", "English"], ["ar", "Arabic"], ["es", "Spanish"], ["fr", "French"], ["de", "German"], ["pt", "Portuguese"], ["it", "Italian"], ["tr", "Turkish"], ["ru", "Russian"], ["hi", "Hindi"], ["ja", "Japanese"], ["ko", "Korean"], ["zh-Hans", "Chinese"]] as const;
  const language = (code: string) => { try { return new Intl.DisplayNames([], { type: "language" }).of(code) ?? code; } catch { return code; } };
  let subFilter = $state("");
  const subs = $derived((media?.subtitles ?? []).filter((s) => !subFilter || `${s.name} ${s.lang}`.toLowerCase().includes(subFilter.toLowerCase())).slice(0, 60));
</script>

<div class="stack">
  {#if (!media || media.hasVideo) && !pictures && !bare}
    <div class="presets" role="group" aria-label="Presets">
      {#each presets as p (p.name)}
        <button type="button" aria-pressed={same(p)} onclick={() => use(p)}><strong>{p.name}</strong><span class="small">{p.note}</span></button>
      {/each}
    </div>
  {/if}
  {#if kinds.length > 1 && !bare}
    <fieldset class="seg">
      <legend class="sr">Save as</legend>
      {#each kinds as k (k)}
        <label><input type="radio" name="{uid}-kind" checked={options.output.type === k} onchange={() => pick(k)} /><span>{names[k]}</span></label>
      {/each}
    </fieldset>
  {/if}

  {#if options.output.type === "video"}
    {@const o = options.output}
    {#if media?.qualities.length}
      <fieldset class="ladder">
        <legend class="label">Quality</legend>
        {#each [{ h: null, label: "Best", note: `up to ${heights[0]?.label}` }, ...heights] as q (q.h)}
          <label><input type="radio" name="{uid}-q" checked={o.maxHeight === q.h} onchange={() => (o.maxHeight = q.h)} /><span><strong>{q.label}</strong><small class="fig">{q.note || " "}</small></span></label>
        {/each}
      </fieldset>
    {/if}
    <div class="two">
      {#if !media?.qualities.length}
      <label class="field"><span>Quality</span>
        <select value={String(o.maxHeight ?? "")} onchange={(e) => (o.maxHeight = Number(e.currentTarget.value) || null)}>
          <option value="">{local ? "Same as the file" : "Best available"}</option>
          {#each heights as q (q.h)}<option value={String(q.h)}>{q.label}{q.note ? ` (${q.note})` : ""}</option>{/each}
          {#if o.maxHeight && !heights.some((q) => q.h === o.maxHeight)}<option value={String(o.maxHeight)}>Up to {quality(o.maxHeight)}</option>{/if}
        </select>
      </label>
      {/if}
      <label class="field"><span>Format</span>
        <select bind:value={o.container}>{#each containers as [v, n] (v)}<option value={v}>{n}</option>{/each}</select>
      </label>
      {#if o.container !== "original" && o.container !== "avi" && (o.compatible || o.codec !== "auto")}
      <label class="field"><span>Stored as</span><select bind:value={o.codec}>{#each codecs.filter(([v]) => (o.container === "mov" ? v !== "av1" : o.container === "webm" ? v !== "h265" : true)) as [v, n] (v)}<option value={v}>{o.container === "webm" && v === "auto" ? "Usual (VP9)" : n}</option>{/each}</select>{#if o.codec === "av1"}<small>For devices from about 2021 on.</small>{:else if o.codec === "h265"}<small>For devices from about 2017 on.</small>{/if}</label>
      {/if}
    </div>
    {#if (o.container === "mp4" || o.container === "mov" || o.container === "mkv") && o.codec === "auto"}
      <label class="check"><input type="checkbox" bind:checked={o.compatible} /><span>Play on every device</span><small>{o.compatible ? "Converts to H.264 and AAC when needed, so it opens in QuickTime, on phones and on TVs." : "Keeps the original codec. QuickTime and some phones and TVs may not open it."}</small></label>
    {/if}
  {:else if options.output.type === "compress"}
    {@const o = options.output}
    <fieldset class="ladder" disabled={!!options.maxMb}>
      <legend class="label">How small</legend>
      {#each levels as [v, n, note] (v)}
        <label><input type="radio" name="{uid}-level" checked={o.level === v} onchange={() => (o.level = v)} /><span><strong>{n}</strong><small class="fig">{note}</small></span></label>
      {/each}
    </fieldset>
    <div class="two">
      <label class="field"><span>Make it fit</span>
        <select value={String(options.maxMb ?? "")} onchange={(e) => (options.maxMb = Number(e.currentTarget.value) || null)}>
          <option value="">No size limit</option>
          {#each [8, 10, 16, 25, 50, 100, 500] as mb (mb)}<option value={String(mb)}>Under {mb} MB</option>{/each}
        </select>
      </label>
      <label class="field"><span>Stored as</span>
        <select value={o.everywhere ? "h264" : o.codec === "av1" ? "av1" : "auto"} onchange={(e) => { const v = e.currentTarget.value; o.everywhere = v === "h264"; o.codec = v === "av1" ? "av1" : "auto"; }}>
          {#each stored as [v, n] (v)}<option value={v}>{n}</option>{/each}
        </select>
        <small>{stored.find(([v]) => v === (o.everywhere ? "h264" : o.codec === "av1" ? "av1" : "auto"))?.[2]}</small>
      </label>
    </div>
    {#if !options.maxMb && !o.everywhere && o.codec !== "av1"}
      <label class="check"><input type="checkbox" bind:checked={o.fast} /><span>Use the graphics chip</span><small>Many times faster, for big recordings from phones and cameras. Files come out about twice as large, so it saves little on videos from websites.</small></label>
    {/if}
    <p class="small muted">{options.maxMb ? "Picks the resolution that looks best at that size, then makes the file land on it." : "Tries a few moments from across the video and measures how they look, so each video gets just the compression it can take."}</p>
  {:else if options.output.type === "audio"}
    {@const o = options.output}
    <div class="two">
      <label class="field"><span>Format</span>
        <select bind:value={o.format}>{#each audio as [v, n] (v)}<option value={v}>{n}</option>{/each}</select>
      </label>
      <label class="field"><span>Quality</span>
        <select disabled={lossless.includes(o.format)} value={String(lossless.includes(o.format) ? "" : (o.bitrate ?? ""))} onchange={(e) => (o.bitrate = Number(e.currentTarget.value) || null)}>
          <option value="">{lossless.includes(o.format) ? "Nothing lost" : "Best"}</option>
          {#each [320, 256, 192, 128, 96] as b (b)}<option value={String(b)}>{b} kbps</option>{/each}
        </select>
      </label>
    </div>
  {:else if options.output.type === "gif"}
    {@const o = options.output}
    <div class="two">
      <label class="field"><span>Start</span><input type="text" inputmode="numeric" value={clock(o.start)} oninput={(e) => setTime(e.currentTarget.value, (n) => (o.start = n), e.currentTarget)} /></label>
      <label class="field"><span>End</span><input type="text" inputmode="numeric" value={clock(o.end)} oninput={(e) => setTime(e.currentTarget.value, (n) => (o.end = n), e.currentTarget)} /></label>
      <label class="field"><span>Width</span><select bind:value={o.width}>{#each [320, 400, 480, 640, 960, 1280] as w (w)}<option value={w}>{w} px</option>{/each}<option value={0}>Original</option></select></label>
      <label class="field"><span>Smoothness</span><select bind:value={o.fps}>{#each [5, 8, 10, 15, 20, 24, 30, 50] as f (f)}<option value={f}>{f} fps</option>{/each}</select></label>
    </div>
    <label class="check"><input type="checkbox" bind:checked={o.repeat} /><span>Loop forever</span></label>
    <label class="check"><input type="checkbox" bind:checked={o.webp} /><span>As moving WebP</span><small>About a third of the size and more colours. Some older apps only take GIF.</small></label>
  {:else if options.output.type === "image"}
    {@const o = options.output}
    <div class="two">
      {#if !pictures}
        <label class="field"><span>Which</span><select value={how(o)} onchange={(e) => setHow(o, e.currentTarget.value)}><option value="one">One moment</option><option value="every">One every few seconds</option><option value="sheet">An overview on one page</option></select></label>
        {#if how(o) === "one"}<label class="field"><span>Moment</span><input type="text" inputmode="numeric" value={clock(o.at)} oninput={(e) => setTime(e.currentTarget.value, (n) => (o.at = n), e.currentTarget)} /></label>{/if}
        {#if how(o) === "every"}<label class="field"><span>One every</span><select bind:value={o.every}>{#each [0.5, 1, 2, 5, 10, 30, 60, 300] as n (n)}<option value={n}>{n < 60 ? `${n} s` : `${n / 60} min`}</option>{/each}</select></label>{/if}
      {/if}
      <label class="field"><span>Format</span><select bind:value={o.format}><option value="jpg">JPG</option><option value="png">PNG</option><option value="webp">WebP</option><option value="avif">AVIF</option></select></label>
      <label class="field"><span>Width</span><select bind:value={o.width}><option value={0}>As it is</option>{#each [320, 640, 1080, 1280, 1920, 2560, 3840] as w (w)}<option value={w}>{w} px</option>{/each}</select></label>
    </div>
  {:else if options.output.type === "text"}
    {@const o = options.output}
    <label class="field"><span>As</span><select value={String(o.timed)} onchange={(e) => (o.timed = e.currentTarget.value === "true")}><option value="false">Plain text, to read</option><option value="true">Subtitles with times (SRT)</option></select></label>
    <p class="small muted">{local ? "Takes the subtitles out of the file. It does not listen to the sound." : "Takes the site’s own or automatic subtitles. Choose the language below, or get the original one."}</p>
  {:else if options.output.type === "pdf"}
    <p class="small muted">Each picture becomes a page, in the order of the list.</p>
  {/if}

  {#if (options.output.type === "video" || options.output.type === "audio") && !simple}
    <EditForm bind:options start={editing} audioOnly={options.output.type === "audio"} subtitles={local || (options.subtitles.length > 0)} />
  {/if}

  {#if options.output.type !== "gif" && options.output.type !== "pdf"}
    <details>
      <summary>More options</summary>
      <div class="stack more">
        {#if options.output.type === "video" && options.output.container !== "original"}
          <label class="field"><span>Make it fit</span>
            <select value={String(options.maxMb ?? "")} onchange={(e) => (options.maxMb = Number(e.currentTarget.value) || null)}>
              <option value="">No size limit</option>
              {#each [8, 10, 16, 25, 50, 100, 500] as mb (mb)}<option value={String(mb)}>Under {mb} MB</option>{/each}
            </select>
          </label>
        {/if}
        {#if options.output.type === "video" || options.output.type === "audio"}
        <label class="field"><span>Split into parts</span>
          <select bind:value={options.splitEvery}><option value={0}>One file</option>{#each [1, 5, 10, 15, 20, 30, 60, 120] as m (m)}<option value={m}>A new file every {m === 1 ? "minute" : m < 60 ? `${m} minutes` : m === 60 ? "hour" : "2 hours"}</option>{/each}</select>
        </label>
        <label class="check"><input type="checkbox" bind:checked={options.normalize} /><span>Even out the loudness</span><small>Quiet and loud recordings end up equally loud.</small></label>
        {/if}
        {#if !simple}
          <label class="field"><span>File name</span><input type="text" placeholder="Same as the title" value={options.filename ?? ""} oninput={(e) => (options.filename = e.currentTarget.value || null)} /></label>
          {#if app.info && !app.info.hosted && !app.info.remote}<FolderField label="Save to" bind:value={options.folder} fallback={app.settings?.downloadDir ?? ""} />{/if}
          <Trim bind:clips={options.clips} duration={media?.duration} preview={media?.preview} chapters={media?.chapters ?? []} />
          {#if media && media.audioLanguages.length > 1}
            <label class="field"><span>Spoken language</span>
              <select value={options.audioLanguage ?? ""} onchange={(e) => (options.audioLanguage = e.currentTarget.value || null)}>
                <option value="">Original</option>
                {#each media.audioLanguages as l (l)}<option value={l}>{language(l)}</option>{/each}
              </select>
            </label>
          {/if}
          {#if !local && media?.subtitles.length}
            <fieldset class="field">
              <legend class="label">Subtitles</legend>
              {#if media.subtitles.length > 12}<input type="text" aria-label="Find a language" placeholder="Find a language" bind:value={subFilter} />{/if}
              <div class="subs">
                {#each subs as s (s.lang)}
                  <label class="check"><input type="checkbox" checked={options.subtitles.includes(s.lang)} onchange={(e) => toggleSub(s.lang, e.currentTarget.checked)} /><span class="cut">{s.name}{s.auto ? " (automatic)" : ""}</span></label>
                {/each}
              </div>
              {#if options.output.type === "video"}<label class="check"><input type="checkbox" bind:checked={options.embedSubtitles} /><span>Put subtitles inside the video</span></label>{/if}
            </fieldset>
          {/if}
        {/if}
        {#if simple}
          <fieldset class="field">
            <legend class="label">Subtitles, where there are any</legend>
            <div class="subs">
              {#each common as [code, name] (code)}
                <label class="check"><input type="checkbox" checked={options.subtitles.includes(code)} onchange={(e) => (options.subtitles = e.currentTarget.checked ? [...options.subtitles, code] : options.subtitles.filter((l) => l !== code))} /><span>{name}</span></label>
              {/each}
            </div>
            {#if options.subtitles.length}
              <label class="check"><input type="checkbox" bind:checked={options.autoSubtitles} /><span>Use automatic ones if there are no others</span></label>
              {#if options.output.type === "video"}<label class="check"><input type="checkbox" bind:checked={options.embedSubtitles} /><span>Put subtitles inside the video</span></label>{/if}
            {/if}
          </fieldset>
        {/if}
        {#if !simple || group}
          <details>
            <summary>Own tags</summary>
            <p class="small muted">Replace what the site says. Leave empty to keep it.</p>
            <div class="two">
              {#each tagFields.filter(([k]) => !group || (k !== "title" && k !== "track")) as [k, name] (k)}
                <label class="field"><span>{name}</span><input type="text" bind:value={options.tags[k]} /></label>
              {/each}
            </div>
          </details>
        {/if}
        {#if !local}
          <div>
            {#if simple}<label class="check"><input type="checkbox" bind:checked={options.splitChapters} /><span>Also save each chapter as a file</span></label>{/if}
            {#if media?.chapters.length && !options.clips.length}
              <label class="check"><input type="checkbox" bind:checked={options.splitChapters} /><span>Also save each of the {media.chapters.length} chapters as a file</span></label>
            {/if}
            <label class="check"><input type="checkbox" bind:checked={options.skipSponsors} /><span>Cut out sponsor segments</span><small>YouTube only, using the SponsorBlock community list.</small></label>
            <label class="check"><input type="checkbox" bind:checked={options.embedMetadata} /><span>Add title, artist and chapters to the file</span></label>
            <label class="check"><input type="checkbox" bind:checked={options.embedThumbnail} /><span>Add the cover picture to the file</span></label>
            <label class="check"><input type="checkbox" bind:checked={options.saveThumbnail} /><span>Save the cover as a separate picture</span></label>
          </div>
        {/if}
      </div>
    </details>
  {/if}
</div>

<style>
  .presets { display: grid; grid-template-columns: repeat(auto-fit, minmax(108px, 1fr)); gap: 8px; }
  .presets button { display: grid; justify-items: start; padding: 9px 13px; min-block-size: 58px; text-align: start; border: 1px solid var(--line); border-radius: var(--r-s); background: none; line-height: 1.3; transition: transform 140ms var(--out), border-color 160ms, background-color 160ms; }
  .presets button:active { transform: scale(0.97); }
  .presets span { color: var(--muted); }
  .presets [aria-pressed="true"] { background: var(--tint); border-color: var(--stored); color: var(--stored); }
  .presets [aria-pressed="true"] span { color: inherit; }
  @media (hover: hover) { .presets button:hover { border-color: var(--edge); } }
  .ladder { display: grid; grid-template-columns: repeat(auto-fill, minmax(124px, 1fr)); gap: 8px; }
  .ladder legend { padding-block-end: 8px; }
  .ladder label { position: relative; }
  .ladder input { position: absolute; inset: 0; margin: 0; opacity: 0; cursor: pointer; }
  .ladder label > span { display: grid; padding: 7px 13px; min-block-size: 54px; align-content: center; border: 1px solid var(--line); border-radius: var(--r-s); line-height: 1.35; transition: border-color 160ms, background-color 160ms; }
  .ladder small { color: var(--muted); font-size: 0.75rem; }
  .ladder input:checked + span { border-color: var(--stored); background: var(--tint); color: var(--stored); }
  .ladder input:checked + span small { color: inherit; }
  .ladder input:focus-visible + span { outline: 2px solid var(--focus); outline-offset: 2px; }
  .two { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 150px), 1fr)); gap: 12px; }
  .more { padding-block-start: 8px; }
  .subs { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(100%, 190px), 1fr)); column-gap: 16px; max-block-size: 220px; overflow-y: auto; overscroll-behavior: contain; }
</style>
