<script lang="ts">
  // The marked areas over one version of an image, and drawing a new one with
  // the pointer (U64). Fills its positioned parent, which has the image's size.
  import type { Area } from "../bindings";
  import { dragged } from "./anchor";

  export interface Mark { key: string; n: number | null; area: Area }

  let {
    marks,
    old,
    width,
    height,
    drawing,
    onmark,
    onpick,
  }: {
    marks: readonly Mark[];
    old: boolean;
    /** The image's own size in pixels. */
    width: number;
    height: number;
    drawing: boolean;
    onmark: (a: Area) => void;
    onpick: (key: string) => void;
  } = $props();

  // An area belongs to this image only when it was drawn on one of its size.
  const mine = $derived(marks.filter((m) => m.area.old === old && m.area.image_width === width && m.area.image_height === height));
  const style = (a: Pick<Area, "x" | "y" | "width" | "height">) =>
    `left:${(a.x / width) * 100}%;top:${(a.y / height) * 100}%;width:${(a.width / width) * 100}%;height:${(a.height / height) * 100}%`;

  let el: HTMLElement | undefined = $state();
  let from = $state<[number, number] | null>(null);
  let to = $state<[number, number]>([0, 0]);
  const point = (e: PointerEvent): [number, number] => {
    const r = el!.getBoundingClientRect();
    return [((e.clientX - r.left) / (r.width || 1)) * width, ((e.clientY - r.top) / (r.height || 1)) * height];
  };
  /** Four pixels on screen: less is a click, not an area. */
  const least = () => (4 * width) / (el?.getBoundingClientRect().width || width);
  const box = $derived(from ? dragged(from, to, width, height, 0) : null);

  function down(e: PointerEvent) {
    if (!drawing || e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    el?.setPointerCapture?.(e.pointerId);
    from = to = point(e);
  }
  function up(e: PointerEvent) {
    if (!from) return;
    const b = dragged(from, point(e), width, height, least());
    from = null;
    if (b) onmark({ old, ...b, image_width: width, image_height: height });
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions : by keyboard, a comment on the whole file says the same in words -->
<div class="layer" class:drawing bind:this={el} data-testid="area-layer" data-old={old}
  onpointerdown={down} onpointermove={(e) => { if (from) to = point(e); }} onpointerup={up} onpointercancel={() => (from = null)}>
  {#each mine as m (m.key)}
    {#if m.n === null}
      <span class="box new" style={style(m.area)}></span>
    {:else}
      <button type="button" class="box" style={style(m.area)} data-testid="area" aria-label="Show comment {m.n}" onclick={() => onpick(m.key)}><span class="n">{m.n}</span></button>
    {/if}
  {/each}
  {#if box}<span class="box new" style={style(box)}></span>{/if}
</div>

<style>
  .layer { position: absolute; inset: 0; pointer-events: none; }
  .drawing { pointer-events: auto; cursor: crosshair; touch-action: none; }
  /* A light line inside a dark one shows on any picture. */
  .box { position: absolute; padding: 0; border: 2px solid var(--needs); outline: 1px solid var(--surface); outline-offset: 0; border-radius: 2px; background: none; pointer-events: auto; cursor: pointer; }
  .drawing .box { pointer-events: none; }
  .new { border-style: dashed; pointer-events: none; }
  .n { position: absolute; top: -10px; left: -10px; min-width: 18px; height: 18px; padding: 0 4px; border-radius: var(--r-pill); background: var(--needs); color: var(--on-primary); font: var(--t-label); line-height: 18px; text-align: center; }
</style>
