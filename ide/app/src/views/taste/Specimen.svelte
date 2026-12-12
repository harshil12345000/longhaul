<!-- A live render of a sample page (specimen.content.ts), styled only by knob CSS variables. Changing a knob restyles it within a
     frame and costs nothing. `fragment` picks a crop for the line search thumbnails. Decorative markup only (no
     focusable elements): the whole thing is one image to assistive tech. -->
<script lang="ts">
  import { app } from "../../lib/state/app.svelte";
  import { isTauri } from "../../lib/ipc";
  import { inkOn } from "./taste.logic";
  import { specimenContent } from "./specimen.content";

  const C = specimenContent(isTauri);

  interface Props {
    vars: Record<string, string>;
    fragment?: "page" | "card" | "text" | "motion";
    label?: string;
  }
  let { vars, fragment = "page", label = `Preview of the ${C.title.toLowerCase()} page` }: Props = $props();

  const num = (n: string, d: number) => {
    const v = parseFloat(vars[n] ?? "");
    return Number.isFinite(v) ? v : d;
  };
  const SHADOWS = [
    "none",
    "0 1px 2px oklch(0 0 0 / 0.08)",
    "0 2px 6px -1px oklch(0 0 0 / 0.12), 0 1px 2px oklch(0 0 0 / 0.06)",
    "0 10px 24px -8px oklch(0 0 0 / 0.22), 0 2px 4px oklch(0 0 0 / 0.08)",
  ];
  const style = $derived.by(() => {
    const ink = inkOn(num("--accent-l", 0.55), num("--accent-c", 0.12), num("--accent-h", 75));
    const elev = SHADOWS[Math.max(0, Math.min(3, Math.round(num("--elevation", 1))))];
    const extra: Record<string, string> = {
      "--sp-ink": ink.ink === "light" ? "oklch(0.99 0 0)" : "oklch(0.18 0 0)",
      "--sp-shadow": elev,
    };
    return Object.entries({ ...vars, ...extra }).map(([k, v]) => `${k}: ${v}`).join("; ");
  });
</script>

<div class="spec {fragment}" class:dark={app.theme === "dark"} {style} role="img" aria-label={label}>
  {#if fragment === "page" || fragment === "text"}
    {#if fragment === "page"}
      <div class="bar"><span class="logo">{C.logo}</span><span class="nav"><span>{C.nav[0]}</span><span>{C.nav[1]}</span><span class="cur">{C.nav[2]}</span></span></div>
    {/if}
    <div class="body">
      <div class="h1">{C.title}</div>
      <p class="lede">{C.lede}</p>
      {#if fragment === "page"}
        <div class="grid">
          <div class="card items">
            {#each C.rows as it, i (it.name)}
              <div class="row">
                <span class="thumb {['a', 'b', 'c'][i]}"></span>
                <span class="meta"><span class="name">{it.name}</span><span class="note">{it.note}</span></span>
                <span class="qty">{it.pill}</span>
                <span class="price">{it.value}</span>
              </div>
            {/each}
          </div>
          {@render summary()}
        </div>
      {/if}
    </div>
  {:else}
    <div class="body">{@render summary()}</div>
  {/if}
</div>

{#snippet summary()}
  <div class="card summary">
    <div class="h2">{C.summary.title}</div>
    {#each C.summary.lines as [k, v], i (k)}
      <div class="line" class:total={i === C.summary.lines.length - 1}><span>{k}</span><span>{v}</span></div>
    {/each}
    <span class="field"><span class="ph">{C.summary.field}</span></span>
    <span class="btn primary">{C.summary.primary}</span>
    <span class="btn secondary">{C.summary.secondary}</span>
    <span class="gift"><span class="switch"><span class="dot"></span></span>{C.summary.toggle}</span>
  </div>
{/snippet}

<style>
  .spec {
    /* knob fallbacks: the knob table defaults */
    --_r: var(--radius-base, 8px);
    --_rr: var(--radius-ratio, 1.5);
    --_ch: var(--control-height, 40px);
    --_rc: calc(var(--_r) * (1 - var(--radius-control, 0.25)) + var(--_ch) / 2 * var(--radius-control, 0.25));
    --_s1: var(--space-unit, 4px);
    --_s2: calc(var(--_s1) * var(--space-ratio, 1.5));
    --_s3: calc(var(--_s2) * var(--space-ratio, 1.5));
    --_s4: calc(var(--_s3) * var(--space-ratio, 1.5));
    --_fs: var(--font-size-base, 16px);
    --_tr: var(--type-ratio, 1.25);
    --_accent: oklch(var(--accent-l, 0.55) var(--accent-c, 0.12) var(--accent-h, 75));
    --_nc: var(--neutral-chroma, 0.008);
    --_step: var(--surface-step, 0.03);
    --_bw: var(--border-width, 1px);
    --_dur: var(--motion-duration, 160ms);
    --_page: oklch(calc(0.985 - var(--_step)) var(--_nc) var(--accent-h, 75));
    --_card: oklch(0.995 calc(var(--_nc) / 2) var(--accent-h, 75));
    --_text: oklch(0.21 var(--_nc) var(--accent-h, 75));
    --_muted: oklch(0.43 var(--_nc) var(--accent-h, 75));
    --_line: oklch(calc(0.9 - var(--_step)) var(--_nc) var(--accent-h, 75));
    font-family: var(--font-family, "Instrument Sans Variable", system-ui, sans-serif);
    font-variation-settings: normal;
    font-size: var(--_fs);
    line-height: var(--lh-body, 1.55);
    color: var(--_text);
    background: var(--_page);
    width: 100%;
    height: 100%;
    overflow: hidden;
    user-select: none;
    font-feature-settings: "tnum" 1;
  }
  .spec.dark {
    --_page: oklch(0.2 var(--_nc) var(--accent-h, 75));
    --_card: oklch(calc(0.2 + var(--_step) * 1.3) var(--_nc) var(--accent-h, 75));
    --_text: oklch(0.95 var(--_nc) var(--accent-h, 75));
    --_muted: oklch(0.76 var(--_nc) var(--accent-h, 75));
    --_line: oklch(calc(0.3 + var(--_step) * 1.5) var(--_nc) var(--accent-h, 75));
  }
  .bar { display: flex; align-items: center; justify-content: space-between; padding: var(--_s2) var(--_s4); background: var(--_card); border-bottom: var(--_bw) solid var(--_line); }
  .logo { font-weight: var(--weight-heading, 650); letter-spacing: var(--tracking-heading, -0.015em); }
  .nav { display: flex; gap: var(--_s3); color: var(--_muted); font-size: 0.875em; }
  .nav .cur { color: var(--_text); font-weight: 600; }
  .body { padding: var(--_s4); }
  .h1 {
    font-size: calc(var(--_fs) * var(--_tr) * var(--_tr) * var(--_tr));
    font-weight: var(--weight-heading, 650);
    line-height: var(--lh-heading, 1.15);
    letter-spacing: var(--tracking-heading, -0.015em);
  }
  .h2 { font-size: calc(var(--_fs) * var(--_tr)); font-weight: var(--weight-heading, 650); line-height: var(--lh-heading, 1.15); letter-spacing: var(--tracking-heading, -0.015em); margin-bottom: var(--_s2); }
  .lede { margin: var(--_s2) 0 var(--_s4); color: var(--_muted); max-width: var(--measure, 66ch); }
  .grid { display: grid; grid-template-columns: minmax(0, 1.6fr) minmax(0, 1fr); gap: var(--_s3); align-items: start; }
  .card { background: var(--_card); border: var(--_bw) solid var(--_line); border-radius: var(--_r); box-shadow: var(--sp-shadow); }
  .items { padding: var(--_s1) var(--_s3); }
  .row { display: grid; grid-template-columns: auto minmax(0, 1fr) auto auto; gap: var(--_s3); align-items: center; padding: var(--_s3) 0; }
  .row + .row { border-top: var(--_bw) solid var(--_line); }
  .thumb { width: calc(var(--_fs) * 3); height: calc(var(--_fs) * 3); border-radius: calc(var(--_r) / var(--_rr)); }
  .thumb.a { background: oklch(0.82 0.05 80); }
  .thumb.b { background: oklch(0.76 0.045 140); }
  .thumb.c { background: oklch(0.8 0.1 88); }
  .meta { display: flex; flex-direction: column; min-width: 0; }
  .name { font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .note { color: var(--_muted); font-size: 0.875em; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .qty { border: var(--_bw) solid var(--_line); border-radius: var(--_rc); padding: 0 var(--_s2); font-size: 0.875em; white-space: nowrap; }
  .price { font-weight: 600; }
  .summary { padding: var(--_s3); display: flex; flex-direction: column; gap: var(--_s1); }
  .line { display: flex; justify-content: space-between; color: var(--_muted); }
  .line.total { color: var(--_text); font-weight: 650; border-top: var(--_bw) solid var(--_line); padding-top: var(--_s2); margin-top: var(--_s1); }
  .field { display: flex; align-items: center; height: var(--_ch); padding: 0 var(--_s3); margin-top: var(--_s2); border: var(--_bw) solid var(--_line); border-radius: var(--_rc); background: var(--_page); }
  .ph { color: var(--_muted); font-size: 0.9375em; }
  .btn { display: flex; align-items: center; justify-content: center; height: var(--_ch); border-radius: var(--_rc); font-weight: 600; transition: filter var(--_dur) ease-out, transform var(--_dur) ease-out; }
  .btn.primary { background: var(--_accent); color: var(--sp-ink); margin-top: var(--_s2); }
  .btn.secondary { border: var(--_bw) solid var(--_line); color: var(--_text); }
  .gift { display: flex; align-items: center; gap: var(--_s2); margin-top: var(--_s1); color: var(--_muted); font-size: 0.875em; }
  .switch { position: relative; width: 2.2em; height: 1.25em; border-radius: 1em; background: var(--_line); transition: background var(--_dur) ease-out; }
  .dot { position: absolute; top: 0.15em; left: 0.15em; width: 0.95em; height: 0.95em; border-radius: 50%; background: var(--_card); transition: transform var(--_dur) cubic-bezier(0.2, 0, 0, 1); }
  .spec:hover .switch, :global(.play) > .spec .switch { background: var(--_accent); }
  .spec:hover .dot, :global(.play) > .spec .dot { transform: translateX(0.95em); }
  .spec:hover .btn.primary { filter: brightness(1.06); }
  .card.summary, .text .body, .motion .body, .card-frag { min-width: 0; }
  .spec.card .body, .spec.motion .body { padding: var(--_s3); }
  .spec.text .lede { margin-bottom: 0; }
</style>
