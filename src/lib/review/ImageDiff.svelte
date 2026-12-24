<script lang="ts">
  // Two versions of an image (U61): side by side, one faded over the other,
  // a swipe between them, or the pixels that differ. The parent makes a new
  // one per file. Images of different sizes are lined up at the top left.
  import type { Api } from "../api";
  import type { Area, ReviewFile } from "../bindings";
  import AreaLayer, { type Mark } from "./AreaLayer.svelte";
  import Icon from "../shell/Icon.svelte";
  import { MAX_PIXELS, pixelDiff, share } from "./pixels";
  import type { ImageMode } from "./prefs";

  let {
    api,
    prId,
    file,
    mode,
    onmode,
    marks = [],
    drawing = false,
    ondrawing,
    onmark,
    onpick,
  }: {
    api: Pick<Api, "reviewImage">;
    prId: string;
    file: ReviewFile;
    mode: ImageMode;
    onmode: (m: ImageMode) => void;
    /** Areas with a comment, and the one being written about. */
    marks?: readonly Mark[];
    drawing?: boolean;
    ondrawing?: (on: boolean) => void;
    onmark?: (a: Area) => void;
    onpick?: (key: string) => void;
  } = $props();

  const LABELS: ReadonlyArray<[ImageMode, string]> = [["side", "Side by side"], ["onion", "Onion"], ["swipe", "Swipe"], ["pixels", "Pixel diff"]];

  interface Side { url: string; bytes: number; img: HTMLImageElement; w: number; h: number }
  type Loaded = Side | { problem: string } | null;
  let before = $state.raw<Loaded | undefined>(undefined);
  let after = $state.raw<Loaded | undefined>(undefined);

  async function load(path: string, blob: string | null | undefined): Promise<Loaded> {
    if (!blob) return null;
    const r = await api.reviewImage(prId, path, blob);
    if (!("ok" in r)) return { problem: "This version could not be read from the clone." };
    if (r.ok === "TooLarge") return { problem: "This version is too large to show." };
    if (r.ok === "Lfs") return { problem: "This version is in Git LFS and is not downloaded. Run git lfs fetch in the clone." };
    const { url, bytes } = r.ok.Data;
    const img = new Image();
    return new Promise((done) => {
      // An SVG without a size of its own reports none in some webviews.
      img.onload = () => done({ url, bytes, img, w: img.naturalWidth || 300, h: img.naturalHeight || 150 });
      img.onerror = () => done({ problem: "This version is not an image the app can draw." });
      img.src = url;
    });
  }
  $effect(() => {
    let live = true;
    void load(file.old_path ?? file.path, file.old_blob).then((s) => { if (live) before = s; });
    void load(file.path, file.new_blob).then((s) => { if (live) after = s; });
    return () => { live = false; };
  });

  const side = (s: Loaded | undefined) => (s && "url" in s ? s : null);
  const a = $derived(side(before));
  const b = $derived(side(after));
  const pair = $derived(a && b ? { a, b, w: Math.max(a.w, b.w), h: Math.max(a.h, b.h) } : null);
  /** With one version only there is nothing to lay over each other. */
  const shown = $derived<ImageMode>(pair ? mode : "side");

  let zoom = $state<"fit" | 1 | 4>("fit");
  let room = $state(0);
  const scale = $derived.by(() => {
    if (zoom !== "fit") return zoom;
    const w = Math.max(a?.w ?? 1, b?.w ?? 1);
    const have = shown === "side" && a && b ? (room - 16) / 2 : room;
    return have > 0 ? Math.min(1, have / w) : 1;
  });

  let opacity = $state(50);
  let swipe = $state(50);
  let tolerance = $state(5);
  let stage: HTMLElement | undefined = $state();
  function drag(e: PointerEvent) {
    if (drawing || shown !== "swipe" || !stage || e.buttons === 0) return;
    const r = stage.getBoundingClientRect();
    if (r.width > 0) swipe = Math.round(Math.max(0, Math.min(1, (e.clientX - r.left) / r.width)) * 1000) / 10;
  }

  let canvas: HTMLCanvasElement | undefined = $state();
  let result = $state.raw<{ changed: number; total: number } | { problem: string } | null>(null);
  /** Both images as pixels on one common size; read once per pair. */
  type Pixels = { a: Uint8ClampedArray; b: Uint8ClampedArray; w: number; h: number };
  const pixels = $derived.by((): Pixels | { problem: string } | null => {
    if (shown !== "pixels" || !pair) return null;
    if (pair.w * pair.h > MAX_PIXELS) return { problem: "These images are too large to compare pixel by pixel." };
    const read = (s: Side) => {
      const c = document.createElement("canvas");
      c.width = pair.w;
      c.height = pair.h;
      const g = c.getContext("2d", { willReadFrequently: true });
      if (!g) throw new Error("no canvas");
      g.drawImage(s.img, 0, 0, s.w, s.h);
      return g.getImageData(0, 0, pair.w, pair.h).data;
    };
    try {
      return { a: read(pair.a), b: read(pair.b), w: pair.w, h: pair.h };
    } catch {
      return { problem: "The pixels of this image cannot be read here. The other views still work." };
    }
  });
  $effect(() => {
    if (!pixels) return;
    if ("problem" in pixels) {
      result = { problem: pixels.problem };
      return;
    }
    if (!canvas) return;
    const d = pixelDiff(pixels.a, pixels.b, tolerance / 100);
    canvas.width = pixels.w;
    canvas.height = pixels.h;
    canvas.getContext("2d")?.putImageData(new ImageData(d.out, pixels.w, pixels.h), 0, 0);
    result = { changed: d.changed, total: pixels.w * pixels.h };
  });

  const size = (n: number) => (n < 1024 ? `${n} B` : n < 1024 * 1024 ? `${(n / 1024).toFixed(1)} KB` : `${(n / 1024 / 1024).toFixed(1)} MB`);
  const box = (s: { w: number; h: number }) => `width:${s.w * scale}px;height:${s.h * scale}px`;
</script>

{#snippet layer(s: { w: number; h: number }, old: boolean)}
  {#if marks.length || drawing}
    <AreaLayer {marks} {old} width={s.w} height={s.h} {drawing} onmark={(a) => onmark?.(a)} onpick={(k) => onpick?.(k)} />
  {/if}
{/snippet}
{#snippet picture(label: string, s: Loaded | undefined, cls: string)}
  {#if s !== null}
    <figure>
      <figcaption>
        <strong class={cls}>{label}</strong>
        {#if s && "url" in s}<span data-testid="image-size">{s.w} × {s.h} · {size(s.bytes)}</span>{/if}
      </figcaption>
      {#if s === undefined}
        <p class="info">Loading…</p>
      {:else if "problem" in s}
        <p class="info" role="status">{s.problem}</p>
      {:else}
        <div class="frame" style={box(s)}>
          <img class="check" class:sharp={scale > 1} src={s.url} alt="{label} version of {file.path}" style={box(s)} />
          {@render layer(s, cls === "del")}
        </div>
      {/if}
    </figure>
  {/if}
{/snippet}

<div class="images" data-testid="image-diff" data-mode={shown}>
  <div class="bar">
    <div class="seg" role="group" aria-label="Compare images">
      {#each LABELS as [id, label], i (id)}
        <button type="button" aria-pressed={shown === id} disabled={!pair && id !== "side"} title={pair ? `${label} (${i + 1})` : "Needs both versions"} onclick={() => onmode(id)}>{label}</button>
      {/each}
    </div>
    <div class="seg" role="group" aria-label="Zoom">
      {#each [["fit", "Fit"], [1, "100%"], [4, "400%"]] as const as [z, label] (z)}
        <button type="button" aria-pressed={zoom === z} onclick={() => (zoom = z)}>{label}</button>
      {/each}
    </div>
    {#if onmark && (a || b)}
      <button type="button" class="btn sm" aria-pressed={drawing} data-testid="mark-area" title="Draw a box on the image and comment on it (c)" onclick={() => ondrawing?.(!drawing)}><Icon name="plus" size={13} />{drawing ? "Draw a box on the image" : "Mark an area"}</button>
    {/if}
    {#if shown === "onion"}
      <label>Before <input type="range" min="0" max="100" bind:value={opacity} aria-label="How much of the new version shows" /> After</label>
    {:else if shown === "swipe"}
      <label>Before <input type="range" min="0" max="100" step="0.1" bind:value={swipe} aria-label="Where the new version starts" /> After</label>
    {:else if shown === "pixels"}
      <label>Ignore up to <input type="range" min="0" max="50" bind:value={tolerance} aria-label="Colour difference to ignore, in percent" /> {tolerance}%</label>
      {#if result && "changed" in result}
        <span class="verdict" role="status" data-testid="pixel-result">
          {result.changed === 0 ? "No pixels differ" : `${result.changed.toLocaleString()} pixels differ (${share(result.changed, result.total)})`}
        </span>
      {/if}
    {/if}
  </div>
  {#if pair && (pair.a.w !== pair.b.w || pair.a.h !== pair.b.h)}
    <p class="info" data-testid="image-resized">The size changed from {pair.a.w} × {pair.a.h} to {pair.b.w} × {pair.b.h}.</p>
  {/if}

  <div class="room" bind:clientWidth={room}>
    {#if shown === "side" || !pair}
      <div class="sides">
        {@render picture(before === null ? "" : "Before", before, "del")}
        {@render picture(after === null ? "" : "After", after, "add")}
      </div>
    {:else if shown === "pixels"}
      {#if result && "problem" in result}
        <p class="info" role="status">{result.problem}</p>
      {:else}
        <div class="frame" style={box(pair)}>
        <canvas class="plain" class:sharp={scale > 1} bind:this={canvas} style={box(pair)} aria-label="Differing pixels in pink over the faded new version"></canvas>
        <div class="over" style={box(pair.b)}>{@render layer(pair.b, false)}</div>
        </div>
      {/if}
    {:else}
      <!-- svelte-ignore a11y_no_static_element_interactions : the slider above does the same by keyboard -->
      <div class="stage check" class:swiping={shown === "swipe"} bind:this={stage} style={box(pair)} data-testid="image-stage" onpointerdown={drag} onpointermove={drag}>
        <div class="layers" class:fade={shown === "onion"}>
          <img class:sharp={scale > 1} src={pair.a.url} alt="Before version of {file.path}" draggable="false"
            style="{box(pair.a)};{shown === 'swipe' ? `clip-path:inset(0 ${pair.a.w * scale - (pair.w * scale * swipe) / 100}px 0 0)` : `opacity:${1 - opacity / 100}`}" />
          <img class:sharp={scale > 1} src={pair.b.url} alt="After version of {file.path}" draggable="false"
            style="{box(pair.b)};{shown === 'swipe' ? `clip-path:inset(0 0 0 ${(pair.w * scale * swipe) / 100}px)` : `opacity:${opacity / 100}`}" />
        </div>
        {#if shown === "swipe"}<span class="line" style="left:{swipe}%"></span>{/if}
        <div class="over" style={box(pair.b)}>{@render layer(pair.b, false)}</div>
      </div>
    {/if}
  </div>
</div>

<style>
  .images { padding: var(--s-4); }
  .bar { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-3); margin-bottom: var(--s-3); }
  .bar label { display: inline-flex; align-items: center; gap: var(--s-2); color: var(--text-2); }
  .bar input { accent-color: var(--primary); width: 160px; }
  .verdict { font: var(--t-chip); }
  .room { overflow: auto; }
  .sides { display: flex; flex-wrap: nowrap; gap: var(--s-4); align-items: flex-start; }
  figure { margin: 0; }
  figcaption { display: flex; gap: var(--s-2); margin-bottom: var(--s-2); color: var(--muted); }
  .add { color: var(--ok-fg); }
  .del { color: var(--fail-fg); }
  .info { margin: 0 0 var(--s-3); color: var(--muted); }
  img, canvas { display: block; max-width: none; }
  .sharp { image-rendering: pixelated; }
  /* A checkerboard behind transparent parts. */
  .check { background: repeating-conic-gradient(var(--hover) 0% 25%, var(--surface) 0% 50%) 0 0 / 16px 16px; outline: 1px solid var(--border); outline-offset: 0; }
  .plain { background: var(--surface); outline: 1px solid var(--border); }
  .frame { position: relative; }
  .over { position: absolute; top: 0; left: 0; pointer-events: none; }
  .btn[aria-pressed="true"] { border-color: var(--needs); background: var(--sel); }
  .stage { position: relative; touch-action: none; user-select: none; -webkit-user-select: none; }
  .stage img { position: absolute; top: 0; left: 0; }
  /* A true crossfade: where both versions agree, nothing changes with the slider. */
  .layers { position: absolute; inset: 0; isolation: isolate; }
  .fade img + img { mix-blend-mode: plus-lighter; }
  .swiping { cursor: ew-resize; }
  .line { position: absolute; top: 0; bottom: 0; width: 2px; margin-left: -1px; background: var(--needs); pointer-events: none; }
  .line::after { content: ""; position: absolute; top: 50%; left: 50%; width: 14px; height: 14px; border-radius: 50%; transform: translate(-50%, -50%); background: var(--needs); border: 2px solid var(--surface); }
</style>
