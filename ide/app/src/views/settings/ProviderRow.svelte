<!-- One provider: icon, name, status, on or off, default model, usage left, where it is used, which roles it is the
     default for. Everything saves at once with an Undo. Detail (ids, command, address) shows with "Show advanced detail". -->
<script lang="ts">
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import Info from "@lucide/svelte/icons/info";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import { app } from "../../lib/state/app.svelte";
  import { prefs } from "../../lib/state/prefs.svelte";
  import { projects } from "../../lib/state/projects.svelte";
  import { providers, ROLES, typeLabel } from "../../lib/state/providers.svelte";
  import type { ProviderEntry, Role } from "../../lib/state/providers.svelte";
  import { customStatus, usageLeft } from "../../lib/state/providers.logic";
  import { formatReset } from "../../lib/shell/quota.logic";
  import { Button, Chip, IconButton, Menu, Meter, Select, StatusGlyph, Switch, toast } from "../../lib/ui";
  import type { MenuEntry } from "../../lib/ui";
  import ProviderIcon from "./ProviderIcon.svelte";
  import { sv, messageOf } from "./screen.svelte";
  import { fixHint, providerStatus } from "./settings.logic";
  import { specForEntry } from "./wizard.logic";
  import { TestUnavailable, testProvider } from "./providerTest.ipc";

  let { entry }: { entry: ProviderEntry } = $props();

  const builtin = $derived(entry.type === "claude" || entry.type === "codex");
  /** What was found on this computer, for Claude Code and Codex. */
  const info = $derived(builtin ? (sv.providers?.find((p) => p.kind === entry.type) ?? null) : null);
  const status = $derived.by(() => {
    if (!builtin) return customStatus(entry);
    if (!info) return { glyph: "pending" as const, words: sv.providersError ? "Could not check" : "Checking", tone: "neutral" as const };
    return providerStatus(info);
  });
  const hint = $derived(info ? fixHint(info) : null);
  const quotaState = $derived(builtin ? (app.providers.find((p) => p.provider === entry.type) ?? null) : null);
  const usage = $derived(quotaState ? usageLeft(quotaState.quota) : null);
  const resetText = $derived(usage?.resetsAt ? formatReset(usage.resetsAt, Math.floor(Date.now() / 1000)).text : "");
  const paused = $derived(quotaState && quotaState.health.type === "paused" ? quotaState.health : null);
  const roles = $derived(providers.rolesOf(entry.id));
  const roleLabel = (r: Role) => ROLES.find((x) => x.id === r)?.label ?? r;

  // The default model of Claude Code is the real backend setting; the others live in the provider list.
  const modelValue = $derived(entry.type === "claude" ? (app.settings?.providers.default_chat_model ?? entry.defaultModel) : entry.defaultModel);
  const modelItems = $derived.by(() => {
    const items = entry.models.map((m) => ({ value: m.id, label: m.label, hint: m.tagline }));
    if (modelValue && !items.some((i) => i.value === modelValue)) items.push({ value: modelValue, label: modelValue, hint: "Custom name" });
    return items;
  });

  function pickModel(v: string) {
    if (v === modelValue) return;
    if (entry.type === "claude") {
      void sv.set("providers.default_chat_model", v);
      return;
    }
    const before = entry.defaultModel;
    providers.setDefaultModel(entry.id, v);
    sv.saved(`${entry.name} now starts with ${modelItems.find((i) => i.value === v)?.label ?? v}`, () => providers.setDefaultModel(entry.id, before));
  }

  function toggleOn(on: boolean) {
    const before = providers.snapshot();
    providers.enable(entry.id, on);
    sv.saved(`${entry.name} turned ${on ? "on" : "off"}`, () => providers.restore(before));
  }

  function remove() {
    const before = providers.snapshot();
    providers.remove(entry.id);
    sv.saved(`${entry.name} removed`, () => providers.restore(before));
  }

  function toggleRole(role: Role) {
    const before = providers.snapshot();
    const on = providers.roles[role] === entry.id;
    providers.setRole(role, on ? null : entry.id);
    sv.saved(on ? `${entry.name} is no longer the default for ${roleLabel(role).toLowerCase()}` : `${entry.name} is now the default for ${roleLabel(role).toLowerCase()}`, () => providers.restore(before));
  }

  function toggleProject(id: string, name: string) {
    const before = providers.snapshot();
    const on = !entry.offIn.includes(id);
    providers.enable(entry.id, !on, id);
    sv.saved(`${entry.name} turned ${on ? "off" : "on"} for ${name}`, () => providers.restore(before));
  }

  function allProjects() {
    if (entry.offIn.length === 0) return;
    const before = providers.snapshot();
    providers.enable(entry.id, true);
    sv.saved(`${entry.name} turned on for every project`, () => providers.restore(before));
  }

  const projectItems = $derived<MenuEntry[]>([
    { label: "Every project", checked: entry.offIn.length === 0, onSelect: allProjects, testid: `provider-projects-all-${entry.id}` },
    ...(projects.list.length > 0 ? [{ kind: "separator" } as MenuEntry] : []),
    ...projects.list.map((p): MenuEntry => ({ label: p.name, checked: !entry.offIn.includes(p.id), onSelect: () => toggleProject(p.id, p.name) })),
  ]);
  const projectsText = $derived.by(() => {
    const off = entry.offIn.filter((id) => projects.list.some((p) => p.id === id)).length;
    if (off === 0) return "Every project";
    const total = projects.list.length;
    return `${total - off} of ${total} projects`;
  });
  const roleItems = $derived<MenuEntry[]>(
    ROLES.map((r): MenuEntry => ({ label: r.label, checked: providers.roles[r.id] === entry.id, onSelect: () => toggleRole(r.id), testid: `provider-role-${r.id}-${entry.id}` })),
  );
  const rolesText = $derived(roles.length === 0 ? "None" : roles.length <= 2 ? roles.map(roleLabel).join(", ") : `${roles.length} roles`);

  let testing = $state(false);
  async function retest() {
    testing = true;
    try {
      const r = await testProvider(specForEntry(entry));
      providers.recordTest(entry.id, { ok: r.ok, at: Date.now(), message: r.ok ? (r.reply ?? "ready") : (r.error ?? "The test failed.") });
      toast(r.ok ? { kind: "success", title: `${entry.name} answered`, description: `In ${(r.took_ms / 1000).toFixed(1)} s.`, duration: 3000 } : { kind: "danger", title: `${entry.name} did not answer`, description: r.error ?? undefined });
    } catch (e) {
      toast({ kind: "danger", title: e instanceof TestUnavailable ? "Testing is not available yet" : "The test did not run", description: messageOf(e) });
    } finally {
      testing = false;
    }
  }
</script>

<li class="prow" class:off={!entry.enabled} data-testid="provider-row-{entry.id}">
  <div class="head">
    <ProviderIcon type={entry.type} />
    <div class="who">
      <div class="l1">
        <span class="name">{entry.name}</span>
        {#each roles as r (r)}<Chip tone="accent">{roleLabel(r)}</Chip>{/each}
      </div>
      <div class="l2">
        <StatusGlyph status={status.glyph} size={13} label="" />
        <span class="word {status.tone}" data-testid="provider-state-{entry.id}">{status.words}</span>
        {#if info?.version}<span class="ver">{info.version}</span>{/if}
        {#if !builtin}<span class="kind">{typeLabel(entry.type)}</span>{/if}
        {#if paused}<Chip status="quota" title={paused.reason}>Waiting on usage</Chip>{/if}
      </div>
    </div>
    <Switch checked={entry.enabled} label="Use {entry.name}" hideLabel onchange={toggleOn} data-testid="provider-enabled-{entry.id}" />
    <IconButton label="Remove {entry.name}" size="sm" onclick={remove} data-testid="provider-remove-{entry.id}"><Trash2 size={14} /></IconButton>
  </div>

  {#if hint}
    <div class="hint" data-testid="provider-fix-hint">
      <Info size={14} aria-hidden="true" />
      <p>{#each hint as part, i (i)}{#if part.code}<code>{part.text}</code>{:else}{part.text}{/if}{/each}</p>
    </div>
  {/if}

  <div class="grid">
    <div class="cell">
      <span class="k">Default model</span>
      {#if modelItems.length > 0}
        <Select items={modelItems} value={modelValue} label="Default model for {entry.name}" size="sm" onValueChange={pickModel} data-testid="provider-model-{entry.id}" />
      {:else}
        <span class="quiet">The command picks its own</span>
      {/if}
    </div>
    <div class="cell">
      <span class="k">Usage left</span>
      {#if usage}
        <span class="usage" title={resetText ? `${usage.estimated ? "Estimated" : "Observed"}, ${resetText}` : usage.estimated ? "Estimated" : "Observed"}>
          <Meter value={1 - usage.left} label="{entry.name} usage used" estimated={usage.estimated} width={56} />
          <span class="pct" data-testid="provider-usage-{entry.id}">{Math.round(usage.left * 100)}% left</span>
        </span>
      {:else}
        <span class="quiet">{builtin ? "Not reported yet" : "Not tracked"}</span>
      {/if}
    </div>
    <div class="cell">
      <span class="k">Used in</span>
      <Menu items={projectItems}>
        {#snippet trigger(props)}
          <button {...props} type="button" class="rt-select sm" aria-label="{projectsText}, the projects where {entry.name} is on" data-testid="provider-projects-{entry.id}">
            <span class="val">{projectsText}</span><ChevronDown size={14} aria-hidden="true" />
          </button>
        {/snippet}
      </Menu>
    </div>
    <div class="cell">
      <span class="k">Default for</span>
      <Menu items={roleItems}>
        {#snippet trigger(props)}
          <button {...props} type="button" class="rt-select sm" aria-label="{rolesText}, the roles {entry.name} is the default for" data-testid="provider-roles-{entry.id}">
            <span class="val">{rolesText}</span><ChevronDown size={14} aria-hidden="true" />
          </button>
        {/snippet}
      </Menu>
    </div>
  </div>

  {#if prefs.advanced}
    <dl class="adv" data-testid="provider-advanced-{entry.id}">
      <div><dt>Id</dt><dd>{entry.id}</dd></div>
      {#if info?.path}<div><dt>Location</dt><dd title={info.path}>{info.path}</dd></div>{/if}
      {#if entry.cli}
        <div><dt>Command</dt><dd title={entry.cli.command}>{entry.cli.command}</dd></div>
        <div><dt>Prompt</dt><dd>{entry.cli.promptVia === "stdin" ? "standard input" : "argument"}, in {entry.cli.cwd === "fixed" ? entry.cli.cwdPath : "the project folder"}</dd></div>
        {#if entry.cli.modelFlag}<div><dt>Model flag</dt><dd>{entry.cli.modelFlag}</dd></div>{/if}
      {/if}
      {#if entry.api}
        <div><dt>Address</dt><dd title={entry.api.baseUrl}>{entry.api.baseUrl}</dd></div>
        <div><dt>Key variable</dt><dd>{entry.api.keyEnv}</dd></div>
      {/if}
    </dl>
  {/if}

  {#if !builtin}
    <div class="foot">
      <Button size="sm" loading={testing} onclick={retest} data-testid="provider-test-{entry.id}">
        {#snippet icon()}<RefreshCw size={13} />{/snippet}
        Test again
      </Button>
      {#if entry.lastTest}
        <span class="last" class:bad={!entry.lastTest.ok} title={entry.lastTest.message}>{entry.lastTest.ok ? "Last test passed" : "Last test failed"}{entry.lastTest.message ? `: ${entry.lastTest.message}` : ""}</span>
      {/if}
    </div>
  {/if}
</li>

<style>
  .prow { padding: var(--s-4) var(--s-5); border-top: 1px solid var(--border-subtle); min-width: 0; display: flex; flex-direction: column; gap: var(--s-3); }
  .prow:first-child { border-top: 0; }
  .prow.off .who, .prow.off .grid, .prow.off .adv, .prow.off .foot { opacity: 0.6; }
  .head { display: flex; align-items: center; gap: var(--s-4); min-width: 0; }
  .who { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 3px; }
  .l1 { display: flex; align-items: center; flex-wrap: wrap; gap: var(--s-2); }
  .name { color: var(--text-1); font-weight: var(--w-strong); font-size: var(--fs-14); letter-spacing: var(--tracking-display); }
  .l2 { display: flex; align-items: center; flex-wrap: wrap; gap: var(--s-1) var(--s-3); font-size: var(--fs-12); }
  .word { font-weight: var(--w-medium); }
  .word.ok { color: var(--success); }
  .word.warn { color: var(--warn); }
  .word.bad { color: var(--danger); }
  .word.neutral { color: var(--text-2); }
  .ver { font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-3); }
  .kind { color: var(--text-3); }
  .hint { display: flex; align-items: flex-start; gap: var(--s-3); padding: var(--s-3) var(--s-4); background: var(--bg-1); border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); color: var(--text-2); }
  .hint :global(svg) { flex: none; margin-top: 2px; color: var(--info); }
  .hint p { margin: 0; line-height: var(--lh-prose); text-wrap: pretty; }
  code { font-family: var(--font-mono); font-size: var(--fs-12); padding: 1px var(--s-2); border-radius: var(--radius-xs); background: var(--bg-3); color: var(--text-1); }
  .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(128px, 1fr)); gap: var(--s-3) var(--s-4); }
  .cell { display: flex; flex-direction: column; gap: var(--s-1); min-width: 0; }
  .k { font-size: var(--fs-11); color: var(--text-3); font-weight: var(--w-medium); }
  .cell :global(.sel), .cell :global(.rt-select) { width: 100%; }
  .cell :global(.rt-select) { min-width: 0; }
  .cell > :global(button.rt-select) { display: inline-flex; }
  .quiet { color: var(--text-3); font-size: var(--fs-12); height: calc(var(--control-height) - 4px); display: inline-flex; align-items: center; }
  .usage { display: inline-flex; align-items: center; gap: var(--s-3); height: calc(var(--control-height) - 4px); }
  .pct { font-family: var(--font-mono); font-size: var(--fs-12); color: var(--text-1); }
  .val { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .adv { display: grid; grid-template-columns: repeat(auto-fit, minmax(200px, 1fr)); gap: var(--s-2) var(--s-4); margin: 0; padding: var(--s-3) var(--s-4); background: var(--bg-1); border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); }
  .adv > div { min-width: 0; }
  .adv dt { font-size: var(--fs-11); color: var(--text-3); }
  .adv dd { margin: 0; font-family: var(--font-mono); font-size: var(--fs-11); color: var(--text-2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .foot { display: flex; align-items: center; gap: var(--s-4); min-width: 0; }
  .last { font-size: var(--fs-12); color: var(--text-3); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .last.bad { color: var(--danger); }
</style>
