// The models the picker offers, each with one plain word, and the model's real effort levels. Erasable TypeScript.

export interface ModelCard {
  provider: "claude" | "codex";
  /** The alias the CLI accepts. */
  id: string;
  name: string;
  /** One plain word: what it feels like to use. */
  word: string;
}

export const MODELS: ModelCard[] = [
  { provider: "claude", id: "haiku", name: "Haiku", word: "fastest" },
  { provider: "claude", id: "sonnet", name: "Sonnet", word: "balanced" },
  { provider: "claude", id: "opus", name: "Opus", word: "strong" },
  { provider: "claude", id: "fable", name: "Fable", word: "strongest" },
  { provider: "codex", id: "codex-mini-latest", name: "Codex mini", word: "fastest" },
  { provider: "codex", id: "gpt-5-codex", name: "Codex", word: "balanced" },
];

export function modelById(id: string): ModelCard | undefined {
  return MODELS.find((m) => m.id === id);
}

// Effort: the levels Claude Code itself accepts (`claude --help`: "--effort <level> ... (low, medium, high, xhigh,
// max)"), with the names the CLI's own /effort slider uses. Which model offers which level comes from the Claude
// Code docs (model-config, "Adjust effort level"): Fable, Opus 5.5, Sonnet 5.5, Haiku 5.5, Opus 5, Sonnet 5,
// Opus 4.8 and Opus 4.7 offer all five; Opus 4.6 and Sonnet 4.6 have no xhigh; models not listed have no effort.
export type EffortValue = "low" | "medium" | "high" | "xhigh" | "max";
export interface EffortLevel { value: EffortValue; label: string; sentence: string }
export const EFFORT_LEVELS: EffortLevel[] = [
  { value: "low", label: "Low", sentence: "Fastest, uses the least of your limit." },
  { value: "medium", label: "Medium", sentence: "The usual choice. Thinks when it helps." },
  { value: "high", label: "High", sentence: "More thinking, slower, uses more of your limit." },
  { value: "xhigh", label: "Extra high", sentence: "Even more thinking, slower again." },
  { value: "max", label: "Max", sentence: "Thinks as long as it needs. Slowest." },
];

/** The level for an effort value (Medium for anything unknown). */
export function effortLevel(value: string): EffortLevel {
  return EFFORT_LEVELS.find((s) => s.value === value) ?? EFFORT_LEVELS[1];
}

export interface EffortSupport {
  levels: EffortLevel[];
  /** Why a level is hidden or effort is off for this model, in plain words; null when all five are offered. */
  note: string | null;
}

function familyName(f: string): string {
  return f[0].toUpperCase() + f.slice(1).toLowerCase();
}

/** The effort levels a model offers. Aliases (opus, sonnet, haiku, fable) are the current models: all five. */
export function effortSupport(model: string, provider: "claude" | "codex" = "claude"): EffortSupport {
  if (provider === "codex") return { levels: [], note: "Codex sets its own effort, so there is no choice here." };
  const m = model.replace(/\[1m\]/i, "").match(/(opus|sonnet|haiku|fable)(?:[-_ ]?(\d+)(?:[-_.](\d{1,2})(?!\d))?)?/i);
  if (!m || !m[2]) return { levels: EFFORT_LEVELS, note: null };
  const family = m[1].toLowerCase();
  const major = Number(m[2]);
  const minor = m[3] ? Number(m[3]) : 0;
  const name = `${familyName(family)} ${major}${m[3] ? `.${minor}` : ""}`;
  if (family === "fable" || major >= 5 || (family === "opus" && major === 4 && minor >= 7)) return { levels: EFFORT_LEVELS, note: null };
  if (major === 4 && minor === 6 && (family === "opus" || family === "sonnet")) {
    return { levels: EFFORT_LEVELS.filter((l) => l.value !== "xhigh"), note: `Extra high is not offered on ${name}.` };
  }
  return { levels: [], note: `${name} has no effort setting, so it picks its own pace.` };
}

/** The effort to start with: the highest offered level at or below the choice (what the CLI does), or null when
 *  the model has no effort setting. */
export function clampEffort(model: string, effort: string, provider: "claude" | "codex" = "claude"): EffortValue | null {
  const { levels } = effortSupport(model, provider);
  if (!levels.length) return null;
  const want = EFFORT_LEVELS.findIndex((l) => l.value === effort);
  const at = want < 0 ? 1 : want;
  let best: EffortLevel | null = null;
  for (const l of levels) if (EFFORT_LEVELS.indexOf(l) <= at) best = l;
  return (best ?? levels[0]).value;
}

/** The pill text: "Opus · High", or "Auto · Medium" when Longhaul chooses. */
export function pillText(model: string, effort: string, auto: boolean): string {
  const name = auto ? "Auto" : modelById(model)?.name ?? model;
  const e = clampEffort(auto ? "" : model, effort);
  return e ? `${name} · ${effortLevel(e).label}` : name;
}
