<!-- Developer pane lab (see lab.svelte.ts): one pane at a chosen width, with sample data for ChangesPane. -->
<script lang="ts">
  import { Button } from "../../lib/ui";
  import { isTauri } from "../../lib/ipc/index";
  import { lab, type LabPane } from "./lab.svelte";
  import ChangesPane, { type ChangedFile } from "./ChangesPane.svelte";
  import FilesPane from "./FilesPane.svelte";
  import PreviewPane from "../browser/PreviewPane.svelte";
  import TerminalPane from "../terminal/TerminalPane.svelte";

  const PANES: LabPane[] = ["changes", "preview", "terminal", "files"];
  const WIDTHS = [360, 600, 900];
  // Sample data for the browser lab only (made up Tideline files).
  const LOCAL_DAY_TURN = `diff --git a/src/streaks/localDay.ts b/src/streaks/localDay.ts
--- a/src/streaks/localDay.ts
+++ b/src/streaks/localDay.ts
@@ -4,4 +4,4 @@ const FORMAT = (zone: string) => new Intl.DateTimeFormat("en-CA", { timeZone: zone });
 export function localDay(at: Date | string, zone: string): string {
   const instant = typeof at === "string" ? new Date(at) : at;
-  return instant.toISOString().slice(0, 10);
+  return FORMAT(zone).format(instant);
 }
`;
  const sample: ChangedFile[] = [
    { path: "src/streaks/count.ts", status: "M" },
    { path: "src/streaks/localDay.ts", status: "M", diff: LOCAL_DAY_TURN },
    { path: "tests/streaks/timezone.test.ts", status: "U" },
  ];
</script>

<section class="lab" aria-label="Pane lab" data-testid="pane-lab">
  <header>
    <strong>Panel panes</strong>
    <div class="seg" role="group" aria-label="Pane">
      {#each PANES as p (p)}<button type="button" class:on={lab.pane === p} aria-pressed={lab.pane === p} onclick={() => (lab.pane = p)}>{p}</button>{/each}
    </div>
    <div class="seg" role="group" aria-label="Width">
      {#each WIDTHS as w (w)}<button type="button" class:on={lab.width === w} aria-pressed={lab.width === w} onclick={() => (lab.width = w)}>{w}</button>{/each}
    </div>
    <Button size="sm" variant="ghost" onclick={() => (lab.open = false)}>Back to Files</Button>
  </header>
  <div class="stage">
    <div class="box" style:width="{lab.width}px">
      {#key lab.pane}
        {#if lab.pane === "changes"}<ChangesPane files={sample} chatId="lab" branch={isTauri ? undefined : "longhaul/streak-local-day"} />
        {:else if lab.pane === "preview"}<PreviewPane chatId="lab" initialUrl="http://localhost:5173/today" />
        {:else if lab.pane === "terminal"}<TerminalPane chatId="lab" agentCommands={["pnpm test", "pnpm dev"]} />
        {:else}<FilesPane />{/if}
      {/key}
    </div>
  </div>
</section>

<style>
  .lab { flex: 1; min-height: 0; display: flex; flex-direction: column; background: var(--bg-0); }
  header { display: flex; align-items: center; gap: var(--s-4); height: 40px; padding: 0 var(--s-4); flex: none; border-bottom: 1px solid var(--border-subtle); color: var(--text-1); }
  .seg { display: flex; gap: var(--s-0); padding: var(--s-0); border-radius: var(--radius-sm); background: var(--bg-2); }
  .seg button { height: 22px; padding: 0 var(--s-2); border: 0; border-radius: var(--radius-xs); background: transparent; color: var(--text-2); font: inherit; font-size: var(--fs-12); cursor: pointer; }
  .seg button.on { background: var(--bg-4); color: var(--text-1); }
  .stage { flex: 1; min-height: 0; display: flex; justify-content: flex-end; overflow: hidden; }
  .box { height: 100%; max-width: 100%; display: flex; flex-direction: column; border-left: 1px solid var(--border-strong); background: var(--bg-1); }
</style>
