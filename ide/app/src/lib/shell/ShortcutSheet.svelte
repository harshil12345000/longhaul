<!-- Ctrl+/ : every global shortcut in one sheet. Combos that do the same thing share a row. -->
<script lang="ts">
  import { app } from "../state/app.svelte";
  import { Dialog, Kbd } from "../ui";
  import { shellShortcuts } from "./keyboard";

  const rows: Array<{ title: string; keys: string[] }> = [];
  for (const s of shellShortcuts()) {
    const row = rows.find((r) => r.title === s.title);
    if (row) row.keys.push(s.keys);
    else rows.push({ title: s.title, keys: [s.keys] });
  }
  rows.push(
    { title: "Move in a list or the palette", keys: ["ArrowUp", "ArrowDown"] },
    { title: "Run the highlighted command", keys: ["Enter"] },
    { title: "Close a dialog, menu or the palette", keys: ["Esc"] },
  );
</script>

<Dialog bind:open={app.shortcutsOpen} title="Keyboard shortcuts" size="md" data-testid="shortcut-sheet">
  <dl>
    {#each rows as r (r.title)}
      <div class="row">
        <dt>{r.title}</dt>
        <dd>
          {#each r.keys as k, i (k)}{#if i > 0}<span class="or">{r.keys[0].startsWith("Arrow") ? "" : "or"}</span>{/if}<Kbd keys={k} />{/each}
        </dd>
      </div>
    {/each}
  </dl>
</Dialog>

<style>
  dl { margin: 0; display: flex; flex-direction: column; }
  .row { display: flex; align-items: center; justify-content: space-between; gap: var(--s-4); min-height: 34px; border-bottom: 1px solid var(--border-subtle); }
  .row:last-child { border-bottom: 0; }
  dt { color: var(--text-1); }
  dd { margin: 0; display: flex; align-items: center; gap: var(--s-2); }
  .or { font-size: var(--fs-11); color: var(--text-3); }
</style>
