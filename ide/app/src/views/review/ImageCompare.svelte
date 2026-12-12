<!-- Before and after, side by side, at one viewport at a time. Zoom and pan are shared by both panes: drag to
     pan, wheel to scroll, Ctrl+wheel to zoom at the pointer. Keys (handled by the view): V switches viewport,
     = and - zoom, 0 fits. -->
<script lang="ts">
  import Minus from "@lucide/svelte/icons/minus";
  import Plus from "@lucide/svelte/icons/plus";
  import Monitor from "@lucide/svelte/icons/monitor";
  import Smartphone from "@lucide/svelte/icons/smartphone";
  import ImageOff from "@lucide/svelte/icons/image-off";
  import { reviewSource } from "../taste/source";

  interface Side { label: string; images: string[] }
  interface Props { left: Side; right: Side }
  let { left, right }: Props = $props();

  const VIEWPORTS = [
    { label: "Desktop", px: 1280, icon: Monitor },
    { label: "Phone", px: 390, icon: Smartphone },
  ];
  const count = $derived(Math.max(left.images.length, right.images.length));
  let vp = $state(0);
  let pw = $state(0);
  let ph = $state(0);
  let natural = $state<{ w: number; h: number } | null>(null);
  let s = $state(1);
  let x = $state(0);
  let y = $state(0);
  let fitted = $state(true);

  const fit = $derived(natural && pw ? Math.min(1, pw / natural.w) : 1);

  function clamp() {
    if (!natural) return;
    const iw = natural.w * s, ih = natural.h * s;
    x = iw <= pw ? (pw - iw) / 2 : Math.min(0, Math.max(pw - iw, x));
    y = ih <= ph ? 0 : Math.min(0, Math.max(ph - ih, y));
  }
  function reset() {
    s = fit;
    x = 0;
    y = 0;
    fitted = true;
    clamp();
  }
  $effect(() => {
    // refit when the viewport, the image or the pane size changes, unless the owner zoomed by hand
    void fit;
    void ph;
    if (fitted) reset();
    else clamp();
  });
  function zoomAt(factor: number, cx = pw / 2, cy = ph / 2) {
    const ns = Math.max(fit * 0.5, Math.min(3, s * factor));
    x = cx - ((cx - x) * ns) / s;
    y = cy - ((cy - y) * ns) / s;
    s = ns;
    fitted = false;
    clamp();
  }
  export function zoomIn() { zoomAt(1.25); }
  export function zoomOut() { zoomAt(0.8); }
  export function fitView() { reset(); }
  export function nextViewport() { setVp((vp + 1) % Math.max(1, count)); }
  function setVp(i: number) {
    if (i === vp) return;
    vp = i;
    natural = null;
    fitted = true;
  }

  function wheel(e: WheelEvent) {
    e.preventDefault();
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    if (e.ctrlKey) zoomAt(e.deltaY < 0 ? 1.12 : 1 / 1.12, e.clientX - r.left, e.clientY - r.top);
    else {
      x -= e.shiftKey ? e.deltaY : e.deltaX;
      y -= e.shiftKey ? 0 : e.deltaY;
      clamp();
    }
  }
  let drag = $state<{ px: number; py: number; x: number; y: number } | null>(null);
  function down(e: PointerEvent) {
    if (e.button !== 0) return;
    drag = { px: e.clientX, py: e.clientY, x, y };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function moveP(e: PointerEvent) {
    if (!drag) return;
    x = drag.x + e.clientX - drag.px;
    y = drag.y + e.clientY - drag.py;
    clamp();
  }
  function up() { drag = null; }
  function loaded(e: Event) {
    const img = e.currentTarget as HTMLImageElement;
    if (!natural) natural = { w: img.naturalWidth, h: img.naturalHeight };
  }
  const pct = $derived(Math.round(s * 100));
</script>

<div class="compare">
  <div class="tools">
    {#if count > 1}
      <div class="seg" role="group" aria-label="Viewport">
        {#each VIEWPORTS.slice(0, count) as v, i (v.label)}
          <button type="button" class:on={vp === i} aria-pressed={vp === i} onclick={() => setVp(i)} title="{v.label}, {v.px} px wide (V)">
            <v.icon size={13} strokeWidth={1.75} aria-hidden="true" /> {v.label} <span class="px">{v.px}</span>
          </button>
        {/each}
      </div>
    {/if}
    <span class="hint">Drag to pan, Ctrl+wheel to zoom. Both sides move together.</span>
    <div class="zoom" role="group" aria-label="Zoom">
      <button type="button" aria-label="Zoom out" title="Zoom out (-)" onclick={zoomOut}><Minus size={13} aria-hidden="true" /></button>
      <button type="button" class="pct" aria-label="Fit to width, now {pct}%" title="Fit (0)" onclick={reset}>{fitted ? "Fit" : `${pct}%`}</button>
      <button type="button" aria-label="Zoom in" title="Zoom in (=)" onclick={zoomIn}><Plus size={13} aria-hidden="true" /></button>
    </div>
  </div>
  <div class="panes">
    {#each [left, right] as side, si (si)}
      {@const ref = side.images[vp] ?? side.images[0]}
      {@const url = ref ? reviewSource.imageUrl(ref) : null}
      <figure class="pane">
        <figcaption><span class="tag" class:after={si === 1}>{side.label}</span></figcaption>
        <div
          class="view"
          class:grab={!!drag}
          role="img"
          aria-label="{side.label} at {VIEWPORTS[vp]?.px ?? ''} px"
          bind:clientWidth={pw}
          bind:clientHeight={ph}
          style:height={natural ? `${Math.round(natural.h * fit)}px` : undefined}
          onwheel={wheel}
          onpointerdown={down}
          onpointermove={moveP}
          onpointerup={up}
          onpointercancel={up}
          ondblclick={reset}
        >
          {#if url}
            <img src={url} alt="" draggable="false" onload={loaded} style:transform="translate({x}px, {y}px) scale({s})" />
          {:else}
            <div class="missing"><ImageOff size={18} strokeWidth={1.5} aria-hidden="true" /><span>{ref ? `Screenshot ${ref.slice(0, 8)} is stored but cannot be shown here.` : "No screenshot for this side."}</span></div>
          {/if}
        </div>
      </figure>
    {/each}
  </div>
</div>

<style>
  .compare { display: flex; flex-direction: column; gap: var(--s-3); min-width: 0; }
  .tools { display: flex; align-items: center; gap: var(--s-3); min-width: 0; }
  .seg, .zoom { display: inline-flex; padding: 2px; gap: 2px; border-radius: var(--radius-sm); background: var(--bg-1); border: 1px solid var(--border-subtle); flex: none; }
  .seg button, .zoom button {
    display: inline-flex; align-items: center; gap: var(--s-1); height: 22px; padding: 0 var(--s-2);
    border: 0; border-radius: var(--radius-xs); background: none; color: var(--text-2); font: inherit; font-size: var(--fs-12); cursor: pointer;
  }
  .seg button:hover, .zoom button:hover { color: var(--text-1); background: var(--bg-3); }
  .seg button.on { background: var(--bg-4); color: var(--text-1); }
  .seg button:focus-visible, .zoom button:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .px { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); }
  .pct { min-width: 44px; justify-content: center; font-family: var(--font-mono); }
  .hint { flex: 1; min-width: 0; font-size: var(--fs-11); color: var(--text-3); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .panes { display: grid; grid-template-columns: 1fr 1fr; gap: var(--s-3); min-width: 0; }
  .pane { margin: 0; display: flex; flex-direction: column; gap: var(--s-2); min-width: 0; }
  figcaption { display: flex; }
  .tag { font-size: var(--fs-11); font-weight: var(--w-strong); letter-spacing: var(--tracking-caps); text-transform: uppercase; color: var(--text-3); }
  .tag.after { color: var(--accent); }
  .view {
    position: relative;
    height: clamp(200px, 40vh, 480px);
    max-height: clamp(200px, 46vh, 520px);
    min-height: 160px;
    overflow: hidden;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-subtle);
    background: var(--bg-0);
    cursor: grab;
    touch-action: none;
  }
  .view.grab { cursor: grabbing; }
  img { position: absolute; top: 0; left: 0; transform-origin: 0 0; user-select: none; -webkit-user-drag: none; max-width: none; }
  .missing { position: absolute; inset: 0; display: flex; flex-direction: column; gap: var(--s-2); align-items: center; justify-content: center; padding: var(--s-4); text-align: center; font-size: var(--fs-12); color: var(--text-3); }
</style>
