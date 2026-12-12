<!-- 32 px frame row: mark and wordmark, project switcher, palette trigger, dock and theme toggles, window buttons.
     The sidebar toggle lives on the sidebar itself (SidebarToggle), not here.
     The empty parts are a drag region for the frameless Tauri window. -->
<script lang="ts">
  import { isTauri } from "../ipc/index";
  import { app } from "../state/app.svelte";
  import { projects } from "../state/projects.svelte";
  import { addProject } from "./projectActions";
  import { keysFor } from "./keyboard";
  import { IconButton, Kbd, Menu, ProjectIcon, WheelMark, toast } from "../ui";
  import { changeProjectIcon } from "./iconEditor.svelte";
  import Palette from "@lucide/svelte/icons/palette";
  import EyeOff from "@lucide/svelte/icons/eye-off";
  import { removeDemo } from "./projectActions";
  import type { MenuEntry } from "../ui";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import Search from "@lucide/svelte/icons/search";
  import PanelBottom from "@lucide/svelte/icons/panel-bottom";
  import Sun from "@lucide/svelte/icons/sun";
  import Moon from "@lucide/svelte/icons/moon";
  import Minus from "@lucide/svelte/icons/minus";
  import Square from "@lucide/svelte/icons/square";
  import X from "@lucide/svelte/icons/x";

  async function win(action: "minimize" | "toggleMaximize" | "close") {
    const { getCurrentWindow } = await import("@tauri-apps/api/window");
    await getCurrentWindow()[action]();
  }

  const projectItems = $derived<MenuEntry[]>([
    ...(projects.list.length ? [{ kind: "label" as const, label: "Projects" }] : []),
    ...projects.list.map((p) => ({
      label: p.demo ? `${p.name} (demo)` : p.name,
      lead: { component: ProjectIcon, props: { project: p, size: 16 } },
      checked: p.id === projects.activeId,
      onSelect: () => projects.select(p.id),
      testid: "project-item",
    })),
    ...(projects.list.length ? [{ kind: "separator" as const }] : []),
    { label: "Add project", icon: FolderOpen, onSelect: () => void addProject(), testid: "project-add" },
    ...(projects.active ? [{ label: "Change icon", icon: Palette, onSelect: () => changeProjectIcon(projects.activeId ?? ""), testid: "project-change-icon" }] : []),
    ...(projects.active?.demo ? [{ label: "Remove demo", icon: EyeOff, onSelect: () => removeDemo(), testid: "project-remove-demo" }] : []),
  ]);
  const shownName = $derived(projects.active?.name ?? app.projectName);

  function toggleTheme() {
    app.setSettings({ appearance: { theme: app.theme === "dark" ? "light" : "dark" } }).catch(() =>
      toast({ kind: "danger", title: "Could not save the theme" }),
    );
  }
</script>

<header class="titlebar" data-testid="titlebar" data-tauri-drag-region>
  <div class="left" data-tauri-drag-region>
    <div class="brand" data-tauri-drag-region>
      <WheelMark size={16} detents={app.retires} />
      <span class="word">longhaul</span>
    </div>
    <span class="sep" aria-hidden="true">/</span>
    <Menu items={projectItems}>
      {#snippet trigger(props)}
        <button {...props} class="project" type="button" data-testid="project-switcher" title={app.cwd || undefined}>
          {#if projects.active}<ProjectIcon project={projects.active} size={16} />{/if}
          <span class="pname">{shownName || "No project"}</span><span class="rt-sr-only">, switch project</span>
          <ChevronDown size={12} aria-hidden="true" />
        </button>
      {/snippet}
    </Menu>
  </div>

  <div class="center" data-tauri-drag-region>
    <button type="button" class="palette" onclick={() => (app.paletteOpen = true)} aria-keyshortcuts="Control+K">
      <Search size={14} aria-hidden="true" />
      <span class="ph">Search or run a command</span>
      <Kbd keys={keysFor("palette.open", "Ctrl+K") || "Ctrl+Shift+Space"} size="sm" />
    </button>
  </div>

  <div class="right" data-tauri-drag-region>
    <IconButton label={app.dockView ? "Hide dock" : "Show dock"} keys={keysFor("terminal.toggle", "Ctrl+Backtick") || undefined} size="sm" active={!!app.dockView} onclick={() => app.toggleDock()}>
      <PanelBottom size={15} />
    </IconButton>
    <IconButton label={app.theme === "dark" ? "Switch to light theme" : "Switch to dark theme"} size="sm" onclick={toggleTheme}>
      {#if app.theme === "dark"}<Sun size={15} />{:else}<Moon size={15} />{/if}
    </IconButton>
    {#if isTauri}
      <div class="winbtns">
        <button type="button" class="wb" aria-label="Minimize" onclick={() => win("minimize")}><Minus size={14} /></button>
        <button type="button" class="wb" aria-label="Maximize" onclick={() => win("toggleMaximize")}><Square size={12} /></button>
        <button type="button" class="wb close" aria-label="Close" onclick={() => win("close")}><X size={15} /></button>
      </div>
    {/if}
  </div>
</header>

<style>
  .titlebar {
    grid-area: title;
    display: grid;
    grid-template-columns: 1fr minmax(200px, 420px) 1fr;
    align-items: center;
    gap: var(--s-4);
    height: var(--titlebar-height);
    padding-left: var(--s-4);
    background: var(--bg-0);
    border-bottom: 1px solid var(--border-subtle);
    user-select: none;
  }
  .left, .right { display: flex; align-items: center; gap: var(--s-1); min-width: 0; }
  .right { justify-content: flex-end; padding-right: var(--s-2); }
  .brand { display: flex; align-items: center; gap: var(--s-2); color: var(--text-2); flex: none; }
  .word {
    font-size: var(--fs-13);
    font-weight: var(--w-strong);
    font-variation-settings: "wdth" 88;
    letter-spacing: var(--tracking-display);
    color: var(--text-2);
  }
  .sep { color: var(--text-disabled); margin: 0 var(--s-1); }
  .project {
    display: inline-flex;
    align-items: center;
    gap: var(--s-2);
    min-width: 0;
    height: 24px;
    padding: 0 var(--s-2);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-1);
    font-weight: var(--w-medium);
    cursor: pointer;
  }
  .project:hover { background: var(--bg-3); }
  .project :global(svg) { color: var(--text-3); flex: none; }
  .pname { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .center { display: flex; justify-content: center; min-width: 0; }
  .palette {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    width: 100%;
    height: 24px;
    padding: 0 var(--s-1) 0 var(--s-3);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    background: var(--bg-2);
    color: var(--text-3);
    cursor: pointer;
    transition: border-color var(--dur-instant) var(--ease-out), background var(--dur-instant) var(--ease-out);
  }
  .palette:hover { border-color: var(--border-strong); background: var(--bg-3); color: var(--text-2); }
  .ph { flex: 1; text-align: left; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: var(--fs-12); }
  .winbtns { display: flex; margin-left: var(--s-2); margin-right: calc(var(--s-2) * -1); align-self: stretch; }
  .wb {
    width: 46px;
    height: var(--titlebar-height);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text-2);
    cursor: pointer;
  }
  .wb:hover { background: var(--bg-3); color: var(--text-1); }
  .wb.close:hover { background: var(--danger); color: var(--bg-0); }
</style>
