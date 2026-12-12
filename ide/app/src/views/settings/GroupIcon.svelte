<!-- The icon of a settings group. Per icon imports keep the bundle small. -->
<script lang="ts">
  import SlidersHorizontal from "@lucide/svelte/icons/sliders-horizontal";
  import Palette from "@lucide/svelte/icons/palette";
  import Plug from "@lucide/svelte/icons/plug";
  import Gauge from "@lucide/svelte/icons/gauge";
  import Terminal from "@lucide/svelte/icons/terminal";
  import Globe from "@lucide/svelte/icons/globe";
  import CodeXml from "@lucide/svelte/icons/code-xml";
  import Bell from "@lucide/svelte/icons/bell";
  import Keyboard from "@lucide/svelte/icons/keyboard";
  import HardDrive from "@lucide/svelte/icons/hard-drive";
  import Info from "@lucide/svelte/icons/info";
  import Mic from "@lucide/svelte/icons/mic";
  import type { Component } from "svelte";
  import type { GroupId } from "./catalog";

  let { group, size = 16 }: { group: GroupId; size?: number } = $props();
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const icons: Record<GroupId, Component<any>> = {
    general: SlidersHorizontal, appearance: Palette, providers: Plug, runs: Gauge, terminal: Terminal, browser: Globe,
    editor: CodeXml, notifications: Bell, voice: Mic, keybindings: Keyboard, storage: HardDrive, about: Info,
  };
  const Icon = $derived(icons[group]);
</script>

<Icon {size} strokeWidth={1.75} aria-hidden="true" />
