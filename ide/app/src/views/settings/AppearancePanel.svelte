<script lang="ts">
  import Monitor from "@lucide/svelte/icons/monitor";
  import Moon from "@lucide/svelte/icons/moon";
  import Sun from "@lucide/svelte/icons/sun";
  import { app } from "../../lib/state/app.svelte";
  import Section from "./Section.svelte";
  import Panel from "./Panel.svelte";
  import Row from "./Row.svelte";
  import Segmented from "./Segmented.svelte";
  import RangeField from "./RangeField.svelte";
  import SettingSwitch from "./SettingSwitch.svelte";
  import ThemePreview from "./ThemePreview.svelte";
  import { sv } from "./screen.svelte";

  const a = $derived(app.settings!.appearance);
  const theme = $derived<"dark" | "light">(a.theme === "light" ? "light" : a.theme === "dark" ? "dark" : app.theme);
  const hueTrack = `linear-gradient(90deg, ${Array.from({ length: 13 }, (_, i) => `oklch(0.76 0.13 ${i * 30})`).join(", ")})`;
  const THEMES = [
    { value: "system", label: "System", icon: Monitor },
    { value: "dark", label: "Dark", icon: Moon },
    { value: "light", label: "Light", icon: Sun },
  ];
  const DENSITIES = [
    { value: "comfortable", label: "Comfortable" },
    { value: "compact", label: "Compact" },
  ];
</script>

<Section group="appearance">
  {#if sv.visible("appearance.preview")}
    <Panel flush={false} data-testid="appearance-preview-panel">
      <ThemePreview
        {theme}
        density={a.density === "compact" ? "compact" : "comfortable"}
        uiSize={sv.num("appearance.ui_font_size", a.ui_font_size)}
        codeSize={sv.num("appearance.code_font_size", a.code_font_size)}
        hue={sv.num("appearance.accent_hue", a.accent_hue)}
      />
    </Panel>
  {/if}
  {#if sv.any("appearance.theme", "appearance.density", "appearance.accent_hue", "appearance.ui_font_size", "appearance.code_font_size", "appearance.zoom", "appearance.reduce_motion")}
    <Panel>
      <Row id="appearance.theme">
        {#key sv.rev}
          <Segmented items={THEMES} value={a.theme} label="Theme" onchange={(v) => sv.set("appearance.theme", v)} data-testid="setting-appearance.theme" />
        {/key}
      </Row>
      <Row id="appearance.density">
        {#key sv.rev}
          <Segmented items={DENSITIES} value={a.density} label="Density" onchange={(v) => sv.set("appearance.density", v)} data-testid="setting-appearance.density" />
        {/key}
      </Row>
      <Row id="appearance.accent_hue">
        <RangeField path="appearance.accent_hue" step={1} format={(v) => `${v}°`} track={hueTrack} testid="setting-appearance.accent_hue" />
      </Row>
      <Row id="appearance.ui_font_size">
        <RangeField path="appearance.ui_font_size" step={1} format={(v) => `${v} px`} testid="setting-appearance.ui_font_size" />
      </Row>
      <Row id="appearance.code_font_size">
        <RangeField path="appearance.code_font_size" step={1} format={(v) => `${v} px`} testid="setting-appearance.code_font_size" />
      </Row>
      <Row id="appearance.zoom">
        <RangeField path="appearance.zoom" step={0.05} format={(v) => `${Math.round(v * 100)}%`} testid="setting-appearance.zoom" />
      </Row>
      <Row id="appearance.reduce_motion">
        <SettingSwitch path="appearance.reduce_motion" testid="settings-reduce-motion" />
      </Row>
    </Panel>
  {/if}
</Section>
