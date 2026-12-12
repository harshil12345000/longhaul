// "Show advanced detail": the app-wide preference (lib/state/prefs.svelte.ts, read defensively
// because it may not exist yet or may name the field differently), or the view's own "Advanced" disclosure.
const mods = import.meta.glob("../../lib/state/prefs.svelte.ts", { eager: true }) as Record<string, Record<string, unknown>>;
const mod = Object.values(mods)[0];

function prefValue(): boolean {
  const p = (mod?.prefs ?? mod?.default) as Record<string, unknown> | undefined;
  if (!p || typeof p !== "object") return false;
  for (const k of ["showAdvanced", "advanced", "show_advanced", "showAdvancedDetail"]) {
    if (typeof p[k] === "boolean") return p[k] as boolean;
  }
  return false;
}

class Advanced {
  /** The local disclosure inside a job and Team. Off by default. */
  local = $state(false);
  get on(): boolean {
    return this.local || prefValue();
  }
  /** True when the app-wide preference is on (the local toggle then has nothing to add). */
  get fromPrefs(): boolean {
    return prefValue();
  }
}

export const advanced = new Advanced();
