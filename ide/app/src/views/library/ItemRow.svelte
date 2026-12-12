<!-- One library item: name, one line description, where it lives, on or off for this project, Open. No icon: every
     row in a tab is the same kind, so the same icon twelve times said nothing. -->
<script lang="ts">
  import { Button } from "../../lib/ui";
  import FileText from "@lucide/svelte/icons/file-text";
  import { STATUS_WORDS, displayPath } from "./library.logic";
  import type { LibItem } from "./library.logic";

  import { Spinner } from "../../lib/ui";

  let { item, root, home, busy = false, checking = false, ontoggle, onopen, oncheck }: {
    item: LibItem;
    root: string;
    home: string;
    busy?: boolean;
    /** Connectors: a state check that covers this row is running. */
    checking?: boolean;
    ontoggle: (it: LibItem) => void;
    onopen: (it: LibItem) => void;
    oncheck?: (it: LibItem) => void;
  } = $props();

  const short = $derived(displayPath(item.path, root, home));
</script>

<li class="row" class:off={!item.enabled} data-testid="library-row" data-id={item.id}>
  <div class="main" data-testid="library-item">
    <div class="line1">
      <span class="name" title={item.name}>{item.name}</span>
      {#if item.version}<span class="ver">{item.version}</span>{/if}
      {#if item.scope === "plugin"}<span class="where" title="Comes with the {item.plugin} plugin">{item.plugin}</span>{/if}
    </div>
    <p class="desc" title={item.description}>{item.description}</p>
    <div class="meta">
      {#if item.kind === "connector" && item.status}
        {#if checking}
          <span class="status" data-testid="connector-status"><Spinner size={10} label="Checking {item.name}" />Checking…</span>
        {:else}
          <span class="status st-{item.status}" data-testid="connector-status"><span class="sd" aria-hidden="true"></span>{STATUS_WORDS[item.status]}</span>
        {/if}
        {#if item.endpoint}
          <span class="sep" aria-hidden="true">·</span>
          <span class="mono" title={item.endpoint}>{item.transport} {item.endpoint}</span>
        {:else if item.plugin}
          <span class="sep" aria-hidden="true">·</span>
          <span>From the {item.plugin} plugin</span>
        {/if}
      {:else if item.kind === "plugin" && item.contents}
        <span>{item.contents}</span>
        <span class="sep" aria-hidden="true">·</span>
        <span class="mono" title={item.id}>{item.id.split("@")[1]}</span>
      {:else if item.kind === "agent"}
        <span>{item.model}</span>
        <span class="sep" aria-hidden="true">·</span>
        <span>{item.tools === "all" ? "All tools" : item.tools}</span>
        <span class="sep" aria-hidden="true">·</span>
        <span class="mono" title={item.path}>{short}</span>
      {:else}
        <span class="mono" title={item.path}>{short}</span>
      {/if}
    </div>
  </div>
  <div class="side">
    <button
      type="button"
      role="switch"
      class="sw"
      class:on={item.enabled}
      aria-checked={item.enabled}
      aria-label="{item.name} on for this project"
      disabled={busy}
      onclick={() => ontoggle(item)}
      data-testid="library-toggle"
    ><span class="thumb"></span></button>
    <span class="state" aria-hidden="true">{item.enabled ? "On" : "Off"}</span>
    {#if item.kind === "connector" && !item.path}
      <Button size="sm" variant="ghost" disabled={checking} onclick={() => oncheck?.(item)} aria-label="Check {item.name}" data-testid="library-check-one">Check</Button>
    {:else}
      <Button size="sm" variant="ghost" onclick={() => onopen(item)} aria-label="Open {item.name}" data-testid="library-open">
        {#snippet icon()}<FileText size={14} />{/snippet}
        Open
      </Button>
    {/if}
  </div>
</li>

<style>
  .row { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: var(--s-4); align-items: center; padding: var(--s-3) var(--s-4); border-radius: var(--radius-md); }
  .row:hover { background: var(--bg-2); }
  .main { min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .line1 { display: flex; align-items: center; gap: var(--s-2); min-width: 0; }
  .name { font-weight: var(--w-medium); color: var(--text-1); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .row.off .name { color: var(--text-2); }
  .ver { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); }
  .where { flex: none; padding: 0 var(--s-2); height: 18px; line-height: 18px; border-radius: var(--radius-xs); font-size: var(--fs-11); background: var(--bg-3); color: var(--text-2); max-width: 160px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .desc { margin: 0; font-size: var(--fs-12); color: var(--text-2); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .meta { display: flex; align-items: center; gap: var(--s-1); min-width: 0; font-size: var(--fs-11); color: var(--text-3); white-space: nowrap; overflow: hidden; }
  .meta > span:last-child { overflow: hidden; text-overflow: ellipsis; min-width: 0; }
  .mono { font-family: var(--font-mono); }
  .status { display: inline-flex; align-items: center; gap: var(--s-1); color: var(--text-2); }
  .sd { width: 6px; height: 6px; border-radius: 50%; background: var(--text-3); }
  .st-connected .sd { background: var(--success); }
  .st-needs_sign_in { color: var(--warn); }
  .st-needs_sign_in .sd { background: var(--warn); }
  .st-failed { color: var(--danger); }
  .st-failed .sd { background: var(--danger); }
  .side { display: flex; align-items: center; gap: var(--s-2); }
  .state { width: 22px; font-size: var(--fs-12); color: var(--text-3); }
  .row:not(.off) .state { color: var(--text-2); }

  .sw { position: relative; flex: none; width: 30px; height: 18px; padding: 0; border: 1px solid var(--border-control); border-radius: 9px; background: var(--bg-3); cursor: pointer; transition: background var(--dur-fast), border-color var(--dur-fast); }
  .sw .thumb { position: absolute; top: 2px; left: 2px; width: 12px; height: 12px; border-radius: 50%; background: var(--text-2); transition: transform var(--dur-base) var(--ease-detent), background var(--dur-fast); }
  .sw.on { background: var(--text-2); border-color: var(--text-2); }
  .sw.on .thumb { transform: translateX(12px); background: var(--bg-1); }
  .sw:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .sw:disabled { opacity: 0.6; cursor: progress; }

  @container library (max-width: 700px) {
    .state { display: none; }
  }
</style>
