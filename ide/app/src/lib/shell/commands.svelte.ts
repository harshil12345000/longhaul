// Built-in palette commands and the recent list. Views add their own through ViewDef.commands.
import type { PaletteCommand } from "./registry";
import { views } from "./registry";
import { app } from "../state/app.svelte";
import { projects } from "../state/projects.svelte";
import type { Project } from "../state/projects.svelte";
import { changeProjectIcon } from "./iconEditor.svelte";
import { addProject } from "./projectActions";
import { keysFor } from "./keyboard";
import { kernel } from "../ipc/api";
import { toast } from "../ui/toast.svelte";
import { storageKey } from "../state/storageKey";
import { tour } from "../tour/tourState.svelte";

const RECENT_KEY = storageKey("palette.recent");

class Recent {
  ids = $state<string[]>((() => {
    try {
      return JSON.parse(localStorage.getItem(RECENT_KEY) ?? "[]") as string[];
    } catch {
      return [];
    }
  })());
  push(id: string) {
    this.ids = [id, ...this.ids.filter((x) => x !== id)].slice(0, 8);
    try {
      localStorage.setItem(RECENT_KEY, JSON.stringify(this.ids));
    } catch {
      /* not remembered */
    }
  }
}
export const recent = new Recent();

export interface PaletteEntry extends PaletteCommand {
  keywords?: string[];
  /** Shows this project's icon in front of the title. */
  project?: Project;
}

/** Every command the palette can show, rebuilt when the theme or layout changes. */
export function allCommands(): PaletteEntry[] {
  const out: PaletteEntry[] = [];
  for (const v of views) {
    if (v.id.startsWith("_") && v.id !== "_gallery") continue;
    // Jobs live in their chats (LONG-HORIZON-IN-CHAT.md): no "Go to Autopilot".
    if (v.id === "runs") continue;
    out.push({
      id: `view.${v.id}`,
      title: v.placement === "dock" ? `Show ${v.title} in the dock` : `Go to ${v.title}`,
      section: "Go to",
      keys: keysFor(`view.${v.id}`, v.shortcut ?? "") || undefined,
      keywords: v.keywords,
      run: () => app.open(v.id),
    });
  }
  out.push(
    { id: "palette.shortcuts", title: "Show keyboard shortcuts", section: "Help", keys: keysFor("shortcuts.open", "Ctrl+/") || undefined, keywords: ["keys", "hotkeys"], run: () => { app.shortcutsOpen = true; } },
    { id: "help.tour", title: "Take the tour", section: "Help", keywords: ["tutorial", "guide", "help", "onboarding", "intro", "walkthrough"], run: () => tour.start(0) },
    { id: "layout.sidebar", title: app.sidebarOpen ? "Hide sidebar" : "Show sidebar", section: "Layout", keys: keysFor("sidebar.toggle", "Ctrl+B") || undefined, keywords: ["toggle", "panel"], run: () => app.toggleSidebar() },
    { id: "layout.dock", title: app.dockView ? "Hide dock" : "Show dock", section: "Layout", keys: keysFor("terminal.toggle", "Ctrl+Backtick") || undefined, keywords: ["toggle", "terminal", "log", "panel"], run: () => app.toggleDock() },
    { id: "layout.log", title: "Show activity", section: "Layout", keywords: ["history", "log", "events", "ledger"], run: () => app.openDock("log") },
    {
      id: "appearance.theme",
      title: app.theme === "dark" ? "Switch to light theme" : "Switch to dark theme",
      section: "Appearance",
      keywords: ["dark", "light", "color", "mode"],
      run: () => app.setSettings({ appearance: { theme: app.theme === "dark" ? "light" : "dark" } }),
    },
    {
      id: "appearance.density",
      title: app.settings?.appearance.density === "compact" ? "Use comfortable density" : "Use compact density",
      section: "Appearance",
      keywords: ["dense", "spacing", "size"],
      run: () => app.setSettings({ appearance: { density: app.settings?.appearance.density === "compact" ? "comfortable" : "compact" } }),
    },
    {
      id: "project.add",
      title: "Add project",
      section: "Project",
      keywords: ["open", "folder", "repository", "workspace"],
      run: () => void addProject(),
    },
    ...(projects.active
      ? [{ id: "project.icon", title: "Change project icon", section: "Project", keywords: ["emoji", "image", "logo", "color"], project: projects.active, run: () => changeProjectIcon(projects.activeId ?? "") }]
      : []),
    {
      id: "run.demo",
      title: "Watch a 60 second demo",
      section: "Project",
      keywords: ["replay", "example", "tour", "autopilot"],
      run: async () => {
        try {
          const id = await kernel.replayOpen("demo");
          app.activeRun = id;
          if (views.some((v) => v.id === "runs")) app.open("runs");
        } catch {
          toast({ kind: "danger", title: "The demo is not available yet", description: "Try again in a moment, after Longhaul has connected." });
        }
      },
    },
  );
  for (const p of projects.list.filter((p) => p.id !== projects.activeId)) {
    out.push({ id: `project.switch.${p.id}`, title: `Switch to ${p.name}`, hint: p.path, section: "Project", keywords: [p.path], project: p, run: () => projects.select(p.id) });
  }
  if (!views.some((v) => v.commands?.some((x) => x.id === "chat.new"))) {
    out.push({
      id: "chat.new",
      title: "New chat",
      section: "Chat",
      keys: keysFor("chat.new", "Ctrl+N") || undefined,
      keywords: ["conversation", "claude", "start"],
      run: () => {
        if (views.some((v) => v.id === "chat")) app.open("chat");
        else toast({ title: "Chat is not available yet" });
      },
    });
  }
  // View commands; "chat.new" gets the shell-wide Ctrl+N hint.
  for (const v of views) for (const c of v.commands ?? []) out.push(c.id === "chat.new" ? { ...c, keys: c.keys ?? (keysFor("chat.new", "Ctrl+N") || undefined) } : c);
  return out;
}
