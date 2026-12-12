<script lang="ts">
  import { app } from "../../lib/state/app.svelte";
  import Section from "./Section.svelte";
  import Panel from "./Panel.svelte";
  import Row from "./Row.svelte";
  import NumberField from "./NumberField.svelte";
  import RangeField from "./RangeField.svelte";
  import SettingSwitch from "./SettingSwitch.svelte";
  import SettingText from "./SettingText.svelte";
  import { sv } from "./screen.svelte";
  import { SHELL_PRESETS, validateLine } from "./settings.logic";

  const t = $derived(app.settings!.terminal);
  const size = $derived(sv.num("terminal.font_size", t.font_size));
  const any = $derived(sv.any("terminal.shell", "terminal.font_family", "terminal.font_size", "terminal.scrollback", "terminal.cursor_blink"));
  const promptDir = $derived(app.cwd ? app.cwd.replace(/\//g, "\\") : "C:\\dev\\my-project");
</script>

<Section group="terminal">
  {#if any}
    <Panel>
      <Row id="terminal.shell" wide>
        <SettingText path="terminal.shell" mono placeholder="Default shell" validate={(v) => validateLine(v, 1024)} testid="setting-terminal.shell" />
        {#snippet below()}
          <div class="presets" role="group" aria-label="Common shells">
            {#each SHELL_PRESETS as p (p.value)}
              <button type="button" class="preset" class:on={t.shell === p.value} aria-pressed={t.shell === p.value} onclick={() => sv.set("terminal.shell", p.value)}>{p.label}</button>
            {/each}
            <button type="button" class="preset" class:on={t.shell === ""} aria-pressed={t.shell === ""} onclick={() => sv.set("terminal.shell", "")}>Default</button>
          </div>
        {/snippet}
      </Row>
      <Row id="terminal.font_family" wide>
        <SettingText path="terminal.font_family" mono validate={(v) => validateLine(v, 300)} testid="setting-terminal.font_family" />
      </Row>
      <Row id="terminal.font_size"><RangeField path="terminal.font_size" format={(v) => `${v} px`} testid="setting-terminal.font_size" /></Row>
      <Row id="terminal.scrollback"><NumberField path="terminal.scrollback" step={500} unit="lines" testid="setting-terminal.scrollback" /></Row>
      <Row id="terminal.cursor_blink"><SettingSwitch path="terminal.cursor_blink" testid="setting-terminal.cursor_blink" /></Row>
    </Panel>
    <Panel flush={false} data-testid="terminal-sample">
      <div class="term" style:font-family={t.font_family} style:font-size="{size}px" aria-hidden="true">
        <div><span class="dim">PS {promptDir}&gt;</span> pnpm test</div>
        <div><span class="ok">✓</span> cart total <span class="dim">3 ms</span></div>
        <div><span class="ok">✓</span> receipt text <span class="dim">2 ms</span></div>
        <div>Tests  12 passed</div>
        <div><span class="dim">PS {promptDir}&gt;</span> <span class="cursor" class:blink={t.cursor_blink}></span></div>
      </div>
    </Panel>
  {/if}
</Section>

<style>
  .presets { display: flex; flex-wrap: wrap; gap: var(--s-2); justify-content: flex-end; }
  .preset { height: 22px; padding: 0 var(--s-3); border: 1px solid var(--border-strong); border-radius: var(--radius-xs); background: transparent; color: var(--text-2); font-size: var(--fs-12); cursor: pointer; transition: background var(--dur-instant) var(--ease-out), color var(--dur-instant) var(--ease-out); }
  .preset:hover { background: var(--bg-3); color: var(--text-1); }
  .preset.on { background: var(--bg-4); color: var(--text-1); border-color: var(--border-control); }
  .term { padding: var(--s-4); background: var(--bg-0); border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); color: var(--text-1); line-height: var(--lh-code); overflow: hidden; user-select: none; }
  .term > div { white-space: pre; }
  .dim { color: var(--text-3); }
  .ok { color: var(--success); }
  .cursor { display: inline-block; width: 0.6em; height: 1.1em; vertical-align: text-bottom; background: var(--text-1); }
  .cursor.blink { animation: blink 1.1s steps(1) infinite; }
  @keyframes blink { 50% { opacity: 0; } }
  @media (prefers-reduced-motion: reduce) { .cursor.blink { animation: none; } }
  :global([data-motion="reduce"]) .cursor.blink { animation: none; }
</style>
