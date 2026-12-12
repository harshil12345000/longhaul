// Pure helpers for key combos ("Ctrl+K"). Erasable TypeScript only, tested by keys.test.ts.

const LABELS: Record<string, string> = {
  ctrl: "Ctrl", control: "Ctrl", shift: "Shift", alt: "Alt", meta: "Win", cmd: "Win", enter: "Enter",
  escape: "Esc", esc: "Esc", space: "Space", backtick: "`", arrowup: "↑", arrowdown: "↓", arrowleft: "←",
  arrowright: "→", slash: "/", backspace: "Backspace", tab: "Tab",
};

/** Display label for one key name. */
export function keyLabel(k: string): string {
  const l = LABELS[k.toLowerCase()];
  if (l) return l;
  return k.length === 1 ? k.toUpperCase() : k;
}

export interface Combo {
  ctrl: boolean;
  shift: boolean;
  alt: boolean;
  meta: boolean;
  key: string;
}

/** Parses "Ctrl+Shift+Space" into a combo. The key is lower case; "Space" becomes " ", "Backtick" becomes "`". */
export function parseCombo(s: string): Combo {
  const c: Combo = { ctrl: false, shift: false, alt: false, meta: false, key: "" };
  for (const raw of s.split("+")) {
    const p = raw.trim().toLowerCase();
    if (p === "ctrl" || p === "control") c.ctrl = true;
    else if (p === "shift") c.shift = true;
    else if (p === "alt") c.alt = true;
    else if (p === "meta" || p === "cmd" || p === "win") c.meta = true;
    else if (p === "space") c.key = " ";
    else if (p === "backtick") c.key = "`";
    else if (p === "slash") c.key = "/";
    else if (p === "esc") c.key = "escape";
    else if (p === "left" || p === "right" || p === "up" || p === "down") c.key = "arrow" + p;
    else c.key = p;
  }
  return c;
}

export interface KeyLike {
  key: string;
  code?: string;
  ctrlKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
  metaKey: boolean;
}

/** True when the event matches the combo. Uses `code` for Space, Backquote and digits so layouts do not matter. */
export function matches(e: KeyLike, combo: Combo | string): boolean {
  const c = typeof combo === "string" ? parseCombo(combo) : combo;
  if (e.ctrlKey !== c.ctrl || e.altKey !== c.alt || e.metaKey !== c.meta) return false;
  const key = e.key.toLowerCase();
  if (c.key === " ") return (e.code === "Space" || key === " ") && e.shiftKey === c.shift;
  if (c.key === "`") return e.code === "Backquote" || key === "`";
  if (c.key === "/") return e.code === "Slash" || key === "/" || key === "?";
  if (/^[0-9]$/.test(c.key)) return (e.code === `Digit${c.key}` || key === c.key) && e.shiftKey === c.shift;
  return key === c.key && e.shiftKey === c.shift;
}
