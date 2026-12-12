<!-- The obligation graph: dagre layout, hand drawn SVG. Refinement edges solid, dependencies dashed,
     the critical path outlined in brass. Click a node to inspect it. -->
<script lang="ts">
  import dagre from "@dagrejs/dagre";
  import type { RunView } from "../../lib/ipc/gen";
  import { STATUS_LABEL } from "../../lib/ui";
  import StatusGlyph from "../../lib/ui/StatusGlyph.svelte";
  import { OB_WORDS, criticalPath, edges, obGlyph } from "./job.logic";
  import { runs } from "./store.svelte";

  let { view }: { view: RunView } = $props();
  const W = 200;
  const H = 56;

  const layout = $derived.by(() => {
    const g = new dagre.graphlib.Graph();
    g.setGraph({ rankdir: "LR", nodesep: 18, ranksep: 46, marginx: 16, marginy: 16 });
    g.setDefaultEdgeLabel(() => ({}));
    for (const o of view.obligations) g.setNode(o.obligation.id, { width: W, height: H });
    const es = edges(view.obligations);
    for (const e of es) g.setEdge(e.from, e.to);
    dagre.layout(g);
    const crit = criticalPath(view.obligations);
    const nodes = view.obligations.map((o) => {
      const n = g.node(o.obligation.id);
      return { ov: o, x: n.x - W / 2, y: n.y - H / 2, crit: crit.has(o.obligation.id) };
    });
    const lines = es.map((e) => {
      const pts = g.edge(e.from, e.to)?.points ?? [];
      const d = pts.map((p: { x: number; y: number }, i: number) => `${i ? "L" : "M"}${p.x.toFixed(1)},${p.y.toFixed(1)}`).join(" ");
      return { ...e, d, crit: crit.has(e.from) && crit.has(e.to) };
    });
    const gr = g.graph();
    return { nodes, lines, w: Math.max(gr.width ?? 0, W + 32), h: Math.max(gr.height ?? 0, H + 32) };
  });
</script>

<div class="graph" role="group" aria-label="Obligation graph">
  <svg width={layout.w} height={layout.h} viewBox="0 0 {layout.w} {layout.h}" role="presentation">
    <defs>
      <marker id="rt-arrow" viewBox="0 0 8 8" refX="7" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
        <path d="M0,0 L8,4 L0,8 z" class="arrowhead" />
      </marker>
    </defs>
    {#each layout.lines as l (l.from + l.to)}
      <path d={l.d} class="edge {l.kind}" class:crit={l.crit} marker-end="url(#rt-arrow)" />
    {/each}
  </svg>
  {#each layout.nodes as n (n.ov.obligation.id)}
    {@const o = n.ov.obligation}
    <button
      class="node"
      class:crit={n.crit}
      class:sel={runs.selected === o.id}
      style:left="{n.x}px"
      style:top="{n.y}px"
      style:width="{W}px"
      style:height="{H}px"
      onclick={() => (runs.selected = o.id)}
      aria-label="{o.id} {o.title}, {OB_WORDS[o.status]}"
      title={o.title}
    >
      <span class="top">
        <StatusGlyph status={obGlyph(o.status)} size={12} label="" />
        <span class="id">{o.id}</span>
        <span class="st">{STATUS_LABEL[obGlyph(o.status)]}</span>
        <span class="m">{o.budget.attempts_left} tries left</span>
      </span>
      <span class="t">{o.title}</span>
    </button>
  {/each}
</div>
<p class="legend"><span class="sw solid"></span>refines <span class="sw dashed"></span>depends on <span class="sw crit"></span>critical path</p>

<style>
  .graph { position: relative; overflow: auto; flex: 1; min-height: 0; }
  svg { position: absolute; left: 0; top: 0; overflow: visible; }
  .edge { fill: none; stroke: var(--border-strong); stroke-width: 1; }
  .edge.depends { stroke-dasharray: 4 3; }
  .edge.crit { stroke: var(--accent); stroke-width: 1.5; }
  .arrowhead { fill: var(--border-strong); }
  .node {
    position: absolute; display: flex; flex-direction: column; justify-content: center; gap: 3px; padding: 6px 10px; text-align: left;
    background: var(--bg-2); border: 1px solid var(--border-strong); border-radius: var(--radius-sm); color: var(--text-1); font: inherit; cursor: pointer;
    box-shadow: var(--highlight-top);
  }
  .node:hover { border-color: var(--border-control); }
  .node.crit { outline: 1.5px solid var(--accent); outline-offset: -1px; }
  .node.sel { background: var(--bg-4); }
  .node:focus-visible { box-shadow: var(--focus-ring); }
  .top { display: flex; align-items: center; gap: 6px; font-size: var(--fs-11); }
  .id { font-weight: var(--w-medium); color: var(--text-2); }
  .st { color: var(--text-3); flex: 1; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .m { font-family: var(--font-mono); color: var(--text-3); }
  .t { font-size: var(--fs-12); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .legend { display: flex; align-items: center; gap: var(--s-2); margin: 0; padding: var(--s-2) var(--s-4); font-size: var(--fs-11); color: var(--text-3); border-top: 1px solid var(--border-subtle); flex: none; }
  .sw { display: inline-block; width: 18px; height: 0; border-top: 1px solid var(--border-strong); margin-left: var(--s-2); }
  .sw.dashed { border-top-style: dashed; }
  .sw.crit { border-top: 1.5px solid var(--accent); }
</style>
