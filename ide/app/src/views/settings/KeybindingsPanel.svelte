<!-- Shortcuts. Click a shortcut, press the new keys. Conflicts are named and need a click to resolve; a shortcut
     that would hijack typing or Windows is refused with a reason. Every change saves at once and can be undone. -->
<script lang="ts">
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import { app } from "../../lib/state/app.svelte";
  import { prefs } from "../../lib/state/prefs.svelte";
  import { Button, IconButton, Kbd } from "../../lib/ui";
  import Section from "./Section.svelte";
  import Panel from "./Panel.svelte";
  import { sv } from "./screen.svelte";
  import { actionLabel, capture, findConflict, resetAllPatch, rowsFor } from "./keybindings.logic";
  import type { KeyRow } from "./keybindings.logic";
  import { matchesQuery } from "./settings.logic";

  const bindings = $derived(app.settings!.keybindings);
  const rows = $derived(rowsFor(bindings));
  const wholeTable = $derived(matchesQuery(sv.query, "keybindings shortcuts keys hotkeys record bind conflict reset"));
  const shown = $derived(wholeTable ? rows : rows.filter((r) => matchesQuery(sv.query, `${r.label} ${r.keys} ${r.action}`)));
  const anyChanged = $derived(rows.some((r) => r.changed));

  let recording = $state<string | null>(null);
  let held = $state<string[]>([]);
  let message = $state<{ action: string; text: string } | null>(null);
  let pending = $state<{ action: string; combo: string; other: string } | null>(null);

  function start(action: string) {
    recording = action;
    held = [];
    message = null;
    pending = null;
  }
  function stop() {
    recording = null;
    held = [];
  }

  async function finish(action: string, combo: string) {
    const other = findConflict(bindings, action, combo);
    if (other) {
      pending = { action, combo, other: other.action };
      message = null;
      return;
    }
    pending = null;
    message = null;
    await sv.change({ keybindings: [{ action, keys: combo }] });
  }

  async function replace() {
    if (!pending) return;
    const p = pending;
    pending = null;
    await sv.change({ keybindings: [{ action: p.other, keys: "" }, { action: p.action, keys: p.combo }] });
  }

  function reset(r: KeyRow) {
    pending = null;
    message = null;
    void sv.change({ keybindings: [{ action: r.action, keys: r.def }] });
  }

  function resetAll() {
    pending = null;
    message = null;
    void sv.change({ keybindings: resetAllPatch(bindings) });
  }

  // While a shortcut is being recorded, keys go to the recorder and nowhere else (not to the shell shortcuts).
  $effect(() => {
    const action = recording;
    if (action === null) return;
    const down = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopImmediatePropagation();
      if (e.repeat) return;
      const c = capture(e);
      if (c.kind === "held") held = c.mods;
      else if (c.kind === "cancel") stop();
      else if (c.kind === "clear") {
        stop();
        void sv.change({ keybindings: [{ action, keys: "" }] });
      } else if (c.kind === "invalid") {
        held = [];
        message = { action, text: c.reason };
      } else {
        stop();
        void finish(action, c.combo);
      }
    };
    const up = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopImmediatePropagation();
      const mods: string[] = [];
      if (e.ctrlKey) mods.push("Ctrl");
      if (e.altKey) mods.push("Alt");
      if (e.shiftKey) mods.push("Shift");
      held = mods;
    };
    window.addEventListener("keydown", down, true);
    window.addEventListener("keyup", up, true);
    return () => {
      window.removeEventListener("keydown", down, true);
      window.removeEventListener("keyup", up, true);
    };
  });
</script>

<Section group="keybindings">
  {#if sv.visible("keybindings.table") || shown.length > 0}
    <Panel title="Shortcuts" data-testid="keybindings">
      {#snippet actions()}
        {#if anyChanged}
          <Button size="sm" variant="ghost" onclick={resetAll} data-testid="keybinding-reset-all">
            {#snippet icon()}<RotateCcw size={13} />{/snippet}
            Reset all
          </Button>
        {/if}
      {/snippet}
      {#if shown.length === 0}
        <p class="none">No shortcut matches that search.</p>
      {:else}
        <ul class="list" role="list">
          {#each shown as r (r.action)}
            {@const rec = recording === r.action}
            {@const msg = message?.action === r.action ? message.text : null}
            {@const clash = pending?.action === r.action ? pending : null}
            <li class="krow" class:rec data-testid="keybinding-row-{r.action}">
              <span class="label">{r.label}{#if prefs.advanced}<span class="aid" data-testid="keybinding-id-{r.action}">{r.action}</span>{/if}</span>
              <div class="cell">
                <button
                  type="button"
                  class="kbtn"
                  class:rec
                  data-testid="keybinding-record-{r.action}"
                  onclick={() => start(r.action)}
                  onblur={() => rec && stop()}
                >
                  <span class="sr">{r.label}, shortcut:</span>
                  {#if rec}
                    <span class="recording" data-testid="keybinding-recording">{held.length ? `${held.join("+")}+…` : "Press the new keys"}</span>
                  {:else if r.keys}
                    <span class="keys" data-testid="keybinding-keys-{r.action}" data-keys={r.keys}><Kbd keys={r.keys} /></span>
                  {:else}
                    <span class="unset" data-testid="keybinding-keys-{r.action}" data-keys="">Not set</span>
                  {/if}
                </button>
                <span class="slot">
                  {#if r.changed && !rec}
                    <IconButton label={r.def ? `Back to ${r.def}` : "Back to no shortcut"} size="sm" onclick={() => reset(r)} data-testid="keybinding-reset-{r.action}"><RotateCcw size={13} /></IconButton>
                  {/if}
                </span>
              </div>
              {#if rec && !msg}
                <p class="hint">Press the keys together. Backspace removes the shortcut, Escape cancels.</p>
              {/if}
              {#if msg}
                <p class="msg" role="alert" data-testid="keybinding-message">{msg}</p>
              {/if}
              {#if clash}
                <div class="conflict" role="alert" data-testid="keybinding-conflict">
                  <p><Kbd keys={clash.combo} size="sm" /> already belongs to <strong>{actionLabel(clash.other)}</strong>. Use it here and clear it there?</p>
                  <div class="acts">
                    <Button size="sm" variant="primary" onclick={replace} data-testid="keybinding-conflict-replace">Replace</Button>
                    <Button size="sm" onclick={() => (pending = null)} data-testid="keybinding-conflict-cancel">Cancel</Button>
                  </div>
                </div>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
    </Panel>
  {/if}
</Section>

<style>
  .none { margin: 0; padding: var(--s-5); color: var(--text-3); }
  .list { list-style: none; margin: 0; padding: 0; }
  .krow { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: center; gap: var(--s-1) var(--s-4); padding: var(--s-2) var(--s-3) var(--s-2) var(--s-5); border-top: 1px solid var(--border-subtle); min-height: 42px; }
  .krow:first-child { border-top: 0; }
  .krow.rec { background: var(--accent-wash); }
  .label { color: var(--text-1); min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .aid { margin-left: var(--s-3); font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); }
  .cell { display: flex; align-items: center; gap: var(--s-1); }
  .kbtn {
    display: inline-flex;
    align-items: center;
    justify-content: flex-end;
    min-width: 168px;
    height: calc(var(--control-height) + 2px);
    padding: 0 var(--s-3);
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: transparent;
    cursor: pointer;
    transition: background var(--dur-instant) var(--ease-out), border-color var(--dur-instant) var(--ease-out);
  }
  .kbtn:hover { background: var(--bg-3); border-color: var(--border-strong); }
  .kbtn.rec { background: var(--bg-1); border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-wash); }
  .sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; }
  .kbtn { position: relative; }
  .keys { display: inline-flex; }
  .unset { color: var(--text-3); font-size: var(--fs-12); }
  .recording { font-family: var(--font-mono); font-size: var(--fs-12); color: var(--text-1); }
  .slot { display: inline-flex; width: calc(var(--control-height) - 6px); }
  .hint, .msg { grid-column: 1 / -1; margin: 0 0 var(--s-1); font-size: var(--fs-12); color: var(--text-3); text-align: right; }
  .msg { color: var(--danger); }
  .conflict { grid-column: 1 / -1; display: flex; align-items: center; justify-content: space-between; gap: var(--s-4); flex-wrap: wrap; margin: var(--s-1) 0 var(--s-2); padding: var(--s-3) var(--s-4); border: 1px solid color-mix(in oklch, var(--warn) 45%, transparent); border-radius: var(--radius-sm); background: color-mix(in oklch, var(--warn) 9%, transparent); }
  .conflict p { margin: 0; color: var(--text-1); line-height: 22px; text-wrap: pretty; }
  .conflict p :global(.kbd-group) { vertical-align: middle; margin-right: var(--s-1); }
  .acts { display: flex; gap: var(--s-2); }
</style>
