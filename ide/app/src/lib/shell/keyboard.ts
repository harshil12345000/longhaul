// Global shortcuts. One window keydown listener, installed by the shell.
import { matches } from "../ui/keys";
import { views } from "./registry";
import { app } from "../state/app.svelte";

export interface Shortcut {
  keys: string;
  title: string;
  run: () => void;
}

/** Runs a command a view registered through ViewDef.commands, by id. Returns false when no view has it. */
export function runViewCommand(id: string): boolean {
  for (const v of views) {
    const c = v.commands?.find((x) => x.id === id);
    if (c) {
      void c.run();
      return true;
    }
  }
  return false;
}

/**
 * The keys bound to an action. Settings > Keybindings wins (an empty string means the person removed it);
 * otherwise the shell default. Action ids match the settings (palette.open, sidebar.toggle, ...).
 */
export function keysFor(action: string, fallback: string): string {
  const b = app.settings?.keybindings?.find((k) => k.action === action);
  return b ? b.keys : fallback;
}

export function shellShortcuts(): Shortcut[] {
  const list: Shortcut[] = [
    { keys: keysFor("palette.open", "Ctrl+K"), title: "Open the command palette", run: () => (app.paletteOpen = !app.paletteOpen) },
    { keys: "Ctrl+Shift+Space", title: "Open the command palette", run: () => (app.paletteOpen = true) },
    { keys: keysFor("shortcuts.open", "Ctrl+/"), title: "Show keyboard shortcuts", run: () => (app.shortcutsOpen = !app.shortcutsOpen) },
    { keys: keysFor("terminal.toggle", "Ctrl+Backtick"), title: "Show or hide the dock", run: () => app.toggleDock() },
    { keys: keysFor("sidebar.toggle", "Ctrl+B"), title: "Show or hide the sidebar", run: () => app.toggleSidebar() },
    { keys: keysFor("chat.new", "Ctrl+N"), title: "Start a new chat", run: () => void runViewCommand("chat.new") },
  ];
  for (const v of views) {
    // Jobs live in their chats: #runs is only a deep link, not a destination with a shortcut.
    if (v.id === "runs") continue;
    const keys = keysFor(`view.${v.id}`, v.shortcut ?? "");
    if (keys) list.push({ keys, title: `Go to ${v.title}`, run: () => app.open(v.id) });
  }
  return list.filter((s) => s.keys);
}

export function installShortcuts(): () => void {
  const onKey = (e: KeyboardEvent) => {
    if (!e.ctrlKey && !e.altKey && !e.metaKey) return;
    for (const s of shellShortcuts()) {
      if (matches(e, s.keys)) {
        e.preventDefault();
        s.run();
        return;
      }
    }
  };
  window.addEventListener("keydown", onKey);
  return () => window.removeEventListener("keydown", onKey);
}
