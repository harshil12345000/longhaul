// Maps a run's lifecycle status to a status glyph and plain words.
import type { RunStatus } from "../ipc/gen";
import type { Status } from "../ui/StatusGlyph.svelte";

export const RUN_GLYPH: Record<RunStatus, Status> = {
  draft: "pending", plan_review: "needs_you", ready: "pending", running: "running", paused: "parked", stopped: "parked", finished: "retired",
};
export const RUN_WORDS: Record<RunStatus, string> = {
  draft: "Draft", plan_review: "Plan waiting for your OK", ready: "Ready to start", running: "Working", paused: "Paused", stopped: "Stopped", finished: "Done and checked",
};

/** "3 min ago", "2 h ago", "yesterday", or a date. `ms` is epoch milliseconds. */
export function ago(ms: number, now = Date.now()): string {
  const s = Math.max(0, Math.round((now - ms) / 1000));
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
  if (s < 172800) return "yesterday";
  return new Date(ms).toLocaleDateString(undefined, { month: "short", day: "numeric" });
}
