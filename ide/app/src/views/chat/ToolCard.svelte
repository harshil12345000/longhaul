<!-- One tool call: a quiet one line summary that expands in place. The timer runs live while the tool works and
     freezes to the final duration. -->
<script lang="ts">
  import FileText from "@lucide/svelte/icons/file-text";
  import FilePen from "@lucide/svelte/icons/file-pen";
  import FilePlus from "@lucide/svelte/icons/file-plus";
  import SquareTerminal from "@lucide/svelte/icons/square-terminal";
  import Search from "@lucide/svelte/icons/search";
  import FolderSearch from "@lucide/svelte/icons/folder-search";
  import Bot from "@lucide/svelte/icons/bot";
  import Globe from "@lucide/svelte/icons/globe";
  import ListChecks from "@lucide/svelte/icons/list-checks";
  import Wrench from "@lucide/svelte/icons/wrench";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import { StatusGlyph } from "../../lib/ui";
  import { editDiff, fmtDuration, lineDiff, summarizeTool, type ToolCall } from "./chat.logic";

  let { tool, cwd, now }: { tool: ToolCall; cwd: string; now: number } = $props();

  const ICONS = { read: FileText, edit: FilePen, write: FilePlus, bash: SquareTerminal, grep: Search, glob: FolderSearch, task: Bot, web: Globe, todo: ListChecks, generic: Wrench };
  const sum = $derived(summarizeTool(tool, cwd));
  const Icon = $derived(ICONS[sum.kind]);
  const running = $derived(tool.endedAt === null);
  const stopped = $derived(!running && tool.result === null);
  const ms = $derived((tool.endedAt ?? Math.max(now, tool.startedAt)) - tool.startedAt);
  let open = $state(false);
  let full = $state(false);
  const LIMIT = 14;

  const result = $derived(tool.result ?? "");
  const resultLines = $derived(result.replace(/\n$/, "").split("\n"));
  const shownResult = $derived(full ? result : resultLines.slice(0, LIMIT).join("\n"));
  const diff = $derived(sum.kind === "edit" ? editDiff(tool.input) : sum.kind === "write" ? lineDiff("", str("content")).slice(0, 60) : []);
  const inputJson = $derived(JSON.stringify(tool.input, null, 2));

  function str(k: string): string {
    const i = tool.input as Record<string, unknown> | null;
    const v = i && typeof i === "object" ? i[k] : undefined;
    return typeof v === "string" ? v : "";
  }
</script>

<div class="tool" class:open class:error={tool.isError} data-testid="tool-card" data-tool={tool.name}>
  <button type="button" class="head" aria-expanded={open} onclick={() => (open = !open)} title={sum.target || tool.name}>
    <ChevronRight class="chev" size={12} aria-hidden="true" />
    <Icon class="ico" size={14} strokeWidth={1.75} aria-hidden="true" />
    <span class="verb">{sum.verb}</span>
    {#if sum.target}<span class="target">{sum.target}</span>{/if}
    {#if sum.detail}<span class="detail">{sum.detail}</span>{/if}
    <span class="spacer"></span>
    {#if running || ms > 0}<span class="time">{fmtDuration(ms)}</span>{/if}
    {#if running}<StatusGlyph status="running" size={12} label="Running" />
    {:else if tool.isError}<StatusGlyph status="failed" size={12} label="Failed" />
    {:else if stopped}<StatusGlyph status="parked" size={12} label="Stopped" />
    {:else}<StatusGlyph status="retired" size={12} label="Done" />{/if}
  </button>
  {#if open}
    <div class="body">
      {#if sum.kind === "bash"}
        <!-- svelte-ignore a11y_no_noninteractive_tabindex (scrollable output must take focus) -->
        <pre class="cmd sh" tabindex="0">{str("command")}</pre>
      {/if}
      {#if diff.length}
        <!-- svelte-ignore a11y_no_noninteractive_tabindex (scrollable output must take focus) -->
        <div class="diff" role="table" aria-label="Changes" tabindex="0">
          {#each diff as row, i (i)}
            <div class="row {row.kind}" role="row"><span class="sign" aria-hidden="true">{row.kind === "add" ? "+" : row.kind === "del" ? "-" : " "}</span><span role="cell">{row.text || " "}</span></div>
          {/each}
        </div>
      {/if}
      {#if sum.kind === "generic" || sum.kind === "task" || sum.kind === "web" || sum.kind === "todo"}
        <!-- svelte-ignore a11y_no_noninteractive_tabindex (scrollable output must take focus) -->
        <pre class="json" tabindex="0">{inputJson}</pre>
      {/if}
      {#if tool.result !== null && sum.kind !== "edit" && sum.kind !== "write"}
        <!-- svelte-ignore a11y_no_noninteractive_tabindex (scrollable output must take focus) -->
        <pre class="out" class:err={tool.isError} tabindex="0">{shownResult || "No output"}</pre>
        {#if resultLines.length > LIMIT}
          <button type="button" class="more" onclick={() => (full = !full)}>{full ? "Show less" : `Show all ${resultLines.length} lines`}</button>
        {/if}
      {:else if tool.isError}
        <!-- svelte-ignore a11y_no_noninteractive_tabindex (scrollable output must take focus) -->
        <pre class="out err" tabindex="0">{result}</pre>
      {:else if running}
        <p class="wait">Working…</p>
      {/if}
    </div>
  {/if}
</div>

<style>
  .tool { border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--bg-2); margin: var(--s-2) 0; min-width: 0; }
  .tool.error { border-color: color-mix(in oklch, var(--danger) 45%, var(--border-subtle)); }
  .head {
    display: flex; align-items: center; gap: var(--s-2); width: 100%; min-height: 30px; padding: 0 var(--s-3);
    background: none; border: 0; color: var(--text-2); font: inherit; font-size: var(--fs-12); text-align: left; cursor: pointer; border-radius: var(--radius-md);
  }
  .head:hover { background: var(--bg-3); }
  .head:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .head :global(.chev) { color: var(--text-3); flex: none; transition: transform var(--dur-fast) var(--ease-out); }
  .open .head :global(.chev) { transform: rotate(90deg); }
  .head :global(.ico) { color: var(--text-3); flex: none; }
  .verb { color: var(--text-1); font-weight: var(--w-medium); flex: none; }
  .target { font-family: var(--font-mono); color: var(--text-2); min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .detail { color: var(--text-3); white-space: nowrap; flex: none; }
  .spacer { flex: 1; }
  .time { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); flex: none; }
  .body { border-top: 1px solid var(--border-subtle); padding: var(--s-3); display: flex; flex-direction: column; gap: var(--s-3); user-select: text; }
  pre { margin: 0; font-family: var(--font-mono); font-size: var(--fs-12); line-height: var(--lh-code); white-space: pre-wrap; overflow-wrap: anywhere; color: var(--text-2); max-height: 360px; overflow: auto; }
  pre:focus-visible, .diff:focus-visible { outline: 0; box-shadow: inset 0 0 0 2px var(--accent); border-radius: var(--radius-sm); }
  .cmd { color: var(--text-1); }
  .sh { display: block; }
  .sh::before { content: "$ "; color: var(--accent); }
  .out.err { color: var(--danger); }
  .diff { font-family: var(--font-mono); font-size: var(--fs-12); line-height: var(--lh-code); border-radius: var(--radius-sm); overflow: auto; max-height: 360px; background: var(--bg-1); }
  .row { display: flex; white-space: pre-wrap; overflow-wrap: anywhere; padding-right: var(--s-3); }
  .sign { width: 20px; flex: none; text-align: center; color: var(--text-3); user-select: none; }
  .row.add { background: color-mix(in oklch, var(--success) 12%, transparent); color: var(--text-1); }
  .row.add .sign { color: var(--success); }
  .row.del { background: color-mix(in oklch, var(--danger) 12%, transparent); color: var(--text-1); }
  .row.del .sign { color: var(--danger); }
  .row.ctx { color: var(--text-2); }
  .more { align-self: flex-start; background: none; border: 0; padding: 0; color: var(--accent); font: inherit; font-size: var(--fs-12); cursor: pointer; }
  .more:focus-visible { outline: 0; box-shadow: var(--focus-ring); border-radius: 2px; }
  .wait { margin: 0; color: var(--text-3); font-size: var(--fs-12); }
</style>
