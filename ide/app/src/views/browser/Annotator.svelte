<!-- Annotator: a frozen screenshot of the browser pane with drawing tools. Rectangle, arrow, pen
     and text note in brass, red or blue; undo and clear; an optional one line note. "Add to message" flattens
     the picture to a PNG (at most 1600 px wide) and hands it to `onadd`; Esc or Cancel discards it.
     Keys: R W D T pick a tool, 1 2 3 a colour, Ctrl+Z undo. Drawn in the DOM, so the native pane is hidden
     while this shows (PreviewPane does that). -->
<script lang="ts">
  import { onMount, tick } from "svelte";
  import { Button, IconButton } from "../../lib/ui";
  import Square from "@lucide/svelte/icons/square";
  import MoveUpRight from "@lucide/svelte/icons/move-up-right";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Type from "@lucide/svelte/icons/type";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import Eraser from "@lucide/svelte/icons/eraser";
  import {
    COLOURS, TOOLS, arrowHead, flattenSize, meaningful, normRect, strokeFor, toImage,
    type Colour, type Point, type Shape, type Tool,
  } from "./annotate.logic";

  interface Props {
    /** The screenshot, base64 PNG without the data: prefix. */
    png: string;
    /** Where it was taken (shown in the bar). */
    site: string;
    onadd: (png: string, note: string) => void;
    oncancel: () => void;
  }
  let { png, site, onadd, oncancel }: Props = $props();

  const ICONS = { rect: Square, arrow: MoveUpRight, pen: Pencil, text: Type } as const;
  const COLOUR_NAMES: Record<Colour, string> = { brass: "Brass", red: "Red", blue: "Blue" };

  let canvas: HTMLCanvasElement | undefined = $state();
  let noteInput: HTMLInputElement | undefined = $state();
  let textInput: HTMLInputElement | undefined = $state();
  let img: HTMLImageElement | null = null;
  let size = $state({ width: 0, height: 0 });
  let tool = $state<Tool>("rect");
  let colour = $state<Colour>("red");
  let shapes = $state.raw<Shape[]>([]);
  let draft = $state.raw<Shape | null>(null);
  let typing = $state<{ at: Point; left: number; top: number; value: string } | null>(null);
  let note = $state("");
  let ready = $state(false);

  const style = $derived(strokeFor(size.width));

  function draw() {
    const g = canvas?.getContext("2d");
    if (!g || !img || !canvas) return;
    g.clearRect(0, 0, canvas.width, canvas.height);
    g.drawImage(img, 0, 0, canvas.width, canvas.height);
    for (const s of draft ? [...shapes, draft] : shapes) paint(g, s);
  }

  function paint(g: CanvasRenderingContext2D, s: Shape) {
    const c = COLOURS[s.colour];
    g.save();
    g.strokeStyle = c;
    g.fillStyle = c;
    g.lineWidth = style.line;
    g.lineCap = "round";
    g.lineJoin = "round";
    const [a, b] = s.points;
    if (s.tool === "rect" && a && b) {
      const r = normRect(a, b);
      g.strokeRect(r.x, r.y, r.w, r.h);
    } else if (s.tool === "arrow" && a && b) {
      g.beginPath();
      g.moveTo(a[0], a[1]);
      g.lineTo(b[0], b[1]);
      g.stroke();
      const [l, r] = arrowHead(a, b, style.head);
      g.beginPath();
      g.moveTo(b[0], b[1]);
      g.lineTo(l[0], l[1]);
      g.lineTo(r[0], r[1]);
      g.closePath();
      g.fill();
    } else if (s.tool === "pen" && s.points.length > 1) {
      g.beginPath();
      g.moveTo(s.points[0][0], s.points[0][1]);
      for (const p of s.points.slice(1)) g.lineTo(p[0], p[1]);
      g.stroke();
    } else if (s.tool === "text" && a && s.text) {
      g.font = `600 ${style.font}px system-ui, "Segoe UI", sans-serif`;
      const pad = Math.round(style.font * 0.4);
      const w = g.measureText(s.text).width + pad * 2;
      const h = style.font + pad * 2;
      g.beginPath();
      g.roundRect(a[0], a[1], w, h, pad);
      g.fill();
      g.fillStyle = "#ffffff";
      g.textBaseline = "middle";
      g.fillText(s.text, a[0] + pad, a[1] + h / 2);
    }
    g.restore();
  }

  $effect(() => {
    void shapes;
    void draft;
    if (ready) draw();
  });

  function at(e: PointerEvent): Point {
    const r = canvas!.getBoundingClientRect();
    return toImage([e.clientX, e.clientY], { x: r.left, y: r.top, scale: r.width / Math.max(1, size.width) }, size);
  }

  async function down(e: PointerEvent) {
    if (e.button !== 0 || !canvas) return;
    e.preventDefault();
    const p = at(e);
    if (tool === "text") {
      commitText();
      const host = canvas.parentElement!.getBoundingClientRect();
      typing = { at: p, left: e.clientX - host.left, top: e.clientY - host.top, value: "" };
      await tick();
      textInput?.focus();
      return;
    }
    try {
      canvas.setPointerCapture(e.pointerId);
    } catch {
      /* a synthetic pointer has nothing to capture */
    }
    draft = { tool, colour, points: [p, p] };
  }
  function move(e: PointerEvent) {
    if (!draft) return;
    const p = at(e);
    draft = draft.tool === "pen" ? { ...draft, points: [...draft.points, p] } : { ...draft, points: [draft.points[0], p] };
  }
  function up() {
    if (!draft) return;
    if (meaningful(draft)) shapes = [...shapes, draft];
    draft = null;
  }

  function commitText() {
    if (typing && typing.value.trim()) shapes = [...shapes, { tool: "text", colour, points: [typing.at], text: typing.value.trim().slice(0, 120) }];
    typing = null;
  }

  function undo() {
    if (typing) typing = null;
    else shapes = shapes.slice(0, -1);
  }

  function add() {
    commitText();
    draw();
    if (!canvas) return;
    const f = flattenSize(size.width, size.height);
    const out = document.createElement("canvas");
    out.width = f.width;
    out.height = f.height;
    out.getContext("2d")?.drawImage(canvas, 0, 0, f.width, f.height);
    onadd(out.toDataURL("image/png").split(",")[1] ?? "", note.trim());
  }

  function key(e: KeyboardEvent) {
    const inField = e.target instanceof HTMLInputElement;
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      if (typing) typing = null;
      else oncancel();
      return;
    }
    if ((e.ctrlKey || e.metaKey) && (e.key === "z" || e.key === "Z")) {
      if (inField && (e.target as HTMLInputElement).value) return;
      e.preventDefault();
      undo();
      return;
    }
    if (inField || e.ctrlKey || e.metaKey || e.altKey) return;
    const t = TOOLS.find((x) => x.key.toLowerCase() === e.key.toLowerCase());
    if (t) {
      tool = t.id;
      e.preventDefault();
    } else if (e.key === "1" || e.key === "2" || e.key === "3") {
      colour = (["brass", "red", "blue"] as const)[Number(e.key) - 1];
      e.preventDefault();
    }
  }

  let root: HTMLDivElement | undefined = $state();
  onMount(() => {
    const image = new Image();
    image.onload = async () => {
      img = image;
      size = { width: image.naturalWidth, height: image.naturalHeight };
      await tick();
      ready = true;
      draw();
      root?.focus();
    };
    image.src = `data:image/png;base64,${png}`;
  });
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div class="annotator" bind:this={root} tabindex="-1" role="region" aria-label="Annotate a screenshot" data-testid="browser-annotator" onkeydown={key}>
  <div class="bar" role="toolbar" aria-label="Drawing tools">
    <div class="group" role="group" aria-label="Tool">
      {#each TOOLS as t (t.id)}
        {@const I = ICONS[t.id]}
        <IconButton label={t.label} keys={t.key} size="sm" active={tool === t.id} onclick={() => (tool = t.id)}><I size={14} /></IconButton>
      {/each}
    </div>
    <div class="group colours" role="radiogroup" aria-label="Colour">
      {#each Object.keys(COLOURS) as c, i (c)}
        {@const k = c as Colour}
        <button type="button" class="swatch" class:on={colour === k} role="radio" aria-checked={colour === k} aria-label="{COLOUR_NAMES[k]} (key {i + 1})" title="{COLOUR_NAMES[k]} ({i + 1})" style:--sw={COLOURS[k]} onclick={() => (colour = k)}></button>
      {/each}
    </div>
    <div class="group">
      <IconButton label="Undo" keys="Ctrl+Z" size="sm" disabled={!shapes.length && !typing} onclick={undo}><Undo2 size={14} /></IconButton>
      <IconButton label="Clear" size="sm" disabled={!shapes.length} onclick={() => (shapes = [])}><Eraser size={14} /></IconButton>
    </div>
    <input class="note" bind:this={noteInput} bind:value={note} maxlength="200" placeholder="Add a note (optional)" aria-label="Note for Claude"
      onkeydown={(e) => { if (e.key === "Enter") { e.preventDefault(); add(); } }} />
    <div class="actions">
      <Button size="sm" onclick={oncancel}>Cancel</Button>
      <Button size="sm" variant="primary" disabled={!ready} onclick={add} data-testid="annotate-add">Add to message</Button>
    </div>
  </div>
  <div class="board">
    <canvas
      bind:this={canvas}
      width={size.width || 1}
      height={size.height || 1}
      class:text={tool === "text"}
      aria-label="Screenshot of {site} with {shapes.length} {shapes.length === 1 ? 'mark' : 'marks'}"
      onpointerdown={down}
      onpointermove={move}
      onpointerup={up}
      onpointercancel={up}
    ></canvas>
    {#if typing}
      <input
        class="typing"
        bind:this={textInput}
        bind:value={typing.value}
        style:left="{typing.left}px"
        style:top="{typing.top}px"
        style:--ink={COLOURS[colour]}
        maxlength="120"
        placeholder="Type, then Enter"
        aria-label="Text note on the picture"
        onkeydown={(e) => { if (e.key === "Enter") { e.preventDefault(); commitText(); root?.focus(); } }}
        onblur={commitText}
      />
    {/if}
    {#if !ready}<p class="loading">Taking the picture…</p>{/if}
  </div>
  <p class="foot">Draw on the picture of {site}. Esc discards it.</p>
</div>

<style>
  .annotator { position: absolute; inset: 0; display: flex; flex-direction: column; background: var(--bg-0); outline: none; z-index: 2; }
  .bar { display: flex; align-items: center; flex-wrap: wrap; gap: var(--s-2) var(--s-3); padding: var(--s-2) var(--s-3); border-bottom: 1px solid var(--border-subtle); background: var(--bg-1); flex: none; }
  .group { display: flex; align-items: center; gap: var(--s-0); padding: 2px; border-radius: var(--radius-sm); background: var(--bg-2); }
  .colours { gap: var(--s-1); padding: 4px 6px; }
  .swatch { width: 18px; height: 18px; padding: 0; border-radius: 50%; border: 2px solid transparent; background: var(--sw); cursor: pointer; box-shadow: inset 0 0 0 1px rgb(0 0 0 / 0.15); }
  .swatch.on { border-color: var(--text-1); }
  .swatch:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .note { flex: 1; min-width: 140px; height: calc(var(--control-height) - 2px); padding: 0 var(--s-3); border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); background: var(--bg-0); color: var(--text-1); font: inherit; font-size: var(--fs-13); }
  .note::placeholder { color: var(--text-3); }
  .note:focus-visible { outline: 0; border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-wash); }
  .actions { display: flex; gap: var(--s-2); margin-left: auto; }
  .board { position: relative; flex: 1; min-height: 0; display: grid; place-items: center; padding: var(--s-3); overflow: hidden; background: var(--bg-2); }
  canvas { max-width: 100%; max-height: 100%; cursor: crosshair; box-shadow: 0 1px 2px rgb(0 0 0 / 0.12), 0 6px 24px rgb(0 0 0 / 0.18); border-radius: var(--radius-xs); touch-action: none; }
  canvas.text { cursor: text; }
  .typing { position: absolute; transform: translateY(-50%); min-width: 160px; height: 28px; padding: 0 var(--s-2); border: 2px solid var(--ink); border-radius: var(--radius-sm); background: var(--bg-0); color: var(--text-1); font: inherit; font-size: var(--fs-13); z-index: 1; }
  .typing:focus-visible { outline: 0; }
  .loading { position: absolute; margin: 0; color: var(--text-3); font-size: var(--fs-13); }
  .foot { margin: 0; padding: var(--s-1) var(--s-3); color: var(--text-3); font-size: var(--fs-12); background: var(--bg-1); border-top: 1px solid var(--border-subtle); flex: none; }
</style>
