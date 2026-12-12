// The usage item on the right of the status bar (StatusBarUsage.svelte): "Claude 62% left" with a tiny bar, the
// reset time in the tooltip, and the active chat's account label when there are two or more accounts. It reads
// the one jobs store usage source (jobs.usage), the same one the session card's numbers come from.
// Pure and erasable TypeScript (tested by statusUsage.logic.test.ts).

export interface UsageIn {
  /** jobs.usage, or null when nothing was reported yet. */
  usage: { provider: string; utilization: number | null; words: string; estimated: boolean; resetsAt: number | null } | null;
  /** The provider shown when there is no reading ("claude"). */
  provider: string | null;
  /** "Claude · work" when two or more accounts exist; null otherwise. */
  account: string | null;
  /** Plain reset words from quota.logic formatReset ("resets at 14:32"), "" when unknown. */
  reset: string;
  /** The provider's state: a paused provider waits for its usage to reset. */
  health: "ready" | "paused" | "missing" | "needs_login" | string;
}

export interface UsageOut {
  label: string;
  /** "62% left", "~62% left" when estimated, "no reading yet", "not signed in". */
  words: string;
  /** 0..1 of what is left, null when unknown (no bar). */
  left: number | null;
  estimated: boolean;
  tooltip: string;
  /** Under 15 percent left: the number turns amber. */
  low: boolean;
}

const NAMES: Record<string, string> = { claude: "Claude", codex: "Codex", mock: "Mock" };

export function statusUsage(i: UsageIn): UsageOut | null {
  const provider = i.usage?.provider ?? i.provider;
  if (!provider) return null;
  const name = NAMES[provider] ?? provider;
  const label = i.account ?? name;
  if (i.health === "missing") return { label, words: "not found", left: null, estimated: false, low: false, tooltip: `${name} is not installed on this computer.` };
  if (i.health === "needs_login") return { label, words: "not signed in", left: null, estimated: false, low: false, tooltip: `${name} needs you to sign in before Longhaul can show what is left.` };
  const u = i.usage;
  if (!u || u.utilization === null) {
    return { label, words: "no reading yet", left: null, estimated: false, low: false, tooltip: `${label}: usage left shows here after ${name} reports it, usually with the first reply of a chat.` };
  }
  const left = Math.max(0, Math.min(1, 1 - u.utilization));
  const pct = Math.round(left * 100);
  const words = `${u.estimated ? "~" : ""}${pct}% left`;
  const reset = i.health === "paused" ? "waiting for usage to reset" : i.reset;
  const tooltip = `${label}: ${pct}% of your usage window left${reset ? `, ${reset}` : ""}. ${u.estimated ? "Estimated" : "Observed"}.`;
  return { label, words, left, estimated: u.estimated, low: pct < 15, tooltip };
}
