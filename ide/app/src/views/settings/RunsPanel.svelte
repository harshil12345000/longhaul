<script lang="ts">
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Info from "@lucide/svelte/icons/info";
  import Plus from "@lucide/svelte/icons/plus";
  import X from "@lucide/svelte/icons/x";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import { app } from "../../lib/state/app.svelte";
  import { prefs } from "../../lib/state/prefs.svelte";
  import { Button, Chip, IconButton, Input, Select } from "../../lib/ui";
  import Section from "./Section.svelte";
  import Panel from "./Panel.svelte";
  import Row from "./Row.svelte";
  import NumberField from "./NumberField.svelte";
  import SettingSelect from "./SettingSelect.svelte";
  import { sv } from "./screen.svelte";
  import { entry } from "./catalog";
  import { formatMinutes, modelChoices, validatePattern } from "./settings.logic";

  const r = $derived(app.settings!.runs);
  const MAX_JUDGES = 8;

  // Tries left per task are advanced detail: shown with "Show advanced detail", while searching, or when opened here.
  const ADVANCED = ["runs.attempts_per_obligation", "runs.escalations_per_obligation", "runs.reopens_per_obligation"];
  let advancedOpen = $state(false);
  const advancedShown = $derived(prefs.advanced || advancedOpen || sv.searching);

  // Commands agents may run
  let draft = $state("");
  let problem = $state<string | null>(null);
  async function addPattern() {
    const err = validatePattern(draft, r.allowed_commands);
    if (err) {
      problem = err;
      return;
    }
    problem = null;
    if (await sv.set("runs.allowed_commands", [...r.allowed_commands, draft.trim()])) draft = "";
  }
  function removePattern(p: string) {
    void sv.set("runs.allowed_commands", r.allowed_commands.filter((x) => x !== p));
  }

  // Judges
  function setJudge(i: number, model: string) {
    void sv.set("runs.judge_models", r.judge_models.map((m, k) => (k === i ? model : m)));
  }
  function removeJudge(i: number) {
    if (r.judge_models.length <= 1) return;
    void sv.set("runs.judge_models", r.judge_models.filter((_, k) => k !== i));
  }
  function addJudge() {
    if (r.judge_models.length >= MAX_JUDGES) return;
    const next = ["opus", "sonnet", "haiku", "fable"].find((m) => !r.judge_models.includes(m)) ?? "sonnet";
    void sv.set("runs.judge_models", [...r.judge_models, next]);
  }
</script>

<Section group="runs">
  {#if sv.visible("runs.caps_note")}
    <p class="note" data-testid="runs-caps-note"><Info size={14} aria-hidden="true" /><span>{entry("runs.caps_note").desc}</span></p>
  {/if}

  {#if sv.any("runs.max_episodes", "runs.max_tokens", "runs.max_wall_minutes", "runs.steer_fuel", ...ADVANCED)}
    <Panel title="Budget">
      <Row id="runs.max_episodes"><NumberField path="runs.max_episodes" step={5} unit="steps" testid="setting-runs.max_episodes" /></Row>
      <Row id="runs.max_tokens"><NumberField path="runs.max_tokens" step={250_000} unit="tokens" testid="setting-runs.max_tokens" /></Row>
      <Row id="runs.max_wall_minutes"><NumberField path="runs.max_wall_minutes" step={30} unit="min" note={formatMinutes} testid="setting-runs.max_wall_minutes" /></Row>
      <Row id="runs.steer_fuel"><NumberField path="runs.steer_fuel" testid="setting-runs.steer_fuel" /></Row>
      {#if sv.any(...ADVANCED)}
        <div class="advanced" data-testid="runs-advanced">
          <button
            type="button"
            class="advbtn"
            aria-expanded={advancedShown}
            aria-controls="runs-advanced-rows"
            disabled={prefs.advanced || sv.searching}
            onclick={() => (advancedOpen = !advancedOpen)}
            data-testid="runs-advanced-toggle"
          >
            <ChevronRight size={14} aria-hidden="true" class={advancedShown ? "chev open" : "chev"} />
            <span class="at">Advanced</span>
            <span class="ah">Tries left for each task</span>
          </button>
          {#if advancedShown}
            <div id="runs-advanced-rows" class="advrows">
              <Row id="runs.attempts_per_obligation"><NumberField path="runs.attempts_per_obligation" testid="setting-runs.attempts_per_obligation" /></Row>
              <Row id="runs.escalations_per_obligation"><NumberField path="runs.escalations_per_obligation" testid="setting-runs.escalations_per_obligation" /></Row>
              <Row id="runs.reopens_per_obligation"><NumberField path="runs.reopens_per_obligation" testid="setting-runs.reopens_per_obligation" /></Row>
            </div>
          {/if}
        </div>
      {/if}
    </Panel>
  {/if}

  {#if sv.any("runs.planner_model", "runs.builder_model", "runs.reviewer_model", "runs.judge_models")}
    <Panel title="Models by role">
      <Row id="runs.planner_model"><SettingSelect path="runs.planner_model" items={modelChoices(r.planner_model)} testid="setting-runs.planner_model" /></Row>
      <Row id="runs.builder_model"><SettingSelect path="runs.builder_model" items={modelChoices(r.builder_model)} testid="setting-runs.builder_model" /></Row>
      <Row id="runs.reviewer_model"><SettingSelect path="runs.reviewer_model" items={modelChoices(r.reviewer_model)} testid="setting-runs.reviewer_model" /></Row>
      <Row id="runs.judge_models">
        <Button size="sm" disabled={r.judge_models.length >= MAX_JUDGES} onclick={addJudge} data-testid="judge-add">
          {#snippet icon()}<Plus size={13} />{/snippet}
          Add a judge
        </Button>
        {#snippet below()}
          <ol class="judges" data-testid="judge-list">
            {#each r.judge_models as m, i (i)}
              <li>
                <span class="num">{i + 1}</span>
                {#key sv.rev}
                  <Select items={modelChoices(m)} value={m} label="Judge {i + 1}" onValueChange={(v) => setJudge(i, v)} />
                {/key}
                <IconButton label="Remove judge {i + 1}" size="sm" disabled={r.judge_models.length <= 1} onclick={() => removeJudge(i)}><X size={14} /></IconButton>
              </li>
            {/each}
          </ol>
        {/snippet}
      </Row>
    </Panel>
  {/if}

  {#if sv.visible("runs.allowed_commands")}
    <Panel title="Commands agents may run" data-testid="allowlist">
      {#snippet actions()}<Chip mono>{r.allowed_commands.length} of 200</Chip>{/snippet}
      <div class="allow">
        <p class="warn" role="note" data-testid="allowlist-warning">
          <TriangleAlert size={15} aria-hidden="true" />
          <span>These run on your computer, without asking you first. A pattern matches what an agent types, so <code>pnpm run *</code> lets it run any script in a project. Only add commands you would run yourself.</span>
        </p>
        {#if r.allowed_commands.length === 0}
          <p class="none" data-testid="allowlist-empty">Nothing is allowed yet. Agents will ask before every command.</p>
        {:else}
          <ul class="cmds" role="list" aria-label="Allowed commands" data-testid="allowlist-list">
            {#each r.allowed_commands as c (c)}
              <li data-testid="allowlist-item">
                <code title={c}>{c}</code>
                <IconButton label="Remove {c}" size="sm" onclick={() => removePattern(c)}><X size={14} /></IconButton>
              </li>
            {/each}
          </ul>
        {/if}
        <form class="add" onsubmit={(e) => { e.preventDefault(); void addPattern(); }}>
          <Input
            bind:value={draft}
            mono
            aria-label="New command pattern"
            placeholder="for example cargo test*"
            spellcheck={false}
            invalid={problem !== null}
            message={problem ?? undefined}
            oninput={() => (problem = null)}
            data-testid="allowlist-add-input"
          />
          <Button type="submit" size="md" data-testid="allowlist-add">
            {#snippet icon()}<Plus size={14} />{/snippet}
            Add
          </Button>
        </form>
      </div>
    </Panel>
  {/if}
</Section>

<style>
  .note { display: flex; align-items: flex-start; gap: var(--s-3); margin: 0; padding: 0 var(--s-1); color: var(--text-2); font-size: var(--fs-12); line-height: var(--lh-prose); }
  .note :global(svg) { flex: none; margin-top: 3px; color: var(--info); }
  .advanced { border-top: 1px solid var(--border-subtle); }
  .advbtn { display: flex; align-items: center; gap: var(--s-3); width: 100%; min-height: 40px; padding: 0 var(--s-5); border: 0; background: transparent; color: var(--text-2); text-align: left; cursor: pointer; }
  .advbtn:hover:not(:disabled) { background: var(--bg-3); color: var(--text-1); }
  .advbtn:disabled { cursor: default; }
  .advbtn :global(.chev) { color: var(--text-3); transition: transform var(--dur-fast) var(--ease-out); }
  .advbtn :global(.chev.open) { transform: rotate(90deg); }
  .at { font-weight: var(--w-medium); color: var(--text-1); }
  .ah { font-size: var(--fs-12); color: var(--text-3); }
  .advrows { border-top: 1px solid var(--border-subtle); }
  .judges { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: var(--s-2); align-items: flex-end; }
  .judges li { display: flex; align-items: center; gap: var(--s-3); }
  .num { width: 18px; text-align: right; font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); }
  .allow { display: flex; flex-direction: column; gap: var(--s-4); padding: var(--s-4) var(--s-5) var(--s-5); }
  .warn { display: flex; align-items: flex-start; gap: var(--s-3); margin: 0; padding: var(--s-3) var(--s-4); border: 1px solid color-mix(in oklch, var(--warn) 45%, transparent); border-radius: var(--radius-sm); background: color-mix(in oklch, var(--warn) 9%, transparent); color: var(--text-1); line-height: var(--lh-prose); text-wrap: pretty; }
  .warn :global(svg) { flex: none; margin-top: 3px; color: var(--warn); }
  .none { margin: 0; color: var(--text-3); }
  .cmds { list-style: none; margin: 0; padding: 0; max-height: 232px; overflow: auto; border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); background: var(--bg-1); }
  .cmds li { display: flex; align-items: center; justify-content: space-between; gap: var(--s-3); min-height: var(--row-height); padding: 0 var(--s-2) 0 var(--s-3); border-top: 1px solid var(--border-subtle); }
  .cmds li:first-child { border-top: 0; }
  code { font-family: var(--font-mono); font-size: var(--fs-12); color: var(--text-1); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .warn code { background: var(--bg-3); padding: 1px var(--s-2); border-radius: var(--radius-xs); white-space: normal; }
  .add { display: flex; align-items: flex-start; gap: var(--s-3); }
  .add :global(.field) { flex: 1; }
</style>
