// Pure logic for the keybinding recorder: turn a key event into a combo, check it, find conflicts, list rows.
// Combos are spelled the way the Rust settings store spells them ("Ctrl+Alt+B", "Ctrl+Backtick", "Alt+Left").
// Erasable TypeScript only, tested by keybindings.logic.test.ts.

import type { Keybinding } from "../../lib/ipc/gen/Keybinding.ts";
import { DEFAULT_KEYBINDINGS } from "./defaults.ts";

export const ACTION_LABELS: Record<string, string> = {
  "palette.open": "Open the command palette",
  "voice.talk": "Hold to talk (dictation)",
  "goto.open": "Go to a file",
  "view.chat": "Go to Chats",
  "view.runs": "Go to Autopilot",
  "view.parley": "Go to Team",
  "view.review": "Go to Inbox",
  "view.taste": "Go to Style",
  "view.files": "Go to Files",
  "sidebar.toggle": "Show or hide the sidebar",
  "inspector.toggle": "Show or hide the inspector",
  "terminal.toggle": "Show or hide the terminal",
  "diff.toggle": "Switch between split and unified diff",
  "shortcuts.open": "Show keyboard shortcuts",
  "run.pause": "Pause or resume the job",
  "replay.back": "Step back in a replay",
  "replay.forward": "Step forward in a replay",
  "file.save": "Save the file",
  "file.close": "Close the file",
  "search.files": "Search in files",
};

/** A readable name for an action id. Known ids have written labels; others are tidied up. */
export function actionLabel(action: string): string {
  const known = ACTION_LABELS[action];
  if (known) return known;
  const words = action.replace(/[._-]+/g, " ").trim();
  return words ? words.charAt(0).toUpperCase() + words.slice(1) : action;
}

export interface KeyEventLike {
  key: string;
  code: string;
  ctrlKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
  metaKey: boolean;
}

export type Capture =
  | { kind: "held"; mods: string[] }
  | { kind: "cancel" }
  | { kind: "clear" }
  | { kind: "combo"; combo: string }
  | { kind: "invalid"; combo: string; reason: string };

const MODIFIER_CODES = new Set(["ControlLeft", "ControlRight", "ShiftLeft", "ShiftRight", "AltLeft", "AltRight", "MetaLeft", "MetaRight", "OS"]);

const NAMED: Record<string, string> = {
  Backquote: "Backtick", Slash: "Slash", Period: ".", Comma: ",", Minus: "-", Equal: "=", BracketLeft: "[", BracketRight: "]",
  Backslash: "\\", Semicolon: ";", Quote: "'", Space: "Space", Enter: "Enter", NumpadEnter: "Enter", Tab: "Tab",
  ArrowLeft: "Left", ArrowRight: "Right", ArrowUp: "Up", ArrowDown: "Down", Home: "Home", End: "End",
  PageUp: "PageUp", PageDown: "PageDown", Insert: "Insert", Delete: "Delete", Backspace: "Backspace", Escape: "Esc",
};

/** The name of the main key of an event, or null for a key we do not support (for example a media key). */
export function keyName(e: Pick<KeyEventLike, "key" | "code">): string | null {
  const c = e.code;
  if (/^Key[A-Z]$/.test(c)) return c.slice(3);
  if (/^Digit[0-9]$/.test(c)) return c.slice(5);
  if (/^F([1-9]|1[0-9]|2[0-4])$/.test(c)) return c;
  if (/^Numpad[0-9]$/.test(c)) return `Num${c.slice(6)}`;
  if (NAMED[c]) return NAMED[c];
  if (!c && e.key.length === 1) return e.key.toUpperCase();
  return null;
}

const RESERVED = new Set(["ctrl+c", "ctrl+v", "ctrl+x", "ctrl+z", "ctrl+y", "ctrl+a", "alt+f4", "alt+tab", "ctrl+alt+delete"]);

function isFunctionKey(name: string): boolean {
  return /^F([1-9]|1[0-9]|2[0-4])$/.test(name);
}

/** Reads one keydown while the recorder is listening. */
export function capture(e: KeyEventLike): Capture {
  const mods: string[] = [];
  if (e.ctrlKey) mods.push("Ctrl");
  if (e.altKey) mods.push("Alt");
  if (e.shiftKey) mods.push("Shift");
  if (e.metaKey) mods.push("Win");
  if (MODIFIER_CODES.has(e.code) || ["Control", "Shift", "Alt", "Meta", "OS"].includes(e.key)) return { kind: "held", mods };
  const name = keyName(e);
  if (mods.length === 0 && name === "Esc") return { kind: "cancel" };
  if (mods.length === 0 && (name === "Backspace" || name === "Delete")) return { kind: "clear" };
  if (!name) return { kind: "invalid", combo: mods.join("+"), reason: "That key cannot be used as a shortcut." };
  const combo = [...mods, name].join("+");
  return { ...check(combo), combo } as Capture;
}

/** Says whether a spelled combo may be used, and why not in plain words. */
export function check(combo: string): { kind: "combo" } | { kind: "invalid"; reason: string } {
  const parts = combo.split("+");
  const key = parts[parts.length - 1];
  const mods = parts.slice(0, -1);
  if (mods.includes("Win")) return { kind: "invalid", reason: "Windows keeps shortcuts with the Windows key for itself. Try Ctrl or Alt." };
  if (RESERVED.has(canonical(combo))) return { kind: "invalid", reason: `${combo} is used by Windows and by every text field. Pick another.` };
  const hasMain = mods.includes("Ctrl") || mods.includes("Alt");
  if (!hasMain && !isFunctionKey(key)) {
    return { kind: "invalid", reason: "Add Ctrl or Alt, so typing is not affected." };
  }
  return { kind: "combo" };
}

const ALIAS: Record<string, string> = {
  "/": "slash", "`": "backtick", escape: "esc", arrowleft: "left", arrowright: "right", arrowup: "up", arrowdown: "down",
  control: "ctrl", cmd: "win", meta: "win", " ": "space", return: "enter", del: "delete", pgup: "pageup", pgdn: "pagedown",
};

/** A form that is the same for every spelling of one combo: lower case, modifiers in a fixed order. */
export function canonical(combo: string): string {
  if (!combo) return "";
  const raw = combo.split("+").map((p) => p.trim()).filter((p) => p.length > 0);
  const parts = raw.length > 0 ? raw : [combo.trim()];
  const lower = parts.map((p) => ALIAS[p.toLowerCase()] ?? p.toLowerCase());
  const mods = ["ctrl", "alt", "shift", "win"].filter((m) => lower.slice(0, -1).includes(m));
  return [...mods, lower[lower.length - 1]].join("+");
}

export function sameCombo(a: string, b: string): boolean {
  return a !== "" && b !== "" && canonical(a) === canonical(b);
}

/** The other action that already uses `combo`, or undefined. */
export function findConflict(bindings: Keybinding[], action: string, combo: string): Keybinding | undefined {
  return bindings.find((b) => b.action !== action && sameCombo(b.keys, combo));
}

export interface KeyRow {
  action: string;
  label: string;
  keys: string;
  def: string;
  changed: boolean;
  unbound: boolean;
}

/** One row per action: the known ones in the usual order, then any others the store reports. */
export function rowsFor(bindings: Keybinding[]): KeyRow[] {
  const current = new Map(bindings.map((b) => [b.action, b.keys]));
  const known = DEFAULT_KEYBINDINGS.map((d) => d.action);
  const order = [...known, ...bindings.map((b) => b.action).filter((a) => !known.includes(a))];
  const defaults = new Map(DEFAULT_KEYBINDINGS.map((d) => [d.action, d.keys]));
  return order.map((action) => {
    const def = defaults.get(action) ?? "";
    const keys = current.has(action) ? (current.get(action) as string) : def;
    return { action, label: actionLabel(action), keys, def, changed: defaults.has(action) && !sameCombo(keys, def), unbound: keys === "" };
  });
}

/** The patch that puts every changed row back to its default. */
export function resetAllPatch(bindings: Keybinding[]): Keybinding[] {
  return rowsFor(bindings).filter((r) => r.changed).map((r) => ({ action: r.action, keys: r.def }));
}
