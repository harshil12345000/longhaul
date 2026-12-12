<!-- Two panes with a 1 px divider and an 8 px hit area (paneforge). Sizes are percentages.
     Double click the divider to reset; it snaps to 25, 50 and 75 percent when released close to them. -->
<script module lang="ts">
  import type { Snippet } from "svelte";
  export interface SplitPaneProps {
    direction?: "horizontal" | "vertical";
    /** Size of the first pane in percent. */
    size?: number;
    min?: number;
    max?: number;
    /** Remembers the size across reloads under this id. */
    autoSaveId?: string;
    first: Snippet;
    second: Snippet;
  }
</script>

<script lang="ts">
  import { PaneGroup, Pane, PaneResizer } from "paneforge";
  let { direction = "horizontal", size = 50, min = 15, max = 85, autoSaveId, first, second }: SplitPaneProps = $props();
  let pane: ReturnType<typeof Pane> | undefined = $state();
  let dragging = $state(false);

  function release() {
    dragging = false;
    const s = pane?.getSize();
    if (s === undefined) return;
    for (const snap of [25, 50, 75]) if (Math.abs(s - snap) < 2.5 && snap >= min && snap <= max) pane?.resize(snap);
  }
</script>

<PaneGroup {direction} {autoSaveId} class="rt-split">
  <Pane bind:this={pane} defaultSize={size} minSize={min} maxSize={max}>{@render first()}</Pane>
  <PaneResizer class="rt-gutter {direction}" onDraggingChange={(d: boolean) => (d ? (dragging = true) : release())} ondblclick={() => pane?.resize(size)} />
  <Pane defaultSize={100 - size}>{@render second()}</Pane>
</PaneGroup>
{#if dragging}<div class="drag-shield"></div>{/if}

<style>
  :global(.rt-split) { height: 100%; width: 100%; }
  :global(.rt-gutter) { position: relative; flex: none; background: var(--border-subtle); outline: none; }
  :global(.rt-gutter.horizontal) { width: 1px; cursor: col-resize; }
  :global(.rt-gutter.vertical) { height: 1px; cursor: row-resize; }
  :global(.rt-gutter::after) { content: ""; position: absolute; z-index: 5; }
  :global(.rt-gutter.horizontal::after) { top: 0; bottom: 0; left: -4px; right: -4px; }
  :global(.rt-gutter.vertical::after) { left: 0; right: 0; top: -4px; bottom: -4px; }
  :global(.rt-gutter:hover), :global(.rt-gutter[data-resize-handle-state="drag"]) { background: var(--accent); }
  :global(.rt-gutter:focus-visible) { background: var(--accent); box-shadow: none; }
  .drag-shield { position: fixed; inset: 0; z-index: 100; }
</style>
