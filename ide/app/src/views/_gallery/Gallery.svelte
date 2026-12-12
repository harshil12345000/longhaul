<!-- Every primitive in both themes side by side, in comfortable or compact density. The visual test. -->
<script lang="ts">
  import {
    Badge, Button, Card, Checkbox, Chip, ContextMenu, Dialog, Divider, EmptyState, Icon, IconButton, Input, Kbd, Menu,
    Meter, Select, Skeleton, Slider, Spinner, SplitPane, StatusGlyph, Switch, Tabs, Textarea, WheelMark, Why, toast,
  } from "../../lib/ui";
  import type { MenuEntry, Status } from "../../lib/ui";
  import Plus from "@lucide/svelte/icons/plus";
  import Search from "@lucide/svelte/icons/search";
  import Copy from "@lucide/svelte/icons/copy";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Ellipsis from "@lucide/svelte/icons/ellipsis";

  let compact = $state(false);
  let dialog = $state(false);
  let text = $state("night-run-12");
  let bad = $state("rm -rf /");
  let note = $state("Keep the receipt email under 20 lines.");
  let model = $state("sonnet");
  let check = $state(true);
  let sw = $state(true);
  let radius = $state(6);
  let space = $state(4);
  let tab = $state("overview");

  const statuses: Status[] = ["running", "quota", "needs_you", "retired", "parked", "failed", "pending"];
  const models = [
    { value: "haiku", label: "Haiku", hint: "fastest, fewest tokens" },
    { value: "sonnet", label: "Sonnet", hint: "balanced" },
    { value: "opus", label: "Opus", hint: "most capable, more tokens" },
  ];
  const menu: MenuEntry[] = [
    { label: "Rename", icon: Pencil, keys: "F2", onSelect: () => toast("Renamed") },
    { label: "Copy id", icon: Copy, keys: "Ctrl+C", onSelect: () => toast({ kind: "success", title: "Copied night-run-12" }) },
    { label: "Show finished runs", checked: true },
    { kind: "separator" },
    { label: "Delete run", icon: Trash2, danger: true, onSelect: () => toast({ kind: "danger", title: "Run deleted", action: { label: "Undo", run: () => toast("Restored") } }) },
  ];
</script>

{#snippet board(theme: "dark" | "light")}
  <div class="board" data-theme={theme} data-testid="gallery-{theme}">
    <h2 class="theme">{theme === "dark" ? "Dark" : "Light"}</h2>

    <section>
      <h3>Buttons</h3>
      <div class="row">
        <Button variant="primary" data-testid={theme === "dark" ? "g-button-primary" : undefined}>Approve plan and start</Button>
        <Button>Open a project</Button>
        <Button variant="ghost">Cancel</Button>
        <Button variant="danger">Stop run</Button>
      </div>
      <div class="row">
        <Button size="sm">{#snippet icon()}<Plus size={14} />{/snippet}New run</Button>
        <Button loading>Saving</Button>
        <Button disabled>Disabled</Button>
        <Button size="sm" variant="ghost">{#snippet trailing()}<Kbd keys="Ctrl+Enter" size="sm" />{/snippet}Submit</Button>
        <IconButton label="Search" keys="Ctrl+K"><Search size={16} /></IconButton>
        <IconButton label="More" active><Ellipsis size={16} /></IconButton>
      </div>
    </section>

    <section>
      <h3>Fields</h3>
      <div class="grid2">
        <Input label="Run name" bind:value={text} mono />
        <Input label="Allowed command" bind:value={bad} invalid message="This command can delete files. Pick a narrower pattern." mono />
        <Input label="Search" placeholder="Filter obligations">{#snippet icon()}<Search size={14} />{/snippet}</Input>
        <Select label="Builder model" showLabel items={models} bind:value={model} />
      </div>
      <Textarea label="Note for the builder" bind:value={note} rows={2} />
    </section>

    <section>
      <h3>Choices</h3>
      <div class="grid2">
        <div class="stack">
          <Checkbox label="Keep the machine awake while a run is going" bind:checked={check} />
          <Checkbox label="Play a sound" hint="Only when a run needs you" />
          <Checkbox label="Not available" disabled />
        </div>
        <div class="stack">
          <Switch label="Restore the last session" hint="Reopens the project and tabs" bind:checked={sw} data-testid={theme === "dark" ? "g-switch" : undefined} />
          <Switch label="Compact density" checked={compact} onchange={(v) => (compact = v)} />
        </div>
      </div>
      <div class="grid2">
        <Slider label="Corner radius" bind:value={radius} min={0} max={16} format={(v) => `${v}px`} incumbent={6} band={[4, 8]} tick={10} data-testid={theme === "dark" ? "g-slider" : undefined} />
        <Slider label="Space unit" bind:value={space} min={2} max={8} format={(v) => `${v}px`} band={[3, 6]} hatched />
      </div>
    </section>

    <section>
      <h3>Tabs</h3>
      <Tabs label="Inspector" bind:value={tab} items={[
        { id: "overview", label: "Overview" },
        { id: "closure", label: "Closure", count: 14 },
        { id: "oracle", label: "Oracle" },
        { id: "diff", label: "Diff", dirty: true },
      ]} />
      <Tabs label="Mode" variant="pills" value="split" items={[{ id: "split", label: "Split" }, { id: "unified", label: "Unified" }]} />
    </section>

    <section>
      <h3>Status</h3>
      <div class="row">
        {#each statuses as s (s)}<Chip status={s}>{s.replace("_", " ")}</Chip>{/each}
      </div>
      <div class="row">
        <Chip tone="verified">tests pass</Chip>
        <Chip tone="refuted">mobile nav overlaps</Chip>
        <Chip tone="provisional">unverified</Chip>
        <Chip tone="opinion">opinion</Chip>
        <Chip mono>O-7</Chip>
        <Chip tone="accent">critical path</Chip>
      </div>
      <div class="row">
        {#each statuses as s (s)}<StatusGlyph status={s} size={16} />{/each}
        <Divider vertical />
        <Badge count={3} /><Badge count={128} tone="warn" /><Badge /><Badge count={2} tone="neutral" />
        <Divider vertical />
        <WheelMark size={20} />
        <Spinner />
      </div>
      <div class="row meters">
        <span class="mg"><span class="ml">Claude</span><Meter value={0.62} label="Claude quota" /><span class="mono">62%</span></span>
        <span class="mg"><span class="ml">Codex</span><Meter value={0.3} estimated label="Codex quota" /><span class="mono">~30%</span></span>
        <span class="mg"><span class="ml">Fuel</span><Meter value={0.86} label="Steering fuel" width={80} /><span class="mono">86%</span></span>
        <span class="mg"><span class="ml">Tokens</span><Meter value={0.97} label="Tokens" width={80} /><span class="mono">97%</span></span>
      </div>
    </section>

    <section>
      <h3>Overlays</h3>
      <div class="row">
        <Menu items={menu}>
          {#snippet trigger(props)}<Button {...props}>Run actions</Button>{/snippet}
        </Menu>
        <Button onclick={() => (dialog = true)} data-testid={theme === "dark" ? "g-open-dialog" : undefined}>Open a dialog</Button>
        <Button data-testid={theme === "dark" ? "g-show-toast" : undefined} onclick={() => toast({ kind: "success", title: "Plan approved", description: "The run starts after the oracles are pinned." })}>Show a toast</Button>
        <ContextMenu items={menu}><span class="ctx">Right click here</span></ContextMenu>
      </div>
      <p class="muted">Task 04 was paused. <Why reason="It failed its automatic check twice with the same error, so the agent stopped to avoid wasting your usage." evidence={[{ label: "The failing check output" }, { label: "Both tries" }]} advanced={"obligation O-4\nreopens 1 · escalations 1 · attempts 2\nexit: check_failed (same hash)"} /></p>
      <div class="row keys"><Kbd keys="Ctrl+K" /><Kbd keys="Ctrl+Shift+Space" /><Kbd keys="Alt+ArrowLeft" /><Kbd keys="Esc" pressed /></div>
    </section>

    <section>
      <h3>Cards and states</h3>
      <div class="grid2">
        <Card>
          <div class="cardhead"><StatusGlyph status="needs_you" /><strong>O-4 Receipt email</strong></div>
          <p class="muted">The builder asks whether the receipt should list taxes per line.</p>
          <div class="row"><Button size="sm" variant="primary">Answer</Button><Button size="sm" variant="ghost">Later</Button></div>
        </Card>
        <Card interactive selected>
          <div class="cardhead"><StatusGlyph status="running" /><strong>O-7 Checkout flow</strong></div>
          <Skeleton lines={2} delay={0} />
        </Card>
      </div>
      <div class="grid2">
        <Card padding="none"><EmptyState compact title="No runs yet" body="Start one from a plan. It keeps only the steps that pass their checks.">{#snippet actions()}<Button variant="primary" size="sm">Start a run</Button>{/snippet}</EmptyState></Card>
        <Card padding="none"><EmptyState compact tone="error" title="Could not load the ledger" body="The kernel stopped answering. Your work is saved.">{#snippet actions()}<Button size="sm">Try again</Button>{/snippet}</EmptyState></Card>
      </div>
      <div class="split">
        <SplitPane size={40}>
          {#snippet first()}<div class="pane">Obligations</div>{/snippet}
          {#snippet second()}<div class="pane">Inspector</div>{/snippet}
        </SplitPane>
      </div>
      <div class="row"><Icon name="MessageSquare" /><Icon name="Play" /><Icon name="Network" /><Icon name="ListChecks" /><Icon name="Palette" /><Icon name="FolderTree" /><Icon name="SquareTerminal" /><Icon name="Globe" /><Icon name="Settings" /></div>
    </section>
  </div>
{/snippet}

<div class="gallery" data-testid="gallery" data-density={compact ? "compact" : "comfortable"}>
  <header class="top">
    <div>
      <h1>Design gallery</h1>
      <p class="muted">Every primitive in both themes. Use it to check spacing, contrast and density.</p>
    </div>
    <Switch label="Compact density" bind:checked={compact} data-testid="g-density" />
  </header>
  <div class="boards">
    {@render board("dark")}
    {@render board("light")}
  </div>
</div>

<Dialog bind:open={dialog} title="Stop this run?" description="Running episodes finish their current step, then the run parks. Nothing that passed is lost.">
  <p class="muted">You can resume it later from Mission control.</p>
  {#snippet footer()}
    <Button variant="ghost" onclick={() => (dialog = false)}>Keep running</Button>
    <Button variant="danger" onclick={() => { dialog = false; toast("Run parked"); }}>Stop run</Button>
  {/snippet}
</Dialog>

<style>
  .gallery { padding: var(--s-6); display: flex; flex-direction: column; gap: var(--s-5); user-select: text; }
  .top { display: flex; align-items: flex-end; justify-content: space-between; gap: var(--s-6); }
  h1 { margin: 0; font-size: var(--fs-20); font-weight: var(--w-strong); letter-spacing: var(--tracking-display); }
  .boards { display: grid; grid-template-columns: repeat(auto-fit, minmax(440px, 1fr)); gap: var(--s-5); }
  .board { background: var(--bg-1); color: var(--text-1); border: 1px solid var(--border-subtle); border-radius: var(--radius-lg); padding: var(--s-5); display: flex; flex-direction: column; gap: var(--s-6); min-width: 0; }
  .theme { margin: 0; font-size: var(--fs-14); font-weight: var(--w-strong); }
  section { display: flex; flex-direction: column; gap: var(--s-3); min-width: 0; }
  h3 { margin: 0; font-size: var(--fs-12); font-weight: var(--w-medium); color: var(--text-3); }
  .row { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s-3); }
  .grid2 { display: grid; grid-template-columns: repeat(auto-fit, minmax(180px, 1fr)); gap: var(--s-4); align-items: start; }
  .stack { display: flex; flex-direction: column; gap: var(--s-1); }
  .meters { gap: var(--s-2) var(--s-5); font-size: var(--fs-12); }
  .mg { display: inline-flex; align-items: center; gap: var(--s-2); white-space: nowrap; }
  .ml { color: var(--text-2); }
  .mono { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-1); }
  .muted { color: var(--text-2); margin: 0; }
  .cardhead { display: flex; align-items: center; gap: var(--s-2); margin-bottom: var(--s-2); }
  .cardhead + .muted { margin-bottom: var(--s-4); }
  .ctx { padding: var(--s-2) var(--s-3); border: 1px dashed var(--border-strong); border-radius: var(--radius-sm); color: var(--text-2); font-size: var(--fs-12); }
  .split { height: 96px; border: 1px solid var(--border-subtle); border-radius: var(--radius-md); overflow: hidden; }
  .pane { height: 100%; display: flex; align-items: center; justify-content: center; color: var(--text-3); background: var(--bg-2); }
  .keys { gap: var(--s-4); }
</style>
