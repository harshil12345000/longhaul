<!-- Settings > Voice: dictation on or off, the voice model (download, size, remove), language, the hold to talk
     key, send after dictation and the microphone. These live in this profile (voice prefs), not the settings file.
     Nothing here loads the speech engine: only the model's size on disk is read. -->
<script lang="ts">
  import Download from "@lucide/svelte/icons/download";
  import Trash from "@lucide/svelte/icons/trash-2";
  import { onMount } from "svelte";
  import { Button, Select, Switch, toast } from "../../lib/ui";
  import { voice } from "../../lib/voice/voice.svelte";
  import { voicePrefs, VOICE_DEFAULTS } from "../../lib/voice/prefs.svelte";
  import { MODEL, MODEL_BYTES } from "../../lib/voice/model.manifest";
  import { formatMB } from "../../lib/voice/voice.logic";
  import { capture } from "./keybindings.logic";
  import Section from "./Section.svelte";
  import Panel from "./Panel.svelte";
  import Row from "./Row.svelte";

  let recording = $state(false);
  let keyNote = $state<string | null>(null);
  let removing = $state(false);

  onMount(() => {
    void voice.refreshModel();
    void voice.refreshMics();
  });

  const installed = $derived(!!voice.model?.installed);
  const downloading = $derived(voice.phase === "downloading");
  const percent = $derived(Math.round(voice.st.progress * 100));
  const modelDesc = $derived(
    downloading
      ? `Downloading, ${percent}% of ${formatMB(MODEL_BYTES)}.`
      : installed
        ? `${MODEL.name}, ${formatMB(voice.model?.bytes ?? MODEL_BYTES)} on this computer. Works offline. ${voice.engineLoaded ? "Loaded now; it leaves memory a minute after you stop." : "Not loaded until you dictate."}`
        : voice.phase === "error" && voice.st.error === "download-failed"
          ? `The download did not finish. ${voice.st.detail}`
          : `Not downloaded. A one time download of ${formatMB(MODEL_BYTES)} from Hugging Face; it stays on this computer.`,
  );

  async function download() {
    const ok = await voice.downloadModel(false);
    if (ok) toast({ kind: "success", title: "Voice model ready", description: "Click the microphone in the chat box to dictate." });
  }

  async function remove() {
    removing = true;
    try {
      await voice.removeModel();
      toast({ title: "Voice model removed", description: `${formatMB(MODEL_BYTES)} freed. Download it again any time.` });
    } finally {
      removing = false;
    }
  }

  function recordKey(e: KeyboardEvent) {
    if (!recording) return;
    e.preventDefault();
    e.stopPropagation();
    const c = capture(e);
    if (c.kind === "held") return;
    recording = false;
    if (c.kind === "cancel") return;
    if (c.kind === "clear") {
      voicePrefs.set({ key: VOICE_DEFAULTS.key });
      keyNote = "Back to Ctrl+Space.";
      return;
    }
    if (c.kind === "invalid") {
      keyNote = c.reason;
      return;
    }
    voicePrefs.set({ key: c.combo });
    keyNote = null;
  }

  const micItems = $derived([{ value: "", label: "Windows default" }, ...voice.mics.map((m) => ({ value: m.id, label: m.label }))]);
</script>

<Section group="voice">
  <Panel>
    <Row id="voice.enabled">
      <Switch checked={voicePrefs.enabled} label="Dictation" hideLabel onchange={(v) => voicePrefs.set({ enabled: v })} data-testid="voice-enabled" />
    </Row>
    <Row id="voice.model" desc={modelDesc} data-testid="voice-model">
      {#if installed}
        <Button size="sm" loading={removing} onclick={remove} data-testid="voice-model-remove">
          {#snippet icon()}<Trash size={13} />{/snippet}
          Remove
        </Button>
      {:else if downloading}
        <Button size="sm" onclick={() => voice.cancelDownload()}>Cancel</Button>
      {:else}
        <Button size="sm" variant="primary" onclick={download} data-testid="voice-model-download">
          {#snippet icon()}<Download size={13} />{/snippet}
          Download ({formatMB(MODEL_BYTES)})
        </Button>
      {/if}
      {#snippet below()}
        {#if downloading}
          <div class="bar" role="progressbar" aria-label="Download progress" aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent}><span style:width="{percent}%"></span></div>
        {/if}
      {/snippet}
    </Row>
    <Row id="voice.language">
      <Select label="Language" size="sm" value={voicePrefs.language} items={[{ value: "en", label: "English" }]} onValueChange={(v) => voicePrefs.set({ language: v })} data-testid="voice-language" />
    </Row>
    <Row id="voice.key" desc={keyNote ?? undefined}>
      <button
        type="button"
        class="rec"
        class:on={recording}
        aria-label={recording ? "Press the keys you want" : `Hold to talk: ${voice.combo}. Click to change`}
        onclick={() => { recording = !recording; keyNote = null; }}
        onkeydown={recordKey}
        onblur={() => (recording = false)}
        data-testid="voice-key"
      >{recording ? "Press keys" : voice.combo}</button>
    </Row>
    <Row id="voice.send_after">
      <Switch checked={voicePrefs.sendAfter} label="Send after dictation" hideLabel onchange={(v) => voicePrefs.set({ sendAfter: v })} data-testid="voice-send-after" />
    </Row>
    {#if voice.mics.length > 1}
      <Row id="voice.mic">
        <Select label="Microphone" size="sm" value={voicePrefs.micId} items={micItems} onValueChange={(v) => voicePrefs.set({ micId: v })} data-testid="voice-mic" />
      </Row>
    {/if}
  </Panel>
  <p class="note">Prefer the Windows tool? Win+H opens Windows voice typing in any text box. It may send audio to Microsoft; Longhaul's dictation never does.</p>
</Section>

<style>
  .bar { height: 4px; border-radius: 2px; background: var(--bg-4); overflow: hidden; }
  .bar span { display: block; height: 100%; background: var(--accent); transition: width var(--dur-fast) linear; }
  .rec {
    min-width: 110px; height: var(--control-height); padding: 0 var(--s-3); border: 1px solid var(--border-control); border-radius: var(--radius-sm);
    background: var(--bg-1); color: var(--text-1); font-family: var(--font-mono); font-size: var(--fs-12); cursor: pointer;
  }
  .rec.on { border-color: var(--accent); color: var(--accent); }
  .rec:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .note { margin: 0 var(--s-1); font-size: var(--fs-12); color: var(--text-3); text-wrap: pretty; }
</style>
