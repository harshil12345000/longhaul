<script lang="ts">
  import Copy from "@lucide/svelte/icons/copy";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import Eraser from "@lucide/svelte/icons/eraser";
  import { app } from "../../lib/state/app.svelte";
  import { system } from "../../lib/ipc/api";
  import { Button, Dialog, IconButton, Skeleton, toast } from "../../lib/ui";
  import Section from "./Section.svelte";
  import Panel from "./Panel.svelte";
  import Row from "./Row.svelte";
  import NumberField from "./NumberField.svelte";
  import SettingSelect from "./SettingSelect.svelte";
  import SettingText from "./SettingText.svelte";
  import { messageOf, sv } from "./screen.svelte";
  import { LOG_LEVEL_CHOICES, formatBytes, formatCount, validateLine } from "./settings.logic";
  import { compact, usage } from "./storage.ipc";
  import type { StorageUsage } from "./storage.ipc";

  const dataDir = $derived(app.appInfo?.data_dir || app.settings?.storage.data_dir || "");
  const days = $derived(app.settings!.storage.blob_gc_days);

  let stats = $state<StorageUsage | null>(null);
  let loading = $state(false);
  let failure = $state<string | null>(null);
  let working = $state(false);
  let confirmCompact = $state(false);
  let confirmReset = $state(false);
  let usageEl: HTMLElement | undefined = $state();
  let started = false;

  async function measure() {
    loading = true;
    failure = null;
    try {
      stats = await usage(dataDir);
    } catch (e) {
      failure = messageOf(e);
    } finally {
      loading = false;
    }
  }

  // Measure once, the first time the numbers scroll into view. After that only when asked.
  $effect(() => {
    const el = usageEl;
    if (!el || started || typeof IntersectionObserver === "undefined") return;
    const io = new IntersectionObserver((entries) => {
      if (entries.some((e) => e.isIntersecting) && !started) {
        started = true;
        io.disconnect();
        void measure();
      }
    });
    io.observe(el);
    return () => io.disconnect();
  });

  async function doCompact() {
    confirmCompact = false;
    working = true;
    try {
      const r = await compact();
      toast({
        kind: "success",
        title: r.removed === 0 ? "Nothing to remove" : `Freed ${formatBytes(r.freed_bytes)}`,
        description: r.removed === 0 ? "Every saved file is still in use or too recent." : `${formatCount(r.removed)} unused ${r.removed === 1 ? "file" : "files"} removed.`,
      });
      await measure();
    } catch (e) {
      toast({ kind: "danger", title: "Could not clean up", description: messageOf(e) });
    } finally {
      working = false;
    }
  }

  async function copyPath() {
    try {
      await navigator.clipboard.writeText(dataDir);
      toast({ kind: "success", title: "Path copied", duration: 2500 });
    } catch {
      toast({ kind: "danger", title: "Could not copy", description: "Select the path and copy it by hand." });
    }
  }
  async function reveal() {
    try {
      await system.reveal(dataDir);
    } catch (e) {
      toast({ kind: "danger", title: "Could not open the folder", description: messageOf(e) });
    }
  }
  async function choose() {
    try {
      const p = await system.pickFolder();
      if (p) await sv.set("storage.data_dir", p);
    } catch (e) {
      toast({ kind: "danger", title: "Could not open the folder picker", description: messageOf(e) });
    }
  }
  async function doReset() {
    confirmReset = false;
    await sv.resetAll();
  }
</script>

<Section group="storage">
  <Panel>
    <Row id="storage.location">
      <IconButton label="Copy the path" size="sm" onclick={copyPath} disabled={!dataDir}><Copy size={14} /></IconButton>
      <Button size="sm" onclick={reveal} disabled={!dataDir} data-testid="storage-reveal">
        {#snippet icon()}<FolderOpen size={13} />{/snippet}
        Show in Explorer
      </Button>
      {#snippet below()}
        <p class="path" data-testid="storage-path" title={dataDir}>{dataDir || "Not known yet"}</p>
      {/snippet}
    </Row>
    <Row id="storage.data_dir" wide>
      <SettingText path="storage.data_dir" mono placeholder="Use the standard folder" validate={(v) => validateLine(v, 1024)} testid="setting-storage.data_dir">
        {#snippet trailing()}
          <IconButton label="Choose a folder" size="sm" onclick={choose}><FolderOpen size={14} /></IconButton>
        {/snippet}
      </SettingText>
    </Row>
    <Row id="storage.usage">
      <IconButton label="Measure again" size="sm" onclick={measure} disabled={loading || !dataDir} data-testid="storage-measure"><RefreshCw size={14} /></IconButton>
      <Button size="sm" loading={working} disabled={!stats} onclick={() => (confirmCompact = true)} data-testid="storage-compact">
        {#snippet icon()}<Eraser size={13} />{/snippet}
        Clean up
      </Button>
      {#snippet below()}
        <div class="usage" bind:this={usageEl} data-testid="storage-usage">
          {#if failure}
            <p class="fail" role="alert">Could not read the sizes. {failure}</p>
          {:else if !stats}
            {#if loading}<Skeleton lines={2} height={14} delay={200} />{:else}<p class="quiet">Sizes are measured when this section first comes into view.</p>{/if}
          {:else}
            <dl class="stats">
              <div><dt>History</dt><dd data-testid="storage-ledger">{formatBytes(stats.ledger_bytes)}</dd></div>
              <div><dt>Saved files</dt><dd data-testid="storage-blobs">{formatBytes(stats.blob_bytes)}<span class="sub">{formatCount(stats.blob_count)} {stats.blob_count === 1 ? "file" : "files"}</span></dd></div>
              {#if stats.reclaimable_bytes !== null}
                <div><dt>Can be freed</dt><dd>{formatBytes(stats.reclaimable_bytes)}</dd></div>
              {/if}
            </dl>
          {/if}
        </div>
      {/snippet}
    </Row>
    <Row id="storage.blob_gc_days"><NumberField path="storage.blob_gc_days" step={5} unit="days" testid="setting-storage.blob_gc_days" /></Row>
    <Row id="storage.log_level"><SettingSelect path="storage.log_level" items={LOG_LEVEL_CHOICES} testid="setting-storage.log_level" /></Row>
    <Row id="storage.reset">
      <Button variant="danger" size="sm" onclick={() => (confirmReset = true)} data-testid="settings-reset">Reset settings</Button>
    </Row>
  </Panel>
</Section>

<Dialog bind:open={confirmCompact} title="Remove unused saved files?" size="sm" description="Saved files that nothing refers to, and that have not been used for {days} days, are deleted. This cannot be undone." data-testid="compact-dialog">
  <p class="dlg">Files that jobs still need are never touched.</p>
  {#snippet footer()}
    <Button onclick={() => (confirmCompact = false)}>Cancel</Button>
    <Button variant="primary" onclick={doCompact} data-testid="compact-confirm">Clean up</Button>
  {/snippet}
</Dialog>

<Dialog bind:open={confirmReset} title="Reset every setting?" size="sm" description="All settings go back to their defaults, including shortcuts and allowed commands. Your projects and runs are not touched." data-testid="reset-dialog">
  <p class="dlg">You can undo this right after.</p>
  {#snippet footer()}
    <Button onclick={() => (confirmReset = false)}>Cancel</Button>
    <Button variant="primary" onclick={doReset} data-testid="reset-confirm">Reset settings</Button>
  {/snippet}
</Dialog>

<style>
  .path { margin: 0; padding: var(--s-2) var(--s-3); background: var(--bg-1); border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); font-family: var(--font-mono); font-size: var(--fs-12); color: var(--text-2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; user-select: text; }
  .usage { padding: var(--s-1) 0 0; }
  .stats { display: flex; flex-wrap: wrap; gap: var(--s-3); margin: 0; }
  .stats > div { flex: 1 1 120px; display: flex; flex-direction: column; gap: 2px; padding: var(--s-3) var(--s-4); background: var(--bg-1); border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); }
  dt { font-size: var(--fs-12); color: var(--text-3); }
  dd { margin: 0; font-family: var(--font-mono); font-size: var(--fs-16); color: var(--text-1); }
  .sub { display: block; font-size: var(--fs-11); color: var(--text-3); }
  .quiet, .fail { margin: 0; font-size: var(--fs-12); color: var(--text-3); }
  .fail { color: var(--danger); }
  .dlg { margin: 0; color: var(--text-2); }
</style>
