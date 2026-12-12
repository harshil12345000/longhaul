<!-- "Before your first message" (owner question "why so much context?"; R4 "load this in only when needed or
     called"): the measured startup cost of this chat as one big number, how it starts (Smart, Slim or everything),
     what is loaded now versus available as tiles, Tools and Load everything, and the Slim switch. Visual first;
     the details live in tooltips. -->
<script lang="ts">
  import Plug from "@lucide/svelte/icons/plug";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import Puzzle from "@lucide/svelte/icons/puzzle";
  import Bot from "@lucide/svelte/icons/bot";
  import Feather from "@lucide/svelte/icons/feather";
  import Wrench from "@lucide/svelte/icons/wrench";
  import Zap from "@lucide/svelte/icons/zap";
  import type { StartupSetup } from "../../../lib/ipc/gen";
  import { fmtTokens } from "../chat.logic";
  import { setupTiles } from "./vitals.logic";
  import type { LoadCount, StartupMode } from "./ondemand.logic";

  let {
    startup, setup, slim, pending, onslim, mode = "full", loads = [], startupPending = false, onloadall, ontools,
  }: {
    startup: number | null; setup: StartupSetup | null; slim: boolean; pending: boolean; onslim: (on: boolean) => void;
    mode?: StartupMode; loads?: LoadCount[]; startupPending?: boolean; onloadall?: (on: boolean) => void; ontools?: () => void;
  } = $props();

  const tiles = $derived(setupTiles(setup));
  const ICONS = { mcp: Plug, skills: Sparkles, plugins: Puzzle, agents: Bot } as const;
  const LOAD_ICONS = { servers: Plug, skills: Sparkles, plugins: Puzzle, agents: Bot } as const;
  const MODE = {
    smart: { label: "Smart startup", hint: "Starts small: MCP servers start when you add them in Tools, skills load when called. Hooks, CLAUDE.md, plugins and agents stay on." },
    full: { label: "Everything", hint: "Every MCP server and skill description loads with this chat." },
    slim: { label: "Slim startup", hint: "No global MCP servers, skills, plugins or hooks in this chat." },
  } as const;
</script>

<div class="startup" data-testid="vitals-startup">
  <div class="big">
    {#if startup === null}
      <span class="n quiet">...</span>
      <span class="what">after a reply</span>
    {:else}
      <span class="n" data-testid="vitals-startup-tokens" title="At startup: Claude Code's own instructions and tools plus everything your setup adds, measured on the first reply">{fmtTokens(startup)}</span>
    {/if}
    <span class="mode" data-mode={mode} data-testid="startup-mode" title={MODE[mode].hint}>{#if mode === "smart"}<Zap size={11} aria-hidden="true" />{/if}{MODE[mode].label}</span>
  </div>
  {#if tiles.length}
    <ul class="tiles" aria-label="What your Claude setup loaded">
      {#each tiles as t (t.key)}
        {@const Icon = ICONS[t.key]}
        <li class="tile" title={t.hint} aria-label="{t.count} {t.label}" data-testid="vitals-setup-{t.key}"><Icon size={12} aria-hidden="true" /><b aria-hidden="true">{t.count.toLocaleString()}</b></li>
      {/each}
    </ul>
  {/if}
  {#if loads.length}
    <ul class="loads" aria-label="Loaded now and available">
      {#each loads as c (c.key)}
        {@const Icon = LOAD_ICONS[c.key]}
        <li class="load" class:part={c.now < c.all} title={c.hint} aria-label="{c.now} of {c.all} {c.label} loaded now" data-testid="vitals-loaded-{c.key}">
          <Icon size={12} aria-hidden="true" /><b aria-hidden="true">{c.now}</b><span aria-hidden="true">/ {c.all.toLocaleString()}</span>
        </li>
      {/each}
    </ul>
  {/if}
  <div class="acts">
    {#if ontools && mode !== "slim"}
      <button type="button" class="btn" data-testid="tools-from-card" title="Add an MCP server or use a skill in this chat" onclick={ontools}><Wrench size={12} aria-hidden="true" />Tools</button>
    {/if}
    {#if onloadall && mode !== "slim"}
      <button type="button" class="btn" class:on={mode === "full"} aria-pressed={mode === "full"} data-testid="load-everything" title="Start this chat with every MCP server and skill description" onclick={() => onloadall(mode !== "full")}>
        {mode === "full" ? "Back to smart" : "Load everything"}
      </button>
    {/if}
    <button
      type="button"
      class="slim"
      class:on={slim}
      aria-pressed={slim}
      data-testid="slim-startup"
      title="Stronger: skips your global MCP servers, skills, plugins and hooks in this chat. Your own tools and hook checks are off."
      onclick={() => onslim(!slim)}
    >
      <span class="knob" aria-hidden="true"><i></i></span>
      <Feather size={12} aria-hidden="true" />
      <span class="lb">Slim</span>
      {#if pending}<span class="sub">from your next message</span>{/if}
    </button>
  </div>
  {#if startupPending && !pending}<p class="next" data-testid="startup-pending">Applies from your next message. The chat keeps its history.</p>{/if}
</div>

<style>
  .startup { display: flex; flex-direction: column; gap: var(--s-2); min-width: 0; }
  .big { display: flex; align-items: baseline; gap: var(--s-2); min-width: 0; flex-wrap: wrap; }
  .n { font-family: var(--font-mono); font-size: var(--fs-16, 16px); font-weight: var(--w-strong); color: var(--text-1); }
  .n.quiet { color: var(--text-3); }
  .what { font-size: var(--fs-12); color: var(--text-2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .mode {
    display: inline-flex; align-items: center; gap: 4px; align-self: center; height: 20px; padding: 0 var(--s-2); border-radius: 10px;
    font-size: var(--fs-11); color: var(--text-1); background: var(--bg-3); white-space: nowrap;
  }
  .mode[data-mode="smart"] { background: var(--accent-wash); }
  .mode :global(svg) { color: var(--accent); }
  .tiles, .loads { list-style: none; margin: 0; padding: 0; display: flex; flex-wrap: wrap; gap: var(--s-1); }
  .tile, .load {
    display: inline-flex; align-items: center; gap: 5px; height: 22px; padding: 0 var(--s-2); border-radius: 11px;
    background: var(--bg-3); color: var(--text-2); font-size: var(--fs-11); white-space: nowrap;
  }
  .tile b, .load b { font-family: var(--font-mono); font-weight: var(--w-medium); color: var(--text-1); }
  .tile :global(svg), .load :global(svg) { color: var(--text-2); }
  .load { background: none; border: 1px solid var(--border-subtle); }
  .load.part { border-style: dashed; }
  .acts { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-2); min-width: 0; }
  .btn {
    display: inline-flex; align-items: center; gap: var(--s-1); height: 28px; padding: 0 var(--s-3); border-radius: var(--radius-sm);
    border: 1px solid var(--border-subtle); background: none; color: var(--text-1); font: inherit; font-size: var(--fs-12); cursor: pointer; white-space: nowrap;
  }
  .btn:hover { background: var(--bg-3); }
  .btn.on { background: var(--bg-3); border-color: var(--border-control); }
  .btn:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .slim {
    display: flex; align-items: center; gap: var(--s-2); height: 28px; padding: 0 var(--s-3) 0 var(--s-2); min-width: 0; max-width: 100%;
    border-radius: var(--radius-sm); border: 1px solid var(--border-subtle); background: none; color: var(--text-2);
    font: inherit; font-size: var(--fs-12); cursor: pointer; text-align: left;
  }
  .slim:hover { background: var(--bg-3); color: var(--text-1); }
  .slim.on { background: var(--accent-wash); border-color: color-mix(in oklch, var(--accent) 55%, transparent); color: var(--text-1); }
  .slim:focus-visible { outline: 0; box-shadow: var(--focus-ring); }
  .knob { position: relative; flex: none; width: 22px; height: 12px; border-radius: 6px; background: var(--bg-4); transition: background var(--dur-fast); }
  .knob i { position: absolute; top: 2px; left: 2px; width: 8px; height: 8px; border-radius: 50%; background: var(--text-3); transition: transform var(--dur-fast) var(--ease-out), background var(--dur-fast); }
  .slim.on .knob { background: var(--accent); }
  .slim.on .knob i { transform: translateX(10px); background: var(--accent-ink); }
  .lb { flex: none; font-weight: var(--w-medium); }
  .sub { flex: 1; min-width: 0; color: var(--text-2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .next { margin: 0; font-size: var(--fs-11); color: var(--text-2); }
</style>
