// Usage readings seen this session, per provider window, so the session card can draw a sparkline and a pace
// from real samples. Nothing is stored on disk. In a plain browser (mock IPC) a demo history is drawn up to the
// current reading so the sparkline can be seen; the real app never shows demo data.
import { isTauri } from "../../../lib/ipc";
import { addSample, WINDOW_SECONDS, type UsagePoint } from "./vitals.logic";

let byWindow = $state.raw<Record<string, UsagePoint[]>>({});

function demo(window: string, utilization: number, resetsAt: number | null, at: number): UsagePoint[] {
  const len = WINDOW_SECONDS[window];
  if (!len || resetsAt === null) return [];
  const start = resetsAt - len;
  const span = at - start;
  if (span <= 0) return [];
  const out: UsagePoint[] = [];
  for (let i = 1; i <= 6; i++) {
    const f = i / 7;
    // a gentle curve: quiet start, busier lately
    out.push({ at: Math.round(start + span * f), utilization: utilization * (0.55 * f + 0.45 * f * f) });
  }
  return out;
}

export const usageHistory = {
  get(provider: string, window: string): UsagePoint[] {
    return byWindow[`${provider}:${window}`] ?? [];
  },
  record(samples: Array<{ provider: string; window: string; utilization: number | null; resets_at: number | null; at: number }>): void {
    let next = byWindow;
    for (const s of samples) {
      const k = `${s.provider}:${s.window}`;
      let h = next[k] ?? [];
      if (!h.length && !isTauri && s.utilization !== null) h = demo(s.window, s.utilization, s.resets_at, s.at);
      const after = addSample(h, s);
      if (after !== next[k]) next = { ...next, [k]: after };
    }
    if (next !== byWindow) byWindow = next;
  },
};
