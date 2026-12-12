<!-- A drag handle for a shell edge. 1 px line, 8 px hit area. Double click resets. Arrow keys nudge. -->
<script lang="ts">
  interface Props {
    /** "x" resizes a width (handle on the right edge), "y" a height (handle on the top edge). */
    axis: "x" | "y";
    value: number;
    min: number;
    max: number;
    reset: number;
    label: string;
    onchange: (v: number) => void;
    ondone?: () => void;
  }
  let { axis, value, min, max, reset, label, onchange, ondone }: Props = $props();
  let dragging = $state(false);

  function down(e: PointerEvent) {
    if (e.button !== 0) return;
    e.preventDefault();
    const start = axis === "x" ? e.clientX : e.clientY;
    const startValue = value;
    dragging = true;
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const move = (m: PointerEvent) => {
      const d = (axis === "x" ? m.clientX : m.clientY) - start;
      onchange(Math.round(Math.min(max, Math.max(min, startValue + (axis === "x" ? d : -d)))));
    };
    const up = () => {
      dragging = false;
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      ondone?.();
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
  }
  function key(e: KeyboardEvent) {
    const grow = axis === "x" ? e.key === "ArrowRight" : e.key === "ArrowUp";
    const shrink = axis === "x" ? e.key === "ArrowLeft" : e.key === "ArrowDown";
    if (!grow && !shrink) return;
    e.preventDefault();
    onchange(Math.min(max, Math.max(min, value + (grow ? 16 : -16))));
    ondone?.();
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions (a focusable separator is the ARIA window splitter pattern) -->
<div
  class="resizer {axis}"
  class:dragging
  role="separator"
  aria-label={label}
  aria-orientation={axis === "x" ? "vertical" : "horizontal"}
  aria-valuenow={value}
  aria-valuemin={min}
  aria-valuemax={max}
  tabindex="0"
  onpointerdown={down}
  ondblclick={() => { onchange(reset); ondone?.(); }}
  onkeydown={key}
></div>
{#if dragging}<div class="shield {axis}"></div>{/if}

<style>
  .resizer { position: absolute; z-index: 5; outline: none; }
  .resizer.x { top: 0; bottom: 0; right: -4px; width: 8px; cursor: col-resize; }
  .resizer.y { left: 0; right: 0; top: -4px; height: 8px; cursor: row-resize; }
  .resizer::after { content: ""; position: absolute; background: transparent; transition: background var(--dur-fast) var(--ease-out); }
  .resizer.x::after { top: 0; bottom: 0; left: 3px; width: 2px; }
  .resizer.y::after { left: 0; right: 0; top: 3px; height: 2px; }
  .resizer:hover::after, .resizer.dragging::after, .resizer:focus-visible::after { background: var(--accent); }
  .resizer:focus-visible { box-shadow: none; }
  .shield { position: fixed; inset: 0; z-index: 100; }
  .shield.x { cursor: col-resize; }
  .shield.y { cursor: row-resize; }
</style>
