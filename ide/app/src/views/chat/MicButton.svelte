<!-- The mic in the composer. Click to start or stop, or hold the talk key (Ctrl+Space by default; a double tap
     keeps it on). Esc throws the words away. Words appear in the box; nothing is sent until you press Enter.
     First use explains, asks to download the model (it stays on this computer), shows progress, then the
     microphone permission. The status bar shows a mic mark whenever the microphone is open. -->
<script lang="ts">
  import { mount, onMount, unmount } from "svelte";
  import Mic from "@lucide/svelte/icons/mic";
  import Square from "@lucide/svelte/icons/square";
  import X from "@lucide/svelte/icons/x";
  import { Button, Tooltip } from "../../lib/ui";
  import { voice } from "../../lib/voice/voice.svelte";
  import { voicePrefs } from "../../lib/voice/prefs.svelte";
  import { errorText, formatMB } from "../../lib/voice/voice.logic";
  import { MODEL_BYTES } from "../../lib/voice/model.manifest";
  import VoiceStatus from "../../lib/voice/VoiceStatus.svelte";

  let { disabled = false }: { disabled?: boolean } = $props();

  const phase = $derived(voice.phase);
  const label = $derived(
    phase === "listening" ? "Stop dictation" : phase === "preparing" ? "Getting the microphone ready" : phase === "transcribing" ? "Writing your words" : "Dictate",
  );
  // Five bars from the one live level: no canvas, no animation loop. The level changes 10 times a second.
  const BARS = [0.55, 0.85, 1, 0.8, 0.5];
  const percent = $derived(Math.round(voice.st.progress * 100));
  const err = $derived(voice.st.error ? errorText(voice.st.error) : null);

  // The status bar mark: mounted into the status bar while this composer is on screen.
  onMount(() => {
    const host = document.querySelector('[data-testid="statusbar"] .right');
    if (!host) return;
    const anchor = document.createElement("span");
    anchor.className = "voice-status-host";
    anchor.style.display = "contents";
    host.prepend(anchor);
    const c = mount(VoiceStatus, { target: anchor });
    return () => {
      void unmount(c);
      anchor.remove();
    };
  });
</script>

{#if voicePrefs.enabled}
  <div class="mic-wrap">
    {#if phase === "consent" || phase === "downloading" || (phase === "error" && err) || voice.st.error === "busy"}
      <div class="pop" role="dialog" aria-label="Dictation" data-testid="voice-pop">
        {#if phase === "consent"}
          <p class="t">Talk instead of typing</p>
          <p class="b">Longhaul turns your voice into text on this computer. Your voice never leaves it. This needs a one time download of the voice model ({formatMB(MODEL_BYTES)}). Then Windows asks to use the microphone.</p>
          <div class="acts col">
            <Button size="sm" variant="primary" onclick={() => voice.consent()} data-testid="voice-model-download">Download the voice model ({formatMB(MODEL_BYTES)}, stays on this computer)</Button>
            <Button size="sm" variant="ghost" onclick={() => voice.decline()}>Not now</Button>
          </div>
        {:else if phase === "downloading"}
          <p class="t">Downloading the voice model</p>
          <div class="bar" role="progressbar" aria-label="Download progress" aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent}>
            <span style:width="{percent}%"></span>
          </div>
          <div class="acts">
            <span class="b mono">{percent}% of {formatMB(MODEL_BYTES)}</span>
            <Button size="sm" onclick={() => voice.cancelDownload()}>Cancel</Button>
          </div>
        {:else if err}
          <div class="head">
            <p class="t" role="alert" data-testid="voice-error">{err.title}</p>
            <button type="button" class="x" aria-label="Close" onclick={() => voice.dismiss()}><X size={13} /></button>
          </div>
          <p class="b">{err.body}</p>
        {/if}
      </div>
    {/if}
    {#if phase === "listening"}
      <span class="level" data-testid="mic-level" aria-hidden="true">
        {#each BARS as w, i (i)}<span style:transform="scaleY({0.15 + 0.85 * Math.min(1, voice.level * w)})"></span>{/each}
      </span>
    {/if}
    <Tooltip text={phase === "listening" ? "Stop dictation (Esc throws it away)" : "Dictate: click, or hold the key"} keys={voice.combo} side="top">
      {#snippet trigger(props)}
        <button
          {...props}
          type="button"
          class="mic"
          class:on={phase === "listening"}
          class:wait={phase === "preparing" || phase === "transcribing"}
          aria-label={label}
          aria-pressed={phase === "listening"}
          data-testid="mic-button"
          data-phase={phase}
          disabled={disabled && phase === "idle"}
          onclick={() => voice.toggle()}
        >
          {#if phase === "listening"}<Square size={11} fill="currentColor" />{:else}<Mic size={15} />{/if}
        </button>
      {/snippet}
    </Tooltip>
  </div>
{/if}

<style>
  .mic-wrap { position: relative; display: inline-flex; align-items: center; gap: var(--s-1); }
  .mic {
    display: inline-grid; place-items: center; width: 28px; height: 28px; border: 0; border-radius: var(--radius-sm);
    background: none; color: var(--text-2); cursor: pointer; transition: background var(--dur-instant), color var(--dur-instant);
  }
  .mic:hover:not(:disabled) { background: var(--bg-3); color: var(--text-1); }
  .mic:disabled { color: var(--text-disabled); cursor: default; }
  .mic:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .mic.on { background: color-mix(in oklch, var(--danger) 16%, transparent); color: var(--danger); }
  .mic.wait { color: var(--text-3); }
  .level { display: inline-flex; align-items: center; gap: 2px; height: 16px; }
  .level span {
    display: block; width: 3px; height: 16px; border-radius: 2px; background: var(--danger); transform-origin: center;
    transition: transform 90ms linear;
  }
  .pop {
    position: absolute; right: 0; bottom: calc(100% + var(--s-3)); z-index: 6; width: min(360px, 80vw);
    padding: var(--s-4); display: flex; flex-direction: column; gap: var(--s-3);
    background: var(--bg-2); border-radius: var(--radius-md); box-shadow: var(--shadow-overlay);
  }
  .acts.col { flex-direction: column; align-items: stretch; }
  .t { margin: 0; color: var(--text-1); font-weight: var(--w-medium); font-size: var(--fs-13, var(--fs-12)); }
  .b { margin: 0; color: var(--text-2); font-size: var(--fs-12); line-height: var(--lh-prose); text-wrap: pretty; }
  .mono { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); }
  .acts { display: flex; align-items: center; justify-content: flex-end; flex-wrap: wrap; gap: var(--s-2); }
  .acts .mono { margin-right: auto; }
  .head { display: flex; align-items: flex-start; justify-content: space-between; gap: var(--s-2); }
  .x { display: inline-grid; place-items: center; width: 22px; height: 22px; border: 0; border-radius: var(--radius-xs); background: none; color: var(--text-3); cursor: pointer; }
  .x:hover { color: var(--text-1); background: var(--bg-3); }
  .x:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .bar { height: 4px; border-radius: 2px; background: var(--bg-4); overflow: hidden; }
  .bar span { display: block; height: 100%; background: var(--accent); transition: width var(--dur-fast) linear; }
</style>
