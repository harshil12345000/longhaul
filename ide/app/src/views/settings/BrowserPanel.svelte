<script lang="ts">
  import { app } from "../../lib/state/app.svelte";
  import Section from "./Section.svelte";
  import Panel from "./Panel.svelte";
  import Row from "./Row.svelte";
  import SettingText from "./SettingText.svelte";
  import { sv } from "./screen.svelte";
  import { SEARCH_PRESETS, validateHttpUrl, validateSearchUrl } from "./settings.logic";

  const searchUrl = $derived(app.settings?.browser.search_url ?? "");
</script>

<Section group="browser">
  <Panel>
    <Row id="browser.home_url" wide>
      <SettingText path="browser.home_url" mono required validate={validateHttpUrl} placeholder="https://" testid="setting-browser.home_url" />
    </Row>
    <Row id="browser.search_url" wide>
      <SettingText path="browser.search_url" mono required validate={validateSearchUrl} placeholder="https://example.com/?q={'{query}'}" testid="setting-browser.search_url" />
      {#snippet below()}
        <div class="presets" role="group" aria-label="Search engines">
          {#each SEARCH_PRESETS as p (p.value)}
            <button type="button" class="preset" class:on={searchUrl === p.value} aria-pressed={searchUrl === p.value} onclick={() => sv.set("browser.search_url", p.value)}>{p.label}</button>
          {/each}
        </div>
      {/snippet}
    </Row>
  </Panel>
</Section>

<style>
  .presets { display: flex; flex-wrap: wrap; gap: var(--s-2); justify-content: flex-end; }
  .preset {
    height: 22px;
    padding: 0 var(--s-3);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-xs);
    background: transparent;
    color: var(--text-2);
    font-size: var(--fs-12);
    cursor: pointer;
    transition: background var(--dur-instant) var(--ease-out), color var(--dur-instant) var(--ease-out);
  }
  .preset:hover { background: var(--bg-3); color: var(--text-1); }
  .preset.on { background: var(--bg-4); color: var(--text-1); border-color: var(--border-control); }
</style>
