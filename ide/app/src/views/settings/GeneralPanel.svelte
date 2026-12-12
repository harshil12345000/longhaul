<script lang="ts">
  import { prefs } from "../../lib/state/prefs.svelte";
  import { Switch } from "../../lib/ui";
  import Section from "./Section.svelte";
  import Panel from "./Panel.svelte";
  import Row from "./Row.svelte";
  import SettingSwitch from "./SettingSwitch.svelte";
  import LayoutRows from "./LayoutRows.svelte";
  import { sv } from "./screen.svelte";

  const PATHS = [
    "general.restore_session",
    "general.confirm_quit_with_run",
    "general.keep_awake_while_running",
    "general.tray_icon",
    "general.check_providers_on_start",
  ];

  // "Show advanced detail" is a preference of this window (prefs), not a backend setting.
  function setAdvanced(on: boolean) {
    prefs.setAdvanced(on);
    sv.saved(`Advanced detail turned ${on ? "on" : "off"}`, () => prefs.setAdvanced(!on));
  }

  // Long-horizon for new chats is a window preference too. The chat also updates it when a chat flips the switch.
  function setLongHorizon(on: boolean) {
    prefs.setLongHorizonDefault(on);
    sv.saved(`New chats start with Long-horizon ${on ? "on" : "off"}`, () => prefs.setLongHorizonDefault(!on));
  }
</script>

<Section group="general">
  <Panel>
    <Row id="general.show_advanced">
      {#key sv.rev}
        <Switch checked={prefs.advanced} label="Show advanced detail" hideLabel onchange={setAdvanced} data-testid="settings-show-advanced" />
      {/key}
    </Row>
    <Row id="general.long_horizon_default">
      {#key sv.rev}
        <Switch checked={prefs.longHorizonDefault} label="New chats start with Long-horizon on" hideLabel onchange={setLongHorizon} data-testid="settings-long-horizon-default" />
      {/key}
    </Row>
    <Row id="general.context_strip">
      {#key sv.rev}
        <Switch checked={prefs.contextStrip} label="Show the context strip" hideLabel onchange={(on: boolean) => { prefs.setContextStrip(on); sv.saved(`Context strip turned ${on ? "on" : "off"}`, () => prefs.setContextStrip(!on)); }} data-testid="settings-context-strip" />
      {/key}
    </Row>
    {#each PATHS as path (path)}
      <Row id={path}><SettingSwitch {path} testid="setting-{path}" /></Row>
    {/each}
    <LayoutRows />
  </Panel>
</Section>
