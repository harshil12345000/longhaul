<script lang="ts">
  import Copy from "@lucide/svelte/icons/copy";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import { app } from "../../lib/state/app.svelte";
  import { Button, WheelMark, toast } from "../../lib/ui";
  import Section from "./Section.svelte";
  import Panel from "./Panel.svelte";
  import { sv } from "./screen.svelte";
  import { formatUptime } from "./settings.logic";

  const info = $derived(app.appInfo);
  const time = $derived(sv.measuredAt ? new Date(sv.measuredAt).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" }) : null);

  async function copy() {
    if (!info) return;
    const text = [
      `Longhaul ${info.version}`,
      `WebView2 ${info.webview_version ?? "unknown"}`,
      info.os,
      `Memory ${info.memory_mb.toFixed(0)} MB, CPU ${info.cpu_percent.toFixed(1)}%`,
    ].join("\n");
    try {
      await navigator.clipboard.writeText(text);
      toast({ kind: "success", title: "Details copied", duration: 2500 });
    } catch {
      toast({ kind: "danger", title: "Could not copy", description: "Select the text and copy it by hand." });
    }
  }
</script>

<Section group="about">
  <Panel flush={false} data-testid="about">
    <div class="top">
      <WheelMark size={36} detents={app.retires} />
      <div class="id">
        <span class="word">longhaul</span>
        <span class="tag">An agent workbench that keeps only what passes.</span>
      </div>
    </div>
    {#if info}
      <dl class="facts">
        <div><dt>Version</dt><dd data-testid="about-version">{info.version}</dd></div>
        <div><dt>WebView2</dt><dd data-testid="about-webview">{info.webview_version ?? "Not found"}</dd></div>
        <div><dt>System</dt><dd>{info.os}</dd></div>
        <div><dt>Running for</dt><dd>{formatUptime(info.uptime_s)}</dd></div>
        <div><dt>Memory</dt><dd data-testid="about-memory">{info.memory_mb.toFixed(0)} MB</dd></div>
        <div><dt>Processor</dt><dd data-testid="about-cpu">{info.cpu_percent.toFixed(1)}%</dd></div>
      </dl>
      <p class="note">Memory and processor cover Longhaul and its WebView2 helper processes. They are measured when you press Refresh{time ? `, last at ${time}` : ""}, never in the background.</p>
    {:else}
      <p class="note">Longhaul could not read its own details. Press Refresh to try again.</p>
    {/if}
    <div class="acts">
      <Button size="sm" loading={sv.measuring} onclick={() => sv.measure()} data-testid="about-refresh">
        {#snippet icon()}<RefreshCw size={13} />{/snippet}
        Refresh
      </Button>
      <Button size="sm" variant="ghost" disabled={!info} onclick={copy}>
        {#snippet icon()}<Copy size={13} />{/snippet}
        Copy details
      </Button>
    </div>
  </Panel>
</Section>

<style>
  .top { display: flex; align-items: center; gap: var(--s-4); color: var(--text-2); }
  .id { display: flex; flex-direction: column; gap: 2px; flex: 1; min-width: 0; }
  .word { font-size: var(--fs-24); font-weight: var(--w-strong); font-variation-settings: "wdth" 88; letter-spacing: var(--tracking-display); line-height: var(--lh-tight); color: var(--text-1); }
  .tag { color: var(--text-3); font-size: var(--fs-12); }
  .facts { display: grid; grid-template-columns: repeat(auto-fit, minmax(150px, 1fr)); gap: var(--s-3); margin: var(--s-5) 0 0; }
  .facts > div { padding: var(--s-3) var(--s-4); background: var(--bg-1); border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); min-width: 0; }
  dt { font-size: var(--fs-12); color: var(--text-3); }
  dd { margin: 2px 0 0; font-family: var(--font-mono); font-size: var(--fs-13); color: var(--text-1); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .note { margin: var(--s-4) 0 0; font-size: var(--fs-12); line-height: var(--lh-prose); color: var(--text-3); text-wrap: pretty; max-width: 62ch; }
  .acts { display: flex; gap: var(--s-2); margin-top: var(--s-4); }
</style>
