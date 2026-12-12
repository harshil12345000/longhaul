<!-- A small copy of the app in the theme, density, text sizes and accent the person is choosing. It re-declares
     the design tokens on its own root (data-theme, data-density, font tokens, accent), so everything inside,
     including the real Button and Chip, follows the choices without touching the rest of the screen. -->
<script lang="ts">
  import { Button, Chip, Kbd, StatusGlyph, WheelMark } from "../../lib/ui";
  import { accentFor } from "./settings.logic";
  import { app } from "../../lib/state/app.svelte";

  interface Props {
    theme: "dark" | "light";
    density: "comfortable" | "compact";
    uiSize: number;
    codeSize: number;
    hue: number;
  }
  let { theme, density, uiSize, codeSize, hue }: Props = $props();

  const accent = $derived(accentFor(hue, theme));
  const vars = $derived(
    [
      `--fs-11:${(uiSize * 11) / 13}px`, `--fs-12:${(uiSize * 12) / 13}px`, `--fs-13:${uiSize}px`,
      `--fs-14:${(uiSize * 14) / 13}px`, `--fs-16:${(uiSize * 16) / 13}px`,
      `--pv-code:${codeSize}px`,
      `--accent:${accent.accent}`, `--accent-ink:${accent.ink}`, `--accent-wash:${accent.wash}`,
    ].join(";"),
  );
</script>

<div class="pv" data-theme={theme} data-density={density} style={vars} aria-hidden="true" inert data-testid="appearance-preview">
  <div class="title">
    <WheelMark size={13} />
    <span class="word">longhaul</span>
    <span class="sep">/</span>
    <span class="proj">{app.projectName || "my-project"}</span>
    <span class="grow"></span>
    <Kbd keys="Ctrl+K" size="sm" />
  </div>
  <div class="body">
    <div class="rail"><i class="on"></i><i></i><i></i></div>
    <div class="side">
      <p class="cap">Autopilot</p>
      <div class="item sel"><StatusGlyph status="running" size={13} label="" /><span class="t">Make checkout pass</span></div>
      <div class="item"><StatusGlyph status="retired" size={13} label="" /><span class="t">Speed up pricing</span></div>
      <div class="item"><StatusGlyph status="needs_you" size={13} label="" /><span class="t">Cart badge count</span></div>
    </div>
    <div class="main">
      <div class="tab"><span>Autopilot</span></div>
      <div class="content">
        <h4>Make checkout pass every check</h4>
        <div class="chips"><Chip status="running">Running</Chip><Chip>3 of 7 steps</Chip></div>
        <pre class="code"><span class="k">const</span> total = lines.reduce(sum, 0);</pre>
        <div class="btns"><Button variant="primary" size="sm">Approve plan</Button><Button size="sm">Not now</Button></div>
      </div>
    </div>
  </div>
</div>

<style>
  .pv {
    display: flex;
    flex-direction: column;
    height: 212px;
    background: var(--bg-0);
    color: var(--text-1);
    font-size: var(--fs-13);
    line-height: var(--lh-ui);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-md);
    overflow: hidden;
    user-select: none;
  }
  .title { display: flex; align-items: center; gap: var(--s-2); height: 26px; padding: 0 var(--s-3); border-bottom: 1px solid var(--border-subtle); flex: none; color: var(--text-2); font-size: var(--fs-12); }
  .word { font-weight: var(--w-strong); font-variation-settings: "wdth" 88; letter-spacing: var(--tracking-display); color: var(--text-1); }
  .sep { color: var(--text-3); }
  .proj { font-weight: var(--w-medium); color: var(--text-1); }
  .grow { flex: 1; }
  .body { display: flex; flex: 1; min-height: 0; }
  .rail { display: flex; flex-direction: column; align-items: center; gap: var(--s-2); width: 30px; padding-top: var(--s-3); border-right: 1px solid var(--border-subtle); flex: none; }
  .rail i { width: 14px; height: 14px; border-radius: var(--radius-xs); background: var(--bg-3); }
  .rail i.on { background: var(--bg-4); outline: 1px solid var(--border-strong); }
  .side { width: 36%; max-width: 176px; padding: var(--s-2); background: var(--bg-1); border-right: 1px solid var(--border-subtle); flex: none; min-width: 0; }
  .cap { margin: var(--s-1) var(--s-2) var(--s-2); font-size: var(--fs-12); font-weight: var(--w-strong); color: var(--text-2); }
  .item { display: flex; align-items: center; gap: var(--s-2); height: var(--row-height); padding: 0 var(--s-2); border-radius: var(--radius-sm); color: var(--text-1); min-width: 0; }
  .item.sel { background: var(--bg-4); }
  .t { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .main { flex: 1; min-width: 0; background: var(--bg-1); display: flex; flex-direction: column; }
  .tab { display: flex; align-items: center; height: 26px; border-bottom: 1px solid var(--border-subtle); background: var(--bg-0); flex: none; }
  .tab span { position: relative; display: inline-flex; align-items: center; height: 100%; padding: 0 var(--s-4); background: var(--bg-1); border-right: 1px solid var(--border-subtle); font-size: var(--fs-12); font-weight: var(--w-medium); }
  .tab span::before { content: ""; position: absolute; left: 0; right: 0; top: 0; height: 2px; background: var(--accent); }
  .content { padding: var(--s-4); display: flex; flex-direction: column; gap: var(--s-3); min-height: 0; overflow: hidden; }
  h4 { margin: 0; font-size: var(--fs-14); font-weight: var(--w-strong); letter-spacing: var(--tracking-display); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .chips { display: flex; gap: var(--s-2); }
  .code { margin: 0; padding: var(--s-2) var(--s-3); background: var(--bg-2); border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); font-family: var(--font-mono); font-size: var(--pv-code); line-height: var(--lh-code); color: var(--text-2); overflow: hidden; white-space: pre; }
  .code .k { color: var(--accent-text); }
  .btns { display: flex; gap: var(--s-2); }
</style>
