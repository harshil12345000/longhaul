// Extra browser-only mock behaviour for the files view. The base file and git data live in files.ts;
// this file makes git stateful (stage, unstage and commit change the status and the log), gives
// every changed file a diff that matches its content, and keeps fs_watch channels so a behaviour check can
// simulate an edit on disk: `window.__longhaulMockFs.touch(path, text)`.
// It registers one microtask after files.ts, so its handlers win. Only the default scenario is changed;
// `empty` and `error` stay as files.ts defines them.
import { MockChannel, call, registerMock } from "../index";
import type { FsEvent, GitCommit, GitFile, GitStatus } from "../gen";
import { COMMITS, COUNT_BASE } from "./files";
import { MOCK_REPO } from "./shell";

const scenario = new URLSearchParams(location.search).get("mock") ?? "";

// Made up Tideline data. The changed streak count: line 12 is the new comment, 13 the new line.
const COUNT = COUNT_BASE.replace(
  "  const days = new Set(all.map((c) => localDay(c.at, zone)));\n",
  "  // A check-in keeps the day of the zone it was made in.\n  const days = new Set(all.map((c) => localDay(c.at, c.zone ?? zone)));\n",
);

const TIMEZONE_TEST = `import { expect, test } from "vitest";
import { daysOf } from "../../src/streaks/timezone";
import { checkin } from "../fixtures/users";

test("flying from Lisbon to Tokyo keeps every day once", () => {
  const list = [
    checkin("2026-03-27T20:00:00Z", "Europe/Lisbon"),
    checkin("2026-03-28T23:30:00Z", "Asia/Tokyo"),
  ];
  const days = daysOf(list, "Asia/Tokyo");
  expect(days).toEqual(["2026-03-27", "2026-03-29"]);
});

test("two check-ins on one local day count once", () => {
  const list = [
    checkin("2026-03-28T08:00:00Z"),
    checkin("2026-03-28T18:00:00Z"),
  ];
  expect(daysOf(list, "Europe/Lisbon")).toHaveLength(1);
});
`;

const DIFFS: Record<string, string> = {
  "src/streaks/count.ts": `diff --git a/src/streaks/count.ts b/src/streaks/count.ts
index 3f1a2b9..8c0d4e1 100644
--- a/src/streaks/count.ts
+++ b/src/streaks/count.ts
@@ -9,5 +9,6 @@ export interface Streak { days: number; lastDay: string | null }
 export function currentStreak(all: Checkin[], zone: string): Streak {
   if (all.length === 0) return { days: NO_STREAK, lastDay: null };
   const last = all.reduce((a, c) => (c.at > a.at ? c : a));
-  const days = new Set(all.map((c) => localDay(c.at, zone)));
+  // A check-in keeps the day of the zone it was made in.
+  const days = new Set(all.map((c) => localDay(c.at, c.zone ?? zone)));
   let streak = 0, d = localDay(new Date(), zone);
`,
  "src/streaks/localDay.ts": `diff --git a/src/streaks/localDay.ts b/src/streaks/localDay.ts
index 77ab120..1e9f3c2 100644
--- a/src/streaks/localDay.ts
+++ b/src/streaks/localDay.ts
@@ -4,4 +4,4 @@ const FORMAT = (zone: string) => new Intl.DateTimeFormat("en-CA", { timeZone: zone });
 export function localDay(at: Date | string, zone: string): string {
   const instant = typeof at === "string" ? new Date(at) : at;
-  return instant.toISOString().slice(0, 10);
+  return FORMAT(zone).format(instant);
 }
`,
};

function addedDiff(path: string, text: string): string {
  const lines = text.replace(/\n$/, "").split("\n");
  return [`diff --git a/${path} b/${path}`, "new file mode 100644", "--- /dev/null", `+++ b/${path}`, `@@ -0,0 +1,${lines.length} @@`, ...lines.map((l) => "+" + l), ""].join("\n");
}

let status: GitFile[] = [
  { path: "src/streaks/count.ts", index: " ", worktree: "M" },
  { path: "src/streaks/localDay.ts", index: "M", worktree: " " },
  { path: "tests/streaks/timezone.test.ts", index: "?", worktree: "?" },
];
const commits: GitCommit[] = [...COMMITS];
const committed = new Set<string>();
const watchers = new Map<string, MockChannel<FsEvent>>();
const root = MOCK_REPO.replace(/\\/g, "/").toLowerCase();
const rel = (p: string) => {
  const n = p.replace(/\\/g, "/");
  return n.toLowerCase().startsWith(root) ? n.slice(root.length).replace(/^\/+/, "") : n;
};

function stage(paths: string[]) {
  status = status.map((f) => {
    if (!paths.includes(f.path)) return f;
    if (f.index === "?") return { ...f, index: "A", worktree: " " };
    return { ...f, index: f.worktree.trim() ? f.worktree : f.index, worktree: " " };
  });
}
function unstage(paths: string[]) {
  status = status.map((f) => {
    if (!paths.includes(f.path)) return f;
    if (f.index === "A") return { ...f, index: "?", worktree: "?" };
    return { ...f, worktree: f.index.trim() ? f.index : f.worktree, index: " " };
  });
}

function register() {
  if (scenario === "error" || scenario === "empty") return;
  // Seed the working files so they match the diffs (files.ts holds the base text).
  call("fs_write", { path: "src/streaks/count.ts", text: COUNT }).catch(() => {});
  call("fs_write", { path: "tests/streaks/timezone.test.ts", text: TIMEZONE_TEST }).catch(() => {});

  registerMock("git_status", (): GitStatus => ({
    is_repo: true, branch: "main", head: commits[0].short, ahead: 3 + committed.size, behind: 0, files: status.map((f) => ({ ...f })),
  }));
  registerMock("git_stage", (a) => stage((a.paths as string[]).map(rel)));
  registerMock("git_unstage", (a) => unstage((a.paths as string[]).map(rel)));
  registerMock("git_commit", (a) => {
    const paths = (a.paths as string[]).map(rel);
    const message = String(a.message ?? "").trim();
    if (!message) throw new Error("Write a commit message first.");
    if (!paths.length) throw new Error("Stage at least one file first.");
    status = status.filter((f) => !paths.includes(f.path));
    paths.forEach((p) => committed.add(p));
    const hash = Math.random().toString(16).slice(2).padEnd(40, "0").slice(0, 40);
    commits.unshift({ hash, short: hash.slice(0, 7), subject: message.split("\n")[0], author: "you", time_ms: Date.now() });
    return hash.slice(0, 7);
  });
  registerMock("git_log", (a) => commits.slice(0, Number(a.limit ?? 50)));
  registerMock("git_diff", async (a) => {
    const want = a.path ? [rel(String(a.path))] : status.map((f) => f.path);
    const staged = Boolean(a.staged);
    const parts: string[] = [];
    for (const p of want) {
      const f = status.find((x) => x.path === p);
      if (!f) continue;
      const inIndex = f.index !== " " && f.index !== "?";
      const inTree = f.worktree !== " ";
      if (staged ? !inIndex : !inTree && !(a.path && inIndex)) continue;
      if (f.index === "?" || f.index === "A") {
        const file = await call<{ text: string | null }>("fs_read", { path: p });
        parts.push(addedDiff(p, file.text ?? ""));
      } else if (DIFFS[p]) parts.push(DIFFS[p]);
    }
    return parts.join("");
  });
  // End bar. `?gh=none` hides "Open a PR"; `?gh=out` shows it but not signed in.
  const ghMode = new URLSearchParams(location.search).get("gh") ?? "";
  const pushed = new Set<string>();
  registerMock("gh_detect", () =>
    ghMode === "none" ? { installed: false, version: null, logged_in: null } : { installed: true, version: "2.62.0", logged_in: ghMode !== "out" },
  );
  registerMock("git_push_branch", async (a) => {
    const b = String(a.branch ?? "");
    if (b === "main" || b === "master") throw new Error("Longhaul does not push to main.");
    await new Promise((r) => setTimeout(r, 400));
    pushed.add(b);
  });
  registerMock("git_pr_create", async (a) => {
    const b = String(a.branch ?? "");
    if (!pushed.has(b)) throw new Error("Send the branch to GitHub first.");
    await new Promise((r) => setTimeout(r, 400));
    prs.set(b, { n: 41 + pushed.size, asks: 0 });
    return `https://github.com/example/tideline/pull/${41 + pushed.size}`;
  });
  // PR and CI status. Without `?pr=` a branch has a PR only after "Open a PR": its "lint" check is still
  // running on the first look and has passed from the second. `?pr=open|green|merged|closed` gives every branch a
  // PR from the start; `?pr=out` answers as gh does when it is not signed in, `?pr=error` as when GitHub is down.
  const prMode = new URLSearchParams(location.search).get("pr") ?? "";
  const prs = new Map<string, { n: number; asks: number }>();
  registerMock("git_pr_status", async (a) => {
    const b = String(a.branch ?? "");
    await new Promise((r) => setTimeout(r, 250));
    if (prMode === "out") throw new Error("Sign in with gh auth login in the terminal.");
    if (prMode === "error") throw new Error("GitHub did not answer in 10 seconds. Try Refresh in a moment.");
    const known = prs.get(b) ?? (prMode ? { n: 12, asks: 1 } : null);
    if (!known) return null;
    const first = known.asks++ === 0;
    const url = `https://github.com/example/tideline/pull/${known.n}`;
    const state = prMode === "merged" ? "merged" : prMode === "closed" ? "closed" : "open";
    const green = prMode === "green" || state !== "open";
    const items = [
      ...(green ? [] : [{ name: "unit tests", state: "failing", url: `${url}/checks?check=unit-tests` }]),
      ...(first && !green ? [{ name: "lint", state: "pending", url: `${url}/checks?check=lint` }] : [{ name: "lint", state: "passing", url: `${url}/checks?check=lint` }]),
      { name: "build", state: "passing", url: `${url}/checks?check=build` },
      ...(green ? [{ name: "unit tests", state: "passing", url: `${url}/checks?check=unit-tests` }] : []),
    ];
    const count = (s: string) => items.filter((i) => i.state === s).length;
    return {
      number: known.n,
      url,
      state,
      draft: false,
      mergeable: true,
      review: green ? "approved" : "requested",
      checks: { passing: count("passing"), failing: count("failing"), pending: count("pending"), total: items.length, items },
    };
  });
  registerMock("git_branch_delete", (a) => {
    const b = String(a.branch ?? "");
    if (!b.startsWith("longhaul/")) throw new Error("Only longhaul/ branches can be deleted.");
    if (b === "longhaul/night-run-12") throw new Error("That branch is checked out. Switch to another branch first.");
  });
  let n = 0;
  registerMock("fs_watch", (a) => {
    const id = `watch-u5-${++n}`;
    watchers.set(id, a.onEvent as MockChannel<FsEvent>);
    return id;
  });
  registerMock("fs_unwatch", (a) => {
    watchers.delete(String(a.watchId));
  });
  (window as unknown as { __longhaulMockFs: unknown }).__longhaulMockFs = {
    /** Writes `text` to `path` as if another program did, then tells the watchers. */
    async touch(path: string, text: string) {
      await call("fs_write", { path, text });
      watchers.forEach((ch) => ch.send({ type: "modified", path }));
    },
  };
}

// One microtask later than files.ts, so these handlers replace its defaults.
queueMicrotask(() => queueMicrotask(register));
