// Quota pill text and timing. Pure and erasable TypeScript (tested by quota.logic.test.ts).
// The status bar schedules ONE setTimeout for the earliest `nextChange`, never an interval.

export interface ResetText {
  text: string;
  /** Epoch seconds when `text` will next change, or null if it never will. */
  nextChange: number | null;
}

const DAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const two = (n: number) => String(n).padStart(2, "0");

/** "resets in 42 min" inside the hour, "resets at 14:32" today, "resets Sat 14:32" further out. */
export function formatReset(resetsAt: number | null, now: number): ResetText {
  if (resetsAt === null) return { text: "", nextChange: null };
  const delta = resetsAt - now;
  if (delta <= 0) return { text: "resetting now", nextChange: null };
  if (delta < 3600) {
    const m = Math.ceil(delta / 60);
    return { text: `resets in ${m} min`, nextChange: resetsAt - (m - 1) * 60 };
  }
  const d = new Date(resetsAt * 1000);
  const hhmm = `${two(d.getHours())}:${two(d.getMinutes())}`;
  const text = delta < 86400 ? `resets at ${hhmm}` : `resets ${DAYS[d.getDay()]} ${hhmm}`;
  return { text, nextChange: resetsAt - 3600 };
}

/** The window that matters most: the highest utilization. */
export function pickSample<T extends { utilization: number | null }>(samples: T[]): T | null {
  let best: T | null = null;
  for (const s of samples) if (s.utilization !== null && (best === null || s.utilization > (best.utilization ?? -1))) best = s;
  return best ?? samples[0] ?? null;
}

export function providerName(p: string): string {
  return p === "claude" ? "Claude" : p === "codex" ? "Codex" : p === "mock" ? "Mock" : p;
}

/** "five_hour" becomes "5 hour window". */
export function windowName(w: string): string {
  const map: Record<string, string> = { five_hour: "5 hour window", seven_day: "7 day window", seven_day_opus: "7 day Opus window" };
  return map[w] ?? w.replace(/_/g, " ");
}

/**
 * The one tooltip text for a usage number, shared by the status bar, the chat vitals and the job view so they
 * match: "Claude, 5 hour window: 38% left, resets in 10 min. Observed". Always ends in Observed or Estimated.
 * Usage is always said as what is LEFT.
 */
export function usageTooltip(
  provider: string,
  s: { window: string; utilization: number | null; resets_at: number | null; source: string },
  now: number,
): string {
  const used = s.utilization === null ? "usage unknown" : `${Math.round(Math.max(0, Math.min(1, 1 - s.utilization)) * 100)}% left`;
  const reset = formatReset(s.resets_at, now).text;
  return `${providerName(provider)}, ${windowName(s.window)}: ${used}${reset ? `, ${reset}` : ""}. ${s.source === "estimated" ? "Estimated" : "Observed"}`;
}

/** The provider the status bar shows: the default chat model's provider when ready, else the first ready one. */
export function activeProvider<T extends { provider: string; health: { type: string } }>(list: T[], defaultModel: string): T | null {
  const wanted = /gpt|codex|^o\d/i.test(defaultModel) ? "codex" : "claude";
  const ready = list.filter((p) => p.health.type === "ready" || p.health.type === "paused");
  return ready.find((p) => p.provider === wanted) ?? ready[0] ?? list.find((p) => p.provider === wanted) ?? list[0] ?? null;
}
