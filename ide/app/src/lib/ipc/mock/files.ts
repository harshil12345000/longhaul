// Browser-only mocks for files and git: a small believable repository (the made up Tideline habit app).
// Scenarios from `?mock=`: `empty` (an empty new repository), `error` (every call fails), default rich data.
// Registration is deferred to a microtask (see shell.ts for why).
import { MockChannel, registerMock } from "../index";
import { MOCK_REPO } from "./shell";
import type { FileContent, FsEntry, FsEvent, GitCommit, GitStatus, SearchHit } from "../gen";

const scenario = new URLSearchParams(location.search).get("mock") ?? "";
const ROOT = MOCK_REPO;

// The base text of src/streaks/count.ts is the committed version; files-views.ts writes the changed one on top.
export const COUNT_BASE = `import type { Checkin } from "../habits/habit";
import { localDay, previousDay } from "./localDay";

const NO_STREAK = 0;

export interface Streak { days: number; lastDay: string | null }

/** Days in a row with a check-in, in the local day. */
export function currentStreak(all: Checkin[], zone: string): Streak {
  if (all.length === 0) return { days: NO_STREAK, lastDay: null };
  const last = all.reduce((a, c) => (c.at > a.at ? c : a));
  const days = new Set(all.map((c) => localDay(c.at, zone)));
  let streak = 0, d = localDay(new Date(), zone);
  for (; days.has(d); d = previousDay(d)) streak++;
  return { days: streak, lastDay: localDay(last.at, zone) };
}
`;

const LOCAL_DAY = `/** The calendar day (YYYY-MM-DD) of an instant in a time zone. Dates are stored in UTC; days are local. */
const FORMAT = (zone: string) => new Intl.DateTimeFormat("en-CA", { timeZone: zone, year: "numeric", month: "2-digit", day: "2-digit" });

export function localDay(at: Date | string, zone: string): string {
  const instant = typeof at === "string" ? new Date(at) : at;
  return FORMAT(zone).format(instant);
}

/** The day before a YYYY-MM-DD day, without any time zone. */
export function previousDay(day: string): string {
  const d = new Date(\`\${day}T12:00:00Z\`);
  d.setUTCDate(d.getUTCDate() - 1);
  return d.toISOString().slice(0, 10);
}
`;

const files: Record<string, string> = scenario === "empty" ? { "README.md": "# new-project\n" } : {
  "README.md": `# tideline\n\nA calm habit tracker. Check in once a day, keep a streak, get a gentle\nreminder, and see how your week went. A small TypeScript API and a web app.\n\n## Run it\n\n\`\`\`sh\nnpm ci\nnpm run dev\nnpm run check\n\`\`\`\n\nEverything runs locally with made up users (Sam and Jo).\n`,
  "AGENTS.md": `# AGENTS.md\n\n- Streaks are counted in the user's local day.\n- Dates are stored in UTC.\n- Reminders never send between 22:00 and 07:00 local.\n- The user's time zone comes from their settings, never from the server.\n- Habit names are private: never log them.\n- Run npm run check before saying done.\n`,
  "CLAUDE.md": "@AGENTS.md\n",
  "package.json": `{\n  "name": "tideline",\n  "private": true,\n  "type": "module",\n  "engines": { "node": ">=22" },\n  "scripts": {\n    "dev": "vite",\n    "check": "npm run lint && npm run typecheck && npm test",\n    "test": "vitest run",\n    "lint": "eslint src web tests",\n    "typecheck": "tsc --noEmit",\n    "judge": "node tests/judge/run.mjs",\n    "db:reset": "tsx src/api/store.ts --reset"\n  }\n}\n`,
  ".nvmrc": "22\n",
  ".gitignore": "node_modules\ncoverage\ndata/\n.env\n",
  "src/habits/habit.ts": `export interface Habit {\n  id: string;\n  name: string;\n  remindAt: string | null; // "08:00", in the user's local time\n  restDay: number | null; // 0 = Sunday\n}\n\nexport interface Checkin {\n  habitId: string;\n  at: Date; // stored in UTC\n  zone?: string; // the user's zone when they checked in\n}\n`,
  "src/habits/settings.ts": `export interface UserSettings {\n  zone: string; // for example "Europe/Lisbon"\n  weekStart: 0 | 1; // Monday by default\n  quietFrom: string; // "22:00"\n  quietTo: string; // "07:00"\n}\n\nexport const DEFAULTS: Omit<UserSettings, "zone"> = { weekStart: 1, quietFrom: "22:00", quietTo: "07:00" };\n`,
  "src/streaks/count.ts": COUNT_BASE,
  "src/streaks/localDay.ts": LOCAL_DAY,
  "src/streaks/timezone.ts": `import { localDay } from "./localDay";\nimport type { Checkin } from "../habits/habit";\n\n/** Each check-in keeps the day of the zone it was made in, so a flight never skips or doubles a day. */\nexport function daysOf(list: Checkin[], zone: string): string[] {\n  return [...new Set(list.map((c) => localDay(c.at, c.zone ?? zone)))].sort();\n}\n`,
  "tests/streaks/count.test.ts": `import { expect, test } from "vitest";\nimport { currentStreak } from "../../src/streaks/count";\nimport { checkin } from "../fixtures/users";\n\ntest("three days in a row is a streak of three", () => {\n  const list = [checkin("2026-03-26T08:00:00Z"), checkin("2026-03-27T08:00:00Z"), checkin("2026-03-28T08:00:00Z")];\n  expect(currentStreak(list, "Europe/Lisbon", new Date("2026-03-28T20:00:00Z")).days).toBe(3);\n});\n\ntest("a check-in at 23:30 in Lisbon counts for that day", () => {\n  const list = [checkin("2026-03-27T23:30:00Z", "Europe/Lisbon")];\n  expect(currentStreak(list, "Europe/Lisbon", new Date("2026-03-27T23:45:00Z")).days).toBe(1);\n});\n`,
  "tests/streaks/local-day.test.ts": `import { expect, test } from "vitest";\nimport { localDay } from "../../src/streaks/localDay";\n\ntest("late evening in Tokyo is already the next day", () => {\n  expect(localDay(new Date("2026-03-28T16:00:00Z"), "Asia/Tokyo")).toBe("2026-03-29");\n});\n\ntest("late evening in Lisbon is still the same day", () => {\n  expect(localDay(new Date("2026-03-28T22:30:00Z"), "Europe/Lisbon")).toBe("2026-03-28");\n});\n`,
  "src/reminders/scheduler.ts": `import type { Habit } from "../habits/habit";\nimport type { UserSettings } from "../habits/settings";\nimport { atLocalTime, addDays } from "./time";\nimport { inQuietHours } from "./quietHours";\n\n/** The next time to remind, or null when it would fall in quiet hours. */\nexport function nextReminder(habit: Habit, user: UserSettings, now: Date): Date | null {\n  if (!habit.remindAt) return null;\n  const at = atLocalTime(now, habit.remindAt, user.zone);\n  if (inQuietHours(at, user)) return null;\n  return at > now ? at : addDays(at, 1);\n}\n`,
  "src/reminders/quietHours.ts": `import type { UserSettings } from "../habits/settings";\nimport { localClock } from "./time";\n\n/** Reminders never send between 22:00 and 07:00 local. */\nexport function inQuietHours(at: Date, user: UserSettings): boolean {\n  const clock = localClock(at, user.zone);\n  return clock >= user.quietFrom || clock < user.quietTo;\n}\n`,
  "src/reminders/dedupe.ts": `/** One reminder per habit per local day: the key is the habit id plus the local date. */\nexport const dedupeKey = (habitId: string, localDate: string) => \`\${habitId}:\${localDate}\`;\n`,
  "src/api/server.ts": `import { createServer } from "node:http";\nimport { routes } from "./routes";\n\nconst port = Number(process.env.PORT ?? 8787);\ncreateServer(routes).listen(port, () => console.log(\`tideline api on :\${port}\`));\n`,
  "src/api/checkins.ts": `import { store } from "./store";\n\n/** POST /checkins: stores the instant in UTC and the user's zone at that moment. */\nexport async function addCheckin(userId: string, habitId: string, zone: string): Promise<void> {\n  await store.checkins.insert({ userId, habitId, at: new Date().toISOString(), zone });\n}\n`,
  "web/pages/today.tsx": `import { HabitRow } from "../components/HabitRow";\nimport { StreakBadge } from "../components/StreakBadge";\n\nexport function Today({ habits }: { habits: HabitView[] }) {\n  return (\n    <main>\n      <h1>Today</h1>\n      {habits.map((h) => <HabitRow key={h.id} habit={h} badge={<StreakBadge days={h.streak} />} />)}\n    </main>\n  );\n}\n`,
  "web/components/StreakBadge.tsx": `/** The streak count in words: "12 days", never a bare number. */\nexport function StreakBadge({ days }: { days: number }) {\n  if (days === 0) return null;\n  return <span className="badge">{days} {days === 1 ? "day" : "days"}</span>;\n}\n`,
  "tests/fixtures/users.ts": `// Made up users only.\nexport const sam = { id: "u-sam", email: "sam@example.com", zone: "Europe/Lisbon" };\nexport const jo = { id: "u-jo", email: "jo@example.com", zone: "Asia/Tokyo" };\nexport const checkin = (at: string, zone?: string) => ({ habitId: "h-water", at: new Date(at), zone });\n`,
  "docs/decisions/streak-days.md": "# Streaks count local days\n\nA streak counts the user's local calendar days, not UTC days. A check-in keeps the day of the zone it was made in.\nOne rest day a week keeps a streak alive.\n",
  "docs/decisions/utc-storage.md": "# Dates are stored in UTC\n\nEvery instant is stored in UTC with the user's zone next to it. Local days are worked out when they are read.\n",
  "docs/decisions/quiet-hours.md": "# Quiet hours\n\nReminders never send between 22:00 and 07:00 in the user's local time. A reminder due then waits for the morning.\n",
  "docs/api.md": "# API\n\n- `POST /checkins` checks a habit in for today.\n- `GET /streaks/:habitId` returns the current streak in local days.\n- `GET /weekly` returns the weekly summary.\n",
};

const rel = (p: string) => p.replace(/\\/g, "/").replace(ROOT, "").replace(/^\/+/, "").replace(/\/+$/, "");
const fail = (): never => {
  throw new Error("Could not read the project folder.");
};
const lang = (p: string) => ({ ts: "typescript", tsx: "typescript", svelte: "svelte", md: "markdown", json: "json", jsonl: "json", sql: "sql", png: null }[p.split(".").pop() ?? ""] ?? null);

function list(path: string): FsEntry[] {
  const dir = rel(path);
  const prefix = dir ? dir + "/" : "";
  const seen = new Map<string, FsEntry>();
  for (const f of Object.keys(files)) {
    if (!f.startsWith(prefix)) continue;
    const rest = f.slice(prefix.length);
    const name = rest.split("/")[0];
    const isDir = rest.includes("/");
    if (seen.has(name)) continue;
    seen.set(name, {
      name, path: prefix + name, is_dir: isDir, size: isDir ? 0 : files[f].length,
      modified_ms: Date.now() - (name.length % 7) * 3600e3, ignored: false,
    });
  }
  return [...seen.values()].sort((a, b) => Number(b.is_dir) - Number(a.is_dir) || a.name.localeCompare(b.name));
}

const diff = `diff --git a/src/streaks/count.ts b/src/streaks/count.ts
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
`;

export const COMMITS: GitCommit[] = [
  { hash: "77c02ab9d8e7f6a5b4c3d2e1f0a1b2c3d4e5f6a7", short: "77c02ab", subject: "Count each check-in in the user's local day", author: "longhaul builder", time_ms: Date.now() - 40 * 60e3 },
  { hash: "5a1e0c2f1e2d3c4b5a69788796a5b4c3d2e1f0a9", short: "5a1e0c2", subject: "Keep streaks across a change of time zone", author: "longhaul builder", time_ms: Date.now() - 3 * 3600e3 },
  { hash: "9d03b7e0c1d2e3f4a5b6c7d8e9f0a1b2c3d4e5f6", short: "9d03b7e", subject: "Send the first day's reminder only once", author: "you", time_ms: Date.now() - 26 * 3600e3 },
  { hash: "3f9c2a1b0c1d2e3f4a5b6c7d8e9f0a1b2c3d4e5f", short: "3f9c2a1", subject: "Add tests for quiet hours", author: "you", time_ms: Date.now() - 2 * 86400e3 },
  { hash: "1b77e40a9b8c7d6e5f4a3b2c1d0e9f8a7b6c5d4e", short: "1b77e40", subject: "Store check-in zones next to the UTC time", author: "you", time_ms: Date.now() - 4 * 86400e3 },
  { hash: "c0ffe12d3e4f5a6b7c8d9e0f1a2b3c4d5e6f7a8b", short: "c0ffe12", subject: "Add the weekly summary endpoint", author: "you", time_ms: Date.now() - 6 * 86400e3 },
  { hash: "4be1c09f1e2d3c4b5a69788796a5b4c3d2e1f0a9", short: "4be1c09", subject: "Habits, check-ins and streaks: first version", author: "you", time_ms: Date.now() - 12 * 86400e3 },
];
const commits: GitCommit[] = scenario === "empty" ? [] : COMMITS;

function register() {
  registerMock("fs_list", (a) => {
    if (scenario === "error") fail();
    const p = String(a.path ?? "").replace(/\\/g, "/");
    // Same message shape as the real backend (FsError::NotFound).
    if (/old-prototype/.test(p)) throw new Error(`${p} does not exist`);
    return list(p);
  });
  registerMock("fs_read", (a): FileContent => {
    if (scenario === "error") fail();
    const p = rel(String(a.path));
    const text = files[p];
    if (text === undefined) throw new Error(`File not found: ${p}`);
    const binary = p.endsWith(".png");
    return { path: p, text: binary ? null : text, size: binary ? 4812 : text.length, binary, truncated: false, language: lang(p) };
  });
  registerMock("fs_write", (a) => {
    if (scenario === "error") fail();
    files[rel(String(a.path))] = String(a.text);
  });
  registerMock("fs_search", (a): SearchHit[] => {
    if (scenario === "error") fail();
    const q = String(a.query ?? "");
    if (!q) return [];
    const cs = Boolean(a.caseSensitive);
    const re = a.regex ? new RegExp(q, cs ? "g" : "gi") : null;
    const hits: SearchHit[] = [];
    for (const [path, text] of Object.entries(files)) {
      text.split("\n").forEach((line, i) => {
        const col = re ? line.search(re) : (cs ? line : line.toLowerCase()).indexOf(cs ? q : q.toLowerCase());
        if (col >= 0) hits.push({ path, line: i + 1, column: col + 1, text: line });
      });
    }
    return hits.slice(0, 500);
  });
  let watchId = 0;
  registerMock("fs_watch", (a) => {
    if (scenario === "error") fail();
    void (a.onEvent as MockChannel<FsEvent>);
    return `watch-${++watchId}`;
  });
  registerMock("fs_unwatch", () => undefined);

  registerMock("git_status", (): GitStatus => {
    if (scenario === "error") fail();
    if (scenario === "empty") return { is_repo: true, branch: "main", head: null, ahead: 0, behind: 0, files: [{ path: "README.md", index: "?", worktree: "?" }] };
    return {
      is_repo: true, branch: "main", head: "77c02ab", ahead: 3, behind: 0,
      files: [
        { path: "src/streaks/count.ts", index: " ", worktree: "M" },
        { path: "src/streaks/localDay.ts", index: "M", worktree: " " },
        { path: "tests/streaks/timezone.test.ts", index: "?", worktree: "?" },
      ],
    };
  });
  registerMock("git_diff", () => (scenario === "error" ? fail() : scenario === "empty" ? "" : diff));
  registerMock("git_log", (a) => (scenario === "error" ? fail() : commits.slice(0, Number(a.limit ?? 50))));
  registerMock("git_branches", () => (scenario === "error" ? fail() : scenario === "empty" ? ["main"] : ["main", "streak-local-day", "weekly-summary-page", "longhaul/night-run-11", "longhaul/night-run-12"]));
  registerMock("git_stage", () => undefined);
  registerMock("git_unstage", () => undefined);
  registerMock("git_commit", () => (scenario === "error" ? fail() : "b3e4f50"));
}

queueMicrotask(register);
