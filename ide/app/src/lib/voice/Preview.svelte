<!-- Words being spoken, shown inline at the caret in a muted tone, over the message box. The box underneath
     hides its own text while this shows (the parent adds a class), so nothing is drawn twice. Final words
     replace the preview in the real text. -->
<script lang="ts">
  import { previewParts } from "./voice.logic";

  let { text, caret, interim, scroll = 0 }: { text: string; caret: number; interim: string; scroll?: number } = $props();
  const parts = $derived(previewParts(text, Math.min(caret, text.length), interim));
</script>

<div class="preview" aria-hidden="true" style:transform="translateY({-scroll}px)"
  >{parts.before}<span class="words" data-testid="voice-interim">{parts.words}</span><span class="caret"></span>{parts.after}</div>

<style>
  .preview {
    position: absolute; inset: 0; pointer-events: none; white-space: pre-wrap; overflow-wrap: break-word;
    font: inherit; font-size: var(--fs-14); line-height: var(--lh-prose); padding: var(--s-1) var(--s-2); color: var(--text-1);
  }
  .words { color: var(--text-3); }
  .caret { display: inline-block; width: 1px; height: 1.1em; vertical-align: text-bottom; background: var(--accent); margin-left: 1px; }
</style>
