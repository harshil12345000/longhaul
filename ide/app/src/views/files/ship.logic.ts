// Pure rules for the end bar: which buttons it shows, what the PR says and what the confirm dialog says.
// No imports, so `node --experimental-strip-types --test` runs it directly.

export interface GhState {
  installed: boolean;
  logged_in: boolean | null;
}

/** Seconds between "Throw it away" and the real delete, while the toast offers Undo. */
export const THROW_AWAY_DELAY_MS = 8000;

/** The backend only deletes local branches Longhaul made, and never the branch that is checked out. */
export function throwAwayBlock(branch: string | null | undefined, current: string | null | undefined): string | null {
  if (!branch) return "This folder is not on a branch.";
  if (!branch.startsWith("longhaul/")) return "Only work Longhaul started can be thrown away from here.";
  if (branch === current) return "This work is open in the project folder. Switch the folder to another branch first, then throw it away.";
  return null;
}

/** Why "Open a PR" cannot run, or null when it can. */
export function prBlock(branch: string | null | undefined, gh: GhState | null): string | null {
  if (!branch) return "This folder is not on a branch.";
  if (branch === "main" || branch === "master") return "Work on the main line cannot be sent as a PR.";
  if (!gh?.installed) return "Install the GitHub command line tool (gh) to open a PR from here.";
  if (gh.logged_in === false) return "Sign in to the GitHub command line tool first: run gh auth login in a terminal.";
  return null;
}

/** A readable PR title from the newest commit subject, else from the branch name. */
export function prTitle(branch: string, subject?: string | null): string {
  const s = subject?.trim();
  if (s) return s.length > 72 ? s.slice(0, 71) + "…" : s;
  const tail = branch.replace(/^longhaul\//, "").replace(/[-_/]+/g, " ").trim();
  return tail ? tail[0].toUpperCase() + tail.slice(1) : branch;
}

/** The PR body: the changed files as a short list. Plain text, no code from the files. */
export function prBody(paths: string[]): string {
  const shown = paths.slice(0, 30);
  const lines = ["Opened from Longhaul.", ""];
  if (shown.length) {
    lines.push(`Files changed (${paths.length}):`, ...shown.map((p) => `- ${p}`));
    if (paths.length > shown.length) lines.push(`- and ${paths.length - shown.length} more`);
  }
  return lines.join("\n");
}

/** The sentence in the confirm dialog. `commits` is null when the count is not known. */
export function throwAwayText(branch: string, commits: number | null): string {
  const what =
    commits === null
      ? `This deletes ${branch} and all the work saved on it from this computer.`
      : commits === 0
        ? `This deletes ${branch} from this computer. It has no saved work of its own.`
        : `This deletes ${branch} and its ${commits} saved ${commits === 1 ? "step" : "steps"} of work from this computer.`;
  return `${what} Nothing on GitHub is touched. You have ${THROW_AWAY_DELAY_MS / 1000} seconds to undo.`;
}

// ---- PR and CI status line. Shapes match gen/PrStatus.ts, restated here so this file has no imports. ----

export interface PrCheckLike {
  name: string;
  state: "passing" | "failing" | "pending";
  url: string | null;
}
export interface PrCountsLike {
  passing: number;
  failing: number;
  pending: number;
  total: number;
}
export interface PrStatusLike {
  number: number;
  url: string;
  state: "open" | "merged" | "closed";
  draft: boolean;
  mergeable: boolean | null;
  review: "none" | "requested" | "approved" | "changes";
  checks: PrCountsLike & { items: PrCheckLike[] };
}

/** How often the bar asks GitHub again, and only while it is seen and the window has focus. */
export const PR_POLL_MS = 60_000;

/** "2 of 3 checks passing", "all 3 checks passing", "1 of 3 checks passing, 2 still running". */
export function checksText(c: PrCountsLike): string {
  if (c.total === 0) return "no checks";
  const noun = c.total === 1 ? "check" : "checks";
  const base = c.passing === c.total ? (c.total === 1 ? `1 ${noun} passing` : `all ${c.total} ${noun} passing`) : `${c.passing} of ${c.total} ${noun} passing`;
  return c.pending > 0 ? `${base}, ${c.pending} still running` : base;
}

export function reviewText(r: PrStatusLike["review"]): string | null {
  return r === "requested" ? "review requested" : r === "approved" ? "approved" : r === "changes" ? "changes requested" : null;
}

/** The one line in the end bar: "PR #12 · 2 of 3 checks passing · review requested". */
export function prSummary(s: PrStatusLike): string {
  const head = `PR #${s.number}`;
  if (s.state === "merged") return `${head} · merged`;
  if (s.state === "closed") return `${head} · closed without merging`;
  const parts = [head];
  if (s.draft) parts.push("draft");
  parts.push(checksText(s.checks));
  const r = reviewText(s.review);
  if (r) parts.push(r);
  if (s.mergeable === false) parts.push("has conflicts");
  return parts.join(" · ");
}

/** Which glyph and color the line gets: the worst news first. */
export function prGlyph(s: PrStatusLike): "merged" | "closed" | "failing" | "pending" | "passing" | "none" {
  if (s.state === "merged") return "merged";
  if (s.state === "closed") return "closed";
  if (s.checks.failing > 0) return "failing";
  if (s.checks.pending > 0) return "pending";
  return s.checks.total > 0 ? "passing" : "none";
}

/** Failing checks that have a link, at most `max`, and how many more fail. Nothing for a finished PR. */
export function failingChecks(s: PrStatusLike, max = 3): { shown: PrCheckLike[]; more: number } {
  if (s.state !== "open") return { shown: [], more: 0 };
  const linked = s.checks.items.filter((c) => c.state === "failing" && c.url);
  const shown = linked.slice(0, max);
  return { shown, more: Math.max(0, s.checks.failing - shown.length) };
}

/** Poll only an open PR, only while the bar is on screen and the window has focus. */
export function shouldPollPr(o: { visible: boolean; focused: boolean; state: PrStatusLike["state"] | null }): boolean {
  return o.visible && o.focused && o.state === "open";
}
