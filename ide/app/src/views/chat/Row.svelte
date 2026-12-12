<!-- One transcript row. Rows are keyed by item; a row re-renders only when its item object changes. -->
<script lang="ts">
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Image from "@lucide/svelte/icons/image";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Moon from "@lucide/svelte/icons/moon";
  import History from "@lucide/svelte/icons/history";
  import GitBranch from "@lucide/svelte/icons/git-branch";
  import AppWindow from "@lucide/svelte/icons/app-window";
  import ChatImage from "./ChatImage.svelte";
  import { messagePreviews, previewLabel, type PlacedImage } from "./output.logic";
  import { forkable, type ForkMode } from "./fork.logic";
  import Markdown from "./Markdown.svelte";
  import ToolCard from "./ToolCard.svelte";
  import PermissionCard from "./PermissionCard.svelte";
  import Shrink from "@lucide/svelte/icons/shrink";
  import { compactRow, fmtCost, fmtDuration, fmtTokens, isCommandText, modelLabel, type Decision, type Item } from "./chat.logic";

  let { item, cwd, now, trimmed = false, onanswer, onkeep, onrewind, onovernight, onfork, forkOff = null, first = false, live = false, images = [], previews = null, onpreview }: {
    item: Item; cwd: string; now: number; trimmed?: boolean; onanswer: (requestId: string, d: Decision) => void; onkeep?: () => void;
    onrewind?: (userKey: string) => void; onovernight?: (turnKey: string) => void;
    /** "Rewind conversation to here" and "Fork from here"; `forkOff` says why they are off right now. */
    onfork?: (userKey: string, mode: ForkMode) => void; forkOff?: string | null;
    /** The first of your messages: nothing would be left before it, so it can only be forked. */
    first?: boolean;
    /** The row belongs to the turn in flight: its thinking lives in the working indicator until the turn ends. */
    live?: boolean;
    /** Images this row shows (output.logic imagesByItem: deduped within the turn). */
    images?: PlacedImage[];
    /** Web output this chat opened in the Preview tab (cards of those say so), and the opener. */
    previews?: ReadonlySet<string> | null;
    onpreview?: (url: string) => void;
  } = $props();
  const webOut = $derived(item.kind === "assistant" && !item.streaming ? messagePreviews(item, cwd) : []);
  const FIRST = "This is your first message, so nothing would be left before it. Start a new chat instead.";
  const rewindOff = $derived(forkOff ?? (first ? FIRST : null));
  function fork(mode: ForkMode) {
    if ((mode === "rewind" ? rewindOff : forkOff) || item.kind !== "user") return;
    onfork?.(item.key, mode);
  }
  let openThinking = $state<Record<number, boolean>>({});
  let openSummary = $state(false);
  const compact = $derived(item.kind === "compact" ? compactRow(item) : null);
</script>

<div class="row" class:trimmed>
  {#if trimmed}
    <div class="trim-note" data-testid="trimmed">Trimmed in this window. Claude still has the full output until the chat is compacted. <button type="button" onclick={() => onkeep?.()}>Undo trim</button></div>
  {/if}
  {#if item.kind === "user"}
    <div class="msg user" data-testid="chat-message" data-role="user" data-streaming="false">
      <div class="bubble" class:cmd={isCommandText(item.text)}>{item.text}</div>
      {#if onrewind || (onfork && forkable(item.text))}
        <div class="acts" role="group" aria-label="Message actions" data-testid="msg-actions">
          {#if onfork && forkable(item.text)}
            <button type="button" class="act" data-testid="msg-rewind" aria-disabled={rewindOff ? "true" : undefined} title={rewindOff ?? "A new chat from just before this message, so you can change it"} onclick={() => fork("rewind")}><History size={11} aria-hidden="true" />Rewind conversation to here</button>
            <button type="button" class="act" data-testid="msg-fork" aria-disabled={forkOff ? "true" : undefined} title={forkOff ?? "A new chat that keeps this message and its reply"} onclick={() => fork("fork")}><GitBranch size={11} aria-hidden="true" />Fork from here</button>
          {/if}
          {#if onrewind}
            <button type="button" class="act rewind" data-testid="rewind-here" title="Put the files back as they were before this message; the conversation stays" onclick={() => onrewind(item.key)}><RotateCcw size={11} aria-hidden="true" />Rewind files to here</button>
          {/if}
        </div>
      {/if}
      {#if item.images}<div class="imgs"><Image size={12} aria-hidden="true" /> {item.images} {item.images === 1 ? "image" : "images"}</div>{/if}
    </div>
  {:else if item.kind === "assistant"}
    <div class="msg assistant" data-testid="chat-message" data-role="assistant" data-streaming={item.streaming ? "true" : "false"}>
      {#each item.parts as part, i (i)}
        {#if part.kind === "text"}
          <Markdown text={part.text} streaming={item.streaming && i === item.parts.length - 1} />
        {:else if part.kind === "thinking"}
          {#if !live}
          <div class="thinking">
            <button type="button" aria-expanded={!!openThinking[i]} onclick={() => (openThinking = { ...openThinking, [i]: !openThinking[i] })}>
              <ChevronRight size={12} aria-hidden="true" class={openThinking[i] ? "rot" : ""} />
              {part.endedAt === null ? "Thinking…" : `Thought for ${fmtDuration(part.endedAt - part.startedAt)}`}
            </button>
            {#if openThinking[i]}<p class="thought">{part.text}</p>{/if}
          </div>
          {/if}
        {:else}
          <ToolCard tool={part.tool} {cwd} {now} />
        {/if}
        {@const here = images.filter((p) => p.after === i)}
        {#if here.length}
          <div class="imgrow">{#each here as p (p.key)}<ChatImage ref={p.ref} {cwd} />{/each}</div>
        {/if}
      {/each}
      {#each webOut as u (u)}
        {@const shown = !!previews?.has(u)}
        <div class="web" data-testid={shown ? "preview-auto-open" : "preview-card"}>
          <AppWindow size={14} aria-hidden="true" />
          <span class="wl">{shown ? "Opened in the panel" : "Web page"}</span>
          <span class="wu" title={u}>{previewLabel(u)}</span>
          {#if onpreview}<button type="button" class="wb" onclick={() => onpreview(u)}>{shown ? "Show again" : "Open in the panel"}</button>{/if}
        </div>
      {/each}
    </div>
  {:else if item.kind === "permission"}
    <PermissionCard {item} {cwd} onanswer={(d) => onanswer(item.requestId, d)} />
  {:else if item.kind === "turn"}
    <div class="turn" class:bad={!!item.error} data-testid="turn-footer">
      {#if item.interrupted}<span class="stop">Stopped</span>
      {:else if item.error}<span class="err" title={item.error}>{item.error}</span>
      {:else}<span>Done in {fmtDuration(item.durationMs)}</span>{/if}
      <span>{fmtTokens(item.usage.input_tokens + item.usage.cache_read_tokens + item.usage.cache_creation_tokens + item.usage.output_tokens)} tokens</span>
      {#if item.costUsd !== null}<span>{fmtCost(item.costUsd)}</span>{/if}
      {#if item.model}<span>{modelLabel(item.model)}</span>{/if}
      {#if item.denials}<span class="denied" data-testid="permission-denials">{item.denials} denied</span>{/if}
    </div>
    {#if item.mode === "plan" && item.ok && onovernight}
      <div class="overnight">
        <button type="button" data-testid="run-overnight" onclick={() => onovernight(item.key)}><Moon size={13} aria-hidden="true" />Make this a long-horizon job</button>
        <span>Turns Long-horizon on: Longhaul writes a check for each step and does the plan while you are away, after you approve.</span>
      </div>
    {/if}
  {:else if item.kind === "compact" && compact}
    <div class="compact" class:open={openSummary} data-testid="compact-row" data-trigger={item.trigger}>
      {#if compact.hasSummary}
        <button type="button" class="ch" aria-expanded={openSummary} onclick={() => (openSummary = !openSummary)}>
          <ChevronRight size={12} aria-hidden="true" class="chev" />
          <Shrink size={13} aria-hidden="true" class="ico" />
          <span class="ct">{compact.title}</span>
          {#if compact.tokens}<span class="cn">{compact.tokens}</span>{/if}
          <span class="spacer"></span>
          <span class="cm">{openSummary ? "Hide summary" : "Show summary"}</span>
        </button>
      {:else}
        <div class="ch still">
          <Shrink size={13} aria-hidden="true" class="ico" />
          <span class="ct">{compact.title}</span>
          {#if compact.tokens}<span class="cn">{compact.tokens}</span>{/if}
        </div>
      {/if}
      {#if openSummary && item.summary}
        <div class="csum" data-testid="compact-summary">
          <div class="who">Claude's summary of the earlier conversation (read only)</div>
          <p>{item.summary}</p>
        </div>
      {/if}
    </div>
  {:else if item.kind === "notice"}
    <div class="notice {item.tone}" role={item.tone === "danger" ? "alert" : undefined}>{item.text}</div>
  {/if}
</div>

<style>
  .row { max-width: 760px; margin: 0 auto; padding: 0 var(--s-6); }
  .row.trimmed > :not(.trim-note) { opacity: 0.5; }
  .trim-note { display: flex; gap: var(--s-2); align-items: center; padding-top: var(--s-3); font-size: var(--fs-11); color: var(--text-3); }
  .trim-note button { background: none; border: 0; padding: 0; color: var(--accent); font: inherit; cursor: pointer; }
  .trim-note button:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .msg { padding: var(--s-3) 0; min-width: 0; }
  .user { display: flex; flex-direction: column; align-items: flex-end; padding-top: var(--s-6); }
  .bubble {
    max-width: min(86%, 620px); padding: var(--s-3) var(--s-4); border-radius: var(--radius-md); background: var(--bg-3);
    color: var(--text-1); font-size: var(--fs-14); line-height: var(--lh-prose); white-space: pre-wrap; overflow-wrap: anywhere; user-select: text;
    box-shadow: var(--highlight-top);
  }
  .user { position: relative; }
  .acts {
    display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 2px; margin-top: var(--s-1); max-width: min(86%, 620px);
    opacity: 0; transition: opacity var(--dur-instant);
  }
  .user:hover .acts, .acts:focus-within { opacity: 1; }
  .act {
    display: inline-flex; align-items: center; gap: var(--s-1); height: 22px; padding: 0 var(--s-2); border: 0; border-radius: var(--radius-sm);
    background: none; color: var(--text-2); font: inherit; font-size: var(--fs-11); cursor: pointer; white-space: nowrap;
  }
  .act:hover { color: var(--text-1); background: var(--bg-3); }
  .act[aria-disabled="true"] { color: var(--text-3); cursor: not-allowed; }
  .act[aria-disabled="true"]:hover { background: none; color: var(--text-3); }
  .act:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .overnight { display: flex; align-items: center; gap: var(--s-3); flex-wrap: wrap; margin: 0 0 var(--s-5); padding: var(--s-3); border-radius: var(--radius-md); background: var(--bg-2); border: 1px solid var(--border-subtle); }
  .overnight button { display: inline-flex; align-items: center; gap: var(--s-2); height: 28px; padding: 0 var(--s-4); border: 0; border-radius: var(--radius-sm); background: var(--accent); color: var(--accent-ink); font: inherit; font-weight: var(--w-medium); cursor: pointer; }
  .overnight button:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .overnight span { color: var(--text-2); font-size: var(--fs-12); }
  .imgs { display: flex; align-items: center; gap: var(--s-1); margin-top: var(--s-1); color: var(--text-3); font-size: var(--fs-12); }
  .thinking { margin: var(--s-1) 0 var(--s-2); }
  .thinking button {
    display: inline-flex; align-items: center; gap: var(--s-1); padding: var(--s-1) var(--s-2) var(--s-1) 0; background: none; border: 0;
    color: var(--text-3); font: inherit; font-size: var(--fs-12); cursor: pointer; border-radius: var(--radius-sm);
  }
  .thinking button:hover { color: var(--text-2); }
  .thinking button:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .thinking :global(.rot) { transform: rotate(90deg); }
  .thought { margin: var(--s-1) 0 0; padding-left: var(--s-4); border-left: 2px solid var(--border-subtle); color: var(--text-3); font-size: var(--fs-13); line-height: var(--lh-prose); white-space: pre-wrap; user-select: text; }
  .imgrow { display: flex; flex-wrap: wrap; gap: var(--s-3); margin: var(--s-2) 0 var(--s-3); }
  .web {
    display: flex; align-items: center; gap: var(--s-2); max-width: 480px; height: 34px; margin: var(--s-2) 0; padding: 0 var(--s-1) 0 var(--s-3);
    border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--bg-2); color: var(--text-2); font-size: var(--fs-12);
  }
  .web :global(svg) { color: var(--accent); flex: none; }
  .wl { white-space: nowrap; }
  .wu { flex: 1; min-width: 0; font-family: var(--font-mono); font-size: var(--fs-12); color: var(--text-1); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .wb { height: 24px; padding: 0 var(--s-2); border: 0; border-radius: var(--radius-sm); background: var(--bg-3); color: var(--text-1); font: inherit; font-size: var(--fs-12); cursor: pointer; white-space: nowrap; }
  .wb:hover { background: var(--bg-4); }
  .wb:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .turn {
    display: flex; flex-wrap: wrap; gap: var(--s-1) var(--s-4); padding: var(--s-1) 0 var(--s-4);
    font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3);
  }
  .turn .err { color: var(--danger); font-family: var(--font-ui); font-size: var(--fs-12); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 100%; }
  .turn .stop { color: var(--text-2); }
  .turn .denied { color: var(--warn); }
  .bubble.cmd { padding: var(--s-1) var(--s-3); font-family: var(--font-mono); font-size: var(--fs-12); color: var(--text-2); background: var(--bg-2); border: 1px solid var(--border-subtle); box-shadow: none; }
  .compact { border: 1px solid var(--border-subtle); border-radius: var(--radius-md); background: var(--bg-2); margin: var(--s-3) 0; min-width: 0; }
  .ch {
    display: flex; align-items: center; gap: var(--s-2); width: 100%; min-height: 30px; padding: 0 var(--s-3);
    background: none; border: 0; color: var(--text-2); font: inherit; font-size: var(--fs-12); text-align: left; border-radius: var(--radius-md);
  }
  button.ch { cursor: pointer; }
  button.ch:hover { background: var(--bg-3); }
  button.ch:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .ch :global(.chev) { color: var(--text-3); flex: none; transition: transform var(--dur-fast) var(--ease-out); }
  .compact.open .ch :global(.chev) { transform: rotate(90deg); }
  .ch :global(.ico) { color: var(--text-3); flex: none; }
  .ct { color: var(--text-1); font-weight: var(--w-medium); white-space: nowrap; }
  .cn { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 0; }
  .ch .spacer { flex: 1; }
  .cm { color: var(--text-3); white-space: nowrap; flex: none; }
  button.ch:hover .cm { color: var(--text-2); }
  .csum { border-top: 1px solid var(--border-subtle); padding: var(--s-3); user-select: text; }
  .who { font-size: var(--fs-11); color: var(--text-3); margin-bottom: var(--s-2); }
  .csum p { margin: 0; max-height: 320px; overflow: auto; color: var(--text-2); font-size: var(--fs-13); line-height: var(--lh-prose); white-space: pre-wrap; overflow-wrap: anywhere; }
  .notice { margin: var(--s-2) 0; padding: var(--s-2) var(--s-3); border-radius: var(--radius-sm); font-size: var(--fs-12); background: var(--bg-2); color: var(--text-2); }
  .notice.danger { color: var(--danger); background: color-mix(in oklch, var(--danger) 8%, var(--bg-2)); }
  .notice.warn { color: var(--warn); }
</style>
