<!-- Show or hide the sidebar. Sits at the sidebar's own top left; when the sidebar is hidden the same button
     stays in a slim strip where the sidebar was, at the same spot, so it can always be reopened. -->
<script lang="ts">
  import { app } from "../state/app.svelte";
  import { keysFor } from "./keyboard";
  import { IconButton } from "../ui";
  import PanelLeftClose from "@lucide/svelte/icons/panel-left-close";
  import PanelLeftOpen from "@lucide/svelte/icons/panel-left-open";
</script>

<IconButton
  label={app.sidebarOpen ? "Hide sidebar" : "Show sidebar"}
  keys={keysFor("sidebar.toggle", "Ctrl+B") || undefined}
  size="sm"
  tooltipSide={app.sidebarOpen ? "bottom" : "right"}
  aria-expanded={app.sidebarOpen}
  data-testid="sidebar-toggle"
  onclick={() => app.toggleSidebar()}
>
  {#if app.sidebarOpen}<PanelLeftClose size={15} />{:else}<PanelLeftOpen size={15} />{/if}
</IconButton>
