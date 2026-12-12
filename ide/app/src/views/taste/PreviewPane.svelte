<!-- The live preview: the sample page (specimen.content.ts) with every knob applied as a CSS variable. While a line search position
     is hovered or highlighted it shows that candidate; otherwise the current values. In the desktop app the same
     variables also go to the project page in the browser pane. -->
<script lang="ts">
  import Eye from "@lucide/svelte/icons/eye";
  import { lab } from "./lab.svelte";
  import Specimen from "./Specimen.svelte";
  import { formatValue } from "./taste.logic";
  import { isTauri } from "../../lib/ipc";
  import { specimenContent } from "./specimen.content";

  const where = specimenContent(isTauri).where;

  let w = $state(0);
  let h = $state(0);
  const NATIVE = 900;
  const z = $derived(w ? Math.min(1, w / NATIVE) : 1);
  const showing = $derived.by(() => {
    const k = lab.focus;
    const i = lab.previewIndex;
    if (k && i !== null && lab.line.pos[i] !== undefined) return { candidate: true, text: `Position ${i + 1}: ${k.label.toLowerCase()} ${formatValue(k, lab.line.pos[i])}` };
    return { candidate: false, text: "Your current values" };
  });
</script>

<section class="pane" data-testid="preview-pane" aria-label="Live preview">
  <header>
    <Eye size={14} strokeWidth={1.75} aria-hidden="true" />
    <span class="title">Live preview</span>
    <span class="url">{where}</span>
    <span class="showing" class:cand={showing.candidate} aria-live="polite">{showing.text}</span>
  </header>
  <div class="frame" bind:clientWidth={w} bind:clientHeight={h}>
    <div class="native" style:zoom={z} style:width="{w / z}px" style:height="{h / z}px"><Specimen vars={lab.previewVars} /></div>
  </div>
</section>

<style>
  .pane {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 320px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    background: var(--bg-2);
    overflow: hidden;
  }
  header {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    height: 32px;
    padding: 0 var(--s-4);
    border-bottom: 1px solid var(--border-subtle);
    color: var(--text-3);
    font-size: var(--fs-12);
    flex: none;
    min-width: 0;
  }
  .title { color: var(--text-2); font-weight: var(--w-medium); }
  .url { font-family: var(--font-mono); font-size: var(--fs-11); white-space: nowrap; }
  .showing { margin-left: auto; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 0; }
  .showing.cand { color: var(--accent); }
  .frame { flex: 1; min-height: 0; overflow: hidden; }

</style>
