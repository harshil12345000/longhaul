<script lang="ts">
  import { app } from "../../lib/state/app.svelte";
  import Section from "./Section.svelte";
  import Panel from "./Panel.svelte";
  import Row from "./Row.svelte";
  import RangeField from "./RangeField.svelte";
  import Segmented from "./Segmented.svelte";
  import SettingSwitch from "./SettingSwitch.svelte";
  import { sv } from "./screen.svelte";

  const e = $derived(app.settings!.editor);
  const size = $derived(sv.num("editor.font_size", e.font_size));
  const tabs = $derived.by(() => {
    const base = [2, 4, 8];
    if (!base.includes(e.tab_size)) base.push(e.tab_size);
    return base.sort((a, b) => a - b).map((n) => ({ value: String(n), label: String(n) }));
  });
  const lines = [
    "function total(lines) {",
    "\tlet sum = 0;",
    "\tfor (const l of lines) {",
    "\t\tsum += l.qty * l.price; // Quantity, not the number of lines: the badge showed 1 for two mugs.",
    "\t}",
    "\treturn sum;",
    "}",
  ];
</script>

<Section group="editor">
  {#if sv.visible("editor.preview")}
    <Panel flush={false} data-testid="editor-preview">
      <div class="code" style:font-size="{size}px" style:tab-size={e.tab_size} aria-hidden="true">
        <div class="lines">
          {#each lines as line, i (i)}
            <div class="ln" class:wrap={e.word_wrap}>
              {#if e.line_numbers}<span class="no">{i + 1}</span>{/if}
              <span class="txt">{line}</span>
            </div>
          {/each}
        </div>
        {#if e.minimap}
          <div class="map"><i style:width="62%"></i><i style:width="38%"></i><i style:width="54%"></i><i style:width="90%"></i><i style:width="30%"></i><i style:width="44%"></i><i style:width="12%"></i></div>
        {/if}
      </div>
    </Panel>
  {/if}
  {#if sv.any("editor.font_size", "editor.tab_size", "editor.word_wrap", "editor.minimap", "editor.line_numbers")}
    <Panel>
      <Row id="editor.font_size"><RangeField path="editor.font_size" format={(v) => `${v} px`} testid="setting-editor.font_size" /></Row>
      <Row id="editor.tab_size">
        {#key sv.rev}
          <Segmented items={tabs} value={String(e.tab_size)} label="Tab width" onchange={(v) => sv.set("editor.tab_size", Number(v))} data-testid="setting-editor.tab_size" />
        {/key}
      </Row>
      <Row id="editor.word_wrap"><SettingSwitch path="editor.word_wrap" testid="setting-editor.word_wrap" /></Row>
      <Row id="editor.minimap"><SettingSwitch path="editor.minimap" testid="setting-editor.minimap" /></Row>
      <Row id="editor.line_numbers"><SettingSwitch path="editor.line_numbers" testid="setting-editor.line_numbers" /></Row>
    </Panel>
  {/if}
</Section>

<style>
  .code { display: flex; gap: var(--s-4); padding: var(--s-3) var(--s-4); background: var(--bg-1); border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); font-family: var(--font-mono); line-height: var(--lh-code); color: var(--text-1); overflow: hidden; user-select: none; }
  .lines { flex: 1; min-width: 0; }
  .ln { display: flex; gap: var(--s-4); white-space: pre; }
  .ln.wrap { white-space: pre-wrap; overflow-wrap: anywhere; }
  .no { flex: none; min-width: 2ch; text-align: right; color: var(--text-3); }
  .txt { min-width: 0; }
  .map { flex: none; display: flex; flex-direction: column; gap: 4px; align-items: flex-start; width: 56px; padding-top: var(--s-1); border-left: 1px solid var(--border-subtle); padding-left: var(--s-3); }
  .map i { display: block; height: 3px; border-radius: 1px; background: var(--bg-4); }
</style>
