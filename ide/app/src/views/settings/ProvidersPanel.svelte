<script lang="ts">
  import Plus from "@lucide/svelte/icons/plus";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import Plug from "@lucide/svelte/icons/plug";
  import { app } from "../../lib/state/app.svelte";
  import { providers } from "../../lib/state/providers.svelte";
  import { Button, EmptyState, Skeleton } from "../../lib/ui";
  import Section from "./Section.svelte";
  import Panel from "./Panel.svelte";
  import Row from "./Row.svelte";
  import SettingSelect from "./SettingSelect.svelte";
  import SettingText from "./SettingText.svelte";
  import SettingSwitch from "./SettingSwitch.svelte";
  import ProviderRow from "./ProviderRow.svelte";
  import AddProviderWizard from "./AddProviderWizard.svelte";
  import AccountsPanel from "./AccountsPanel.svelte";
  import { sv } from "./screen.svelte";
  import { EFFORT_CHOICES, PERMISSION_CHOICES, modelChoices, validateLine } from "./settings.logic";

  const pathCheck = (t: string) => validateLine(t, 1024);
  let wizard = $state(false);
  function openWizard() {
    sv.clearToast();
    wizard = true;
  }
  const showList = $derived(sv.any("providers.list", "providers.default_chat_model"));
</script>

<Section group="providers">
  {#if showList}
    <Panel title="Your providers" data-testid="provider-status-settings">
      {#snippet actions()}
        <Button size="sm" variant="ghost" loading={sv.checking} onclick={() => sv.recheck()} data-testid="settings-provider-recheck">
          {#snippet icon()}<RefreshCw size={13} />{/snippet}
          Recheck
        </Button>
        <Button size="sm" onclick={openWizard} data-testid="provider-add">
          {#snippet icon()}<Plus size={13} />{/snippet}
          Add provider
        </Button>
      {/snippet}
      {#if sv.providersError}
        <div class="state" role="alert">
          <p><strong>Could not check the agents.</strong> {sv.providersError}</p>
          <Button size="sm" onclick={() => sv.recheck()}>Try again</Button>
        </div>
      {:else if providers.list.length === 0}
        <EmptyState compact title="No providers yet" body="Add Claude Code, Codex, another command line agent or an API, and Longhaul can use it." data-testid="providers-empty">
          {#snippet icon()}<Plug size={24} strokeWidth={1.5} />{/snippet}
          {#snippet actions()}<Button variant="primary" size="sm" onclick={openWizard}>Add provider</Button>{/snippet}
        </EmptyState>
      {:else}
        {#if !sv.providers}<div class="state"><Skeleton lines={1} height={14} delay={400} /></div>{/if}
        <ul class="plist" role="list" aria-label="Providers" data-testid="provider-list">
          {#each providers.list as entry (entry.id)}
            <ProviderRow {entry} />
          {/each}
        </ul>
      {/if}
    </Panel>
  {/if}

  {#if sv.any("providers.accounts")}
    <AccountsPanel />
  {/if}

  {#if sv.any("providers.claude_path", "providers.codex_path", "providers.default_effort", "providers.default_permission_mode", "providers.fallback_model")}
    <Panel title="Locations and defaults">
      <Row id="providers.claude_path" wide>
        <SettingText path="providers.claude_path" mono placeholder="Found automatically" validate={pathCheck} testid="setting-providers.claude_path" />
      </Row>
      <Row id="providers.codex_path" wide>
        <SettingText path="providers.codex_path" mono placeholder="Found automatically" validate={pathCheck} testid="setting-providers.codex_path" />
      </Row>
      <Row id="providers.default_effort">
        <SettingSelect path="providers.default_effort" items={EFFORT_CHOICES} testid="setting-providers.default_effort" />
      </Row>
      <Row id="providers.default_permission_mode">
        <SettingSelect path="providers.default_permission_mode" items={PERMISSION_CHOICES} minWidth={190} testid="setting-providers.default_permission_mode" />
      </Row>
      <Row id="providers.fallback_model">
        <SettingSelect path="providers.fallback_model" items={modelChoices(app.settings?.providers.fallback_model ?? "", true)} testid="setting-providers.fallback_model" />
      </Row>
    </Panel>
  {/if}

  {#if sv.any("providers.smart_startup", "providers.slim_startup")}
    <Panel title="Chats">
      <Row id="providers.smart_startup">
        <SettingSwitch path="providers.smart_startup" testid="smart-startup" />
      </Row>
      <Row id="providers.slim_startup">
        <SettingSwitch path="providers.slim_startup" testid="slim-startup" />
      </Row>
    </Panel>
  {/if}
</Section>

{#if wizard}<AddProviderWizard bind:open={wizard} />{/if}

<style>
  .state { display: flex; align-items: center; justify-content: space-between; gap: var(--s-4); padding: var(--s-4) var(--s-5); color: var(--text-2); }
  .state p { margin: 0; }
  .plist { list-style: none; margin: 0; padding: 0; }
</style>
