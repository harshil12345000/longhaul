// Browser mock for the Memory page. Answers `memory_graph`, `memory_update`, `memory_forget`,
// `memory_add`, `memory_approve`, `memory_dismiss` and `memory_set_auto_approve` with about 60 believable items
// for the made up Tideline workspace: decisions, facts, preferences, files, sources and summaries of past chats
// and jobs, linked to each other. Three items are out of date because a file they depend on changed.
// Scenarios from `?mock=`: `empty` (nothing learned yet), `error` (every call fails), anything else is the demo.
import { isTauri, registerMock } from "../index";
import { memoryUsedIn } from "../../../views/memory/memory.logic";
import type { LinkKind, MemoryGraph, MemoryItem, MemoryLink, MemoryType, OriginKind, Use } from "../../../views/memory/memory.logic";

const scenario = new URLSearchParams(location.search).get("mock") ?? "";
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
function fail(): never {
  throw new Error("The Longhaul backend did not answer.");
}

const now = Date.now();
const hoursAgo = (h: number) => new Date(now - h * 3_600_000).toISOString();

// chats and jobs that used memory
const USERS: Record<string, { kind: "chat" | "job"; title: string }> = {
  "c-midnight": { kind: "chat", title: "Why does the streak reset at midnight UTC?" },
  "c-twice": { kind: "chat", title: "The reminder is sent twice on the first day" },
  "c-quiet": { kind: "chat", title: "Add tests for quiet hours" },
  "c-rename": { kind: "chat", title: "Rename Habit to Routine everywhere" },
  "c-checkins": { kind: "chat", title: "Review the check-ins table change" },
  "j-12": { kind: "job", title: "Streaks should survive a change of time zone" },
  "j-11": { kind: "job", title: "The reminder is sent once on the first day" },
};

const ORIGIN_LABEL: Record<string, string> = {
  ...Object.fromEntries(Object.entries(USERS).map(([id, u]) => [id, u.title])),
  you: "You",
  style: "Your Style answers",
};

/** Spread `uses` over the given chats and jobs, most to the first. */
function spread(uses: number, ids: string[], lastHours: number): Use[] {
  if (uses === 0 || ids.length === 0) return [];
  const weights = ids.map((_, i) => 1 / (i + 1));
  const sum = weights.reduce((a, b) => a + b, 0);
  let left = uses;
  return ids.map((id, i) => {
    const times = i === ids.length - 1 ? left : Math.max(1, Math.round((uses * weights[i]) / sum));
    left -= times;
    return { kind: USERS[id].kind, id, title: USERS[id].title, times: Math.max(times, 1), at: hoursAgo(lastHours + i * 7) };
  });
}

interface Seed {
  id: string;
  type: MemoryType;
  title: string;
  text: string;
  /** "you", "style", a chat or job id, or a file path (origin kind file). */
  from: string;
  h: number;
  c: number;
  uses: number;
  by?: string[];
  file?: string;
  stale?: string;
  pinned?: boolean;
  tags?: string[];
}

function make(s: Seed): MemoryItem {
  const kind: OriginKind = s.from === "you" || s.from === "style" ? "you" : USERS[s.from] ? USERS[s.from].kind : "file";
  return {
    id: s.id,
    type: s.type,
    title: s.title,
    text: s.text,
    origin: { kind, label: ORIGIN_LABEL[s.from] ?? s.from },
    at: hoursAgo(s.h),
    confidence: s.c,
    uses: s.uses,
    usedBy: spread(s.uses, s.by ?? [], 2 + (s.h % 11)),
    pinned: !!s.pinned,
    file: s.file,
    stale: s.stale ? { reason: s.stale, at: hoursAgo(2) } : undefined,
    tags: s.tags,
  };
}

const ALL = ["c-midnight", "j-12", "c-twice", "c-quiet", "j-11", "c-rename", "c-checkins"];
const DAYS = "docs/decisions/streak-days.md";
const UTC = "docs/decisions/utc-storage.md";
const QUIET = "docs/decisions/quiet-hours.md";

// Made up project facts for the demo: no real people, habits or accounts.
const SEEDS: Seed[] = [
  // decisions
  { id: "d-localday", type: "decision", title: "Streaks are counted in the user's local day", text: "A check-in counts for the calendar day where the user was when they checked in. Midnight UTC means nothing to a streak.", from: DAYS, h: 400, c: 0.99, uses: 61, by: ALL, pinned: true, tags: ["streaks", "time zones"], file: DAYS },
  { id: "d-utc", type: "decision", title: "Dates are stored in UTC", text: "Every timestamp in the database is UTC, with the user's zone stored next to it. Local time is worked out only when counting or showing.", from: UTC, h: 390, c: 0.99, uses: 44, by: ["c-checkins", "j-12", "c-rename", "c-midnight"], pinned: true, tags: ["storage", "time zones"], file: UTC },
  { id: "d-quiet", type: "decision", title: "Reminders never send between 22:00 and 07:00 local", text: "Quiet hours are fixed in the user's local time. A reminder that falls inside them moves to 07:00, or is skipped if the habit is already done.", from: QUIET, h: 300, c: 0.97, uses: 33, by: ["c-twice", "j-12", "j-11"], pinned: true, tags: ["reminders"], file: QUIET },
  { id: "d-npm", type: "decision", title: "npm, not pnpm", text: "Tideline uses npm with package-lock.json and Node 22. npm run check runs format, lint, typecheck and the tests.", from: "README.md", h: 380, c: 0.96, uses: 39, by: ALL, tags: ["tooling"], file: "README.md" },
  { id: "d-madeup", type: "decision", title: "Local runs use made up users only", text: "Tests, fixtures and local runs use made up users (Sam in Lisbon, Jo in Tokyo). No real person's habits ever enter the repo.", from: "you", h: 420, c: 0.99, uses: 27, by: ["c-quiet", "j-12", "j-11"], pinned: true, tags: ["privacy"] },
  { id: "d-rest", type: "decision", title: "One rest day a week keeps a streak alive", text: "A user may miss one local day per week without losing the streak. The rest day shows as a hollow dot.", from: "j-11", h: 60, c: 0.9, uses: 18, by: ["j-11", "c-quiet", "c-rename"], tags: ["streaks"] },
  { id: "d-dedupe", type: "decision", title: "Each reminder has a dedupe key", text: "The scheduler keys every reminder by habit id plus local date, so the same reminder never sends twice.", from: "j-11", h: 350, c: 0.93, uses: 15, by: ["c-twice", "j-12"], tags: ["reminders"] },
  { id: "d-zone", type: "decision", title: "The time zone comes from the user's settings", text: "Streak and reminder code reads the zone from the user's settings, never from the server or the browser clock.", from: "c-midnight", h: 70, c: 0.88, uses: 9, by: ["c-midnight", "j-12"], tags: ["time zones"] },
  { id: "d-private", type: "decision", title: "Habit names are private", text: "Habit names are never logged and never sent to analytics. Logs and history rows use the habit id.", from: "docs/privacy.md", h: 200, c: 0.92, uses: 14, by: ["c-quiet", "j-11"], file: "docs/privacy.md", tags: ["privacy"] },

  // facts
  { id: "f-snake", type: "fact", title: "Table columns are snake_case", text: "SQLite columns are snake_case (habit_id, checked_at). src/api/store.ts maps them to camelCase fields.", from: "src/api/store.ts", h: 120, c: 0.94, uses: 31, by: ["c-checkins", "j-12", "c-midnight"], file: "src/api/store.ts", tags: ["storage"] },
  { id: "f-localday", type: "fact", title: "localDay() uses the check-in's own zone", text: "localDay() in src/streaks/localDay.ts formats a check-in in the zone it was made in, and falls back to the user's zone.", from: "src/streaks/localDay.ts", h: 6, c: 0.9, uses: 22, by: ["c-midnight", "j-12"], file: "src/streaks/localDay.ts", stale: "src/streaks/localDay.ts changed 2 hours ago in the job \"Streaks should survive a change of time zone\", after this was learned. Agents treat it as a hint until you confirm it.", tags: ["streaks"] },
  { id: "f-layout", type: "fact", title: "The repo has four parts", text: "src/habits, src/streaks and src/reminders hold the rules, src/api serves them over HTTP and web/ is the browser app. tests/ mirrors the src folders.", from: "README.md", h: 300, c: 0.86, uses: 25, by: ALL.slice(0, 5), file: "README.md", tags: ["layout"] },
  { id: "f-scheduler", type: "fact", title: "Reminders go through the scheduler", text: "Nothing sends a reminder directly. src/reminders/scheduler.ts picks the next time and the worker sends it once.", from: "c-twice", h: 75, c: 0.9, uses: 16, by: ["c-twice", "j-12"], file: "src/reminders/scheduler.ts", tags: ["reminders"] },
  { id: "f-history", type: "fact", title: "History rows keep the local date and the zone", text: "Every streak change writes a history row with the local date, the zone and the reason, never the habit name.", from: "src/api/history.ts", h: 230, c: 0.88, uses: 12, by: ["j-12", "c-checkins"], file: "src/api/history.ts", tags: ["storage", "privacy"] },
  { id: "f-dbreset", type: "fact", title: "API tests start from a fresh SQLite file", text: "Files under tests/api start from a fresh data/test.db; npm run db:reset rebuilds the local data/dev.db.", from: "README.md", h: 350, c: 0.95, uses: 20, by: ["c-checkins", "j-12", "j-11"], file: "README.md", tags: ["tests"] },
  { id: "f-firstday", type: "fact", title: "firstDay() schedules at creation time", text: "firstDay() in src/reminders/firstDay.ts scheduled the first reminder when the habit was made, and the scheduler added the chosen time as well.", from: "src/reminders/firstDay.ts", h: 72, c: 0.85, uses: 7, by: ["c-twice"], file: "src/reminders/firstDay.ts", stale: "A newer change to src/reminders/scheduler.ts moved the first send yesterday, after this was learned. The function may not schedule at creation any more.", tags: ["reminders"] },
  { id: "f-midnight", type: "fact", title: "The streak used to reset at midnight UTC", text: "Before the fix, currentStreak() compared UTC dates, so a check-in at 23:30 in Lisbon in summer counted for the next day.", from: "c-midnight", h: 1, c: 0.4, uses: 2, by: ["c-midnight"] },
  { id: "f-rename", type: "fact", title: "Renaming Habit touches 41 files", text: "A rename of Habit to Routine touches 41 files in src/, web/ and tests/; the database table keeps the name habits.", from: "c-rename", h: 260, c: 0.87, uses: 13, by: ["c-rename", "j-11"], tags: ["naming"] },
  { id: "f-node", type: "fact", title: "Needs Node 22", text: "The repo needs Node 22 or later; .nvmrc pins the version CI uses.", from: ".nvmrc", h: 500, c: 0.97, uses: 9, by: ["j-12", "j-11"], file: ".nvmrc" },
  { id: "f-ci", type: "fact", title: "CI runs the same checks", text: "CI runs npm run check on every pull request, then the AI judges on the web screenshots in a separate job.", from: ".github/workflows/ci.yml", h: 380, c: 0.91, uses: 11, by: ["j-12", "j-11"], file: ".github/workflows/ci.yml" },
  { id: "f-coverage", type: "fact", title: "Coverage is a reading aid", text: "npm run test:coverage prints a table for src/ and web/. No threshold fails the build.", from: "README.md", h: 330, c: 0.85, uses: 4, by: ["c-quiet"] },
  { id: "f-lf", type: "fact", title: "LF line endings everywhere", text: ".gitattributes forces LF on every system and .editorconfig matches it, so Windows checkouts stay clean.", from: ".gitattributes", h: 450, c: 0.93, uses: 6, by: ["c-rename"], file: ".gitattributes" },

  // preferences
  { id: "p-plain", type: "preference", title: "Plain, kind words", text: "Anything a user reads (reminders, empty states, the weekly summary) is one short, kind sentence. No guilt and no exclamation marks.", from: "you", h: 50, c: 0.9, uses: 29, by: ["j-12", "c-midnight", "j-11"], pinned: true, tags: ["copy"] },
  { id: "p-calm", type: "preference", title: "Calm spacing", text: "The app prefers generous whitespace around habit rows over dividers and borders.", from: "style", h: 55, c: 0.82, uses: 12, by: ["j-12"], tags: ["style"] },
  { id: "p-noguilt", type: "preference", title: "A missed day is never red", text: "A missed day shows as an empty dot, never as red or a warning. Streaks encourage; they do not scold.", from: "you", h: 100, c: 0.88, uses: 10, by: ["j-11", "c-quiet"], tags: ["style"] },
  { id: "p-small", type: "preference", title: "Small, focused pull requests", text: "One behaviour per pull request, with a test that was red before the change.", from: "you", h: 520, c: 0.9, uses: 21, by: ["j-12", "j-11", "c-midnight"] },
  { id: "p-status", type: "preference", title: "Status is a word plus a shape", text: "Never show a day's status by color alone; pair it with a filled, hollow or empty dot and a word such as Done, Rest or Missed.", from: "style", h: 80, c: 0.8, uses: 7, by: ["j-12"], tags: ["style", "accessibility"] },
  { id: "p-dense", type: "preference", title: "Dense habit list", text: "The habit list should be dense so ten habits fit on one phone screen. A guess from one answer.", from: "c-quiet", h: 240, c: 0.5, uses: 2, by: ["c-quiet"] },
  { id: "p-case", type: "preference", title: "Sentence case", text: "Headings, buttons and summaries use sentence case.", from: "you", h: 380, c: 0.93, uses: 14, by: ["j-11", "j-12"], tags: ["copy"] },

  // files and modules
  { id: "m-localday", type: "file", title: "src/streaks/localDay.ts", text: "Turns a UTC timestamp and a zone into a local calendar date (yyyy-MM-dd).", from: "src/streaks/localDay.ts", h: 6, c: 0.92, uses: 40, by: ["c-midnight", "j-12"], file: "src/streaks/localDay.ts", stale: "src/streaks/localDay.ts changed 2 hours ago. This summary of the file was written before that.", tags: ["streaks"] },
  { id: "m-count", type: "file", title: "src/streaks/count.ts", text: "currentStreak() walks back from today's local date while each day has a check-in or a rest day.", from: "src/streaks/count.ts", h: 90, c: 0.9, uses: 26, by: ["c-midnight", "j-12"], file: "src/streaks/count.ts" },
  { id: "m-scheduler", type: "file", title: "src/reminders/scheduler.ts", text: "nextReminder() finds the next send time in the user's zone and skips quiet hours.", from: "src/reminders/scheduler.ts", h: 70, c: 0.9, uses: 15, by: ["c-twice"], file: "src/reminders/scheduler.ts" },
  { id: "m-quiet", type: "file", title: "src/reminders/quietHours.ts", text: "inQuietHours() is true between 22:00 and 07:00 in the user's local time.", from: "src/reminders/quietHours.ts", h: 75, c: 0.9, uses: 14, by: ["c-twice", "j-12"], file: "src/reminders/quietHours.ts" },
  { id: "m-store", type: "file", title: "src/api/store.ts", text: "Reads and writes the SQLite file and maps the snake_case columns to camelCase fields.", from: "src/api/store.ts", h: 72, c: 0.9, uses: 18, by: ["c-checkins", "j-12"], file: "src/api/store.ts" },
  { id: "m-checkins", type: "file", title: "src/api/checkins.ts", text: "POST /checkins stores the check-in in UTC with the user's zone and returns the new streak.", from: "src/api/checkins.ts", h: 150, c: 0.88, uses: 19, by: ["c-midnight", "j-12", "j-11"], file: "src/api/checkins.ts" },
  { id: "m-lintrule", type: "file", title: "tools/lint-rules/no-server-zone.js", text: "A lint rule that fails on getTimezoneOffset() or the server's zone inside src/streaks and src/reminders.", from: "tools/lint-rules/no-server-zone.js", h: 72, c: 0.92, uses: 11, by: ["c-rename"], file: "tools/lint-rules/no-server-zone.js" },
  { id: "m-settings", type: "file", title: "src/habits/settings.ts", text: "User settings: time zone, week start and reminder times. Data only.", from: "src/habits/settings.ts", h: 110, c: 0.85, uses: 8, by: ["c-rename", "c-quiet"], file: "src/habits/settings.ts" },
  { id: "m-badge", type: "file", title: "web/components/StreakBadge.tsx", text: "The streak badge: the count, the word days and a small wave icon.", from: "web/components/StreakBadge.tsx", h: 190, c: 0.87, uses: 9, by: ["c-quiet", "j-11"], file: "web/components/StreakBadge.tsx" },

  // sources
  { id: "s-days", type: "source", title: "Decision: streak days", text: "docs/decisions/streak-days.md: why streaks follow the user's local day, the rest day rule and the travel cases.", from: DAYS, h: 400, c: 1, uses: 24, by: ["c-rename", "j-12", "c-midnight"], file: DAYS, tags: ["docs"] },
  { id: "s-utc", type: "source", title: "Decision: UTC storage", text: "docs/decisions/utc-storage.md: why every timestamp is stored in UTC with the zone next to it.", from: UTC, h: 260, c: 0.95, uses: 12, by: ["j-12", "c-midnight"], file: UTC, tags: ["docs"] },
  { id: "s-quiet", type: "source", title: "Decision: quiet hours", text: "docs/decisions/quiet-hours.md: why reminders wait between 22:00 and 07:00 local, and what happens to a skipped one.", from: QUIET, h: 220, c: 0.93, uses: 10, by: ["j-12", "c-twice"], file: QUIET, tags: ["docs", "reminders"] },
  { id: "s-tz", type: "source", title: "Time zone database notes", text: "How zone names like Europe/Lisbon work, and why offsets change with summer time.", from: "you", h: 600, c: 0.9, uses: 4, by: ["c-checkins"] },
  { id: "s-review", type: "source", title: "Weekly summary review notes, Dec 2", text: "Notes from the design review: calmer rows, no red for missed days, a streak badge that reads at a glance.", from: "you", h: 220, c: 0.88, uses: 6, by: ["j-12"] },

  // summaries of past chats and jobs
  { id: "j-streakjob", type: "summary", title: "Job: streaks should survive a change of time zone", text: "night-run-12 split the streak fix into 7 tasks; 2 are done and checked. It learned that a check-in keeps the zone it was made in.", from: "j-12", h: 8, c: 0.9, uses: 9, by: ["c-midnight", "c-rename"] },
  { id: "j-reminderjob", type: "summary", title: "Job: the reminder is sent once on the first day", text: "night-run-11 added a dedupe key of habit id plus local date. The first-day cases went from 31 of 40 to 40 of 40 sending once.", from: "j-11", h: 240, c: 0.92, uses: 7, by: ["c-quiet"] },
  { id: "j-twice", type: "summary", title: "Chat: the reminder is sent twice on the first day", text: "The first reminder was scheduled at creation and again at the chosen time. Now firstDay() only picks the chosen time, with a test.", from: "c-twice", h: 70, c: 0.9, uses: 5, by: ["j-12"] },
  { id: "j-midnight", type: "summary", title: "Chat: why the streak reset at midnight UTC", text: "The count compared UTC dates. Now it compares local dates; three tests pin it down.", from: "c-midnight", h: 0.5, c: 0.88, uses: 2, by: ["j-12"] },
];

const PENDING: Seed[] = [
  { id: "n-travel", type: "fact", title: "A check-in keeps its own zone", text: "When a user changes zone, earlier check-ins stay on the day they were made; only new check-ins use the new zone.", from: "c-midnight", h: 1, c: 0.85, uses: 0, file: "src/streaks/timezone.ts" },
  { id: "n-flight", type: "decision", title: "No streak reset during a flight", text: "A day that is shorter than 24 hours because of travel never ends a streak on its own.", from: "j-12", h: 2, c: 0.9, uses: 0 },
  { id: "n-note", type: "preference", title: "The travel note is short", text: "If the app shows a note after a zone change, it is one short sentence that says the streak is safe.", from: "style", h: 3, c: 0.65, uses: 0 },
  { id: "n-skip", type: "fact", title: "A done habit skips its reminder", text: "If the habit is already checked in today, the scheduler skips that day's reminder.", from: "c-quiet", h: 5, c: 0.75, uses: 0 },
  { id: "n-cases40", type: "fact", title: "The first-day test set has 40 cases", text: "tests/reminders/first-day.cases.ts holds 40 made up habits, each with a creation time, a reminder time and the expected sends.", from: "tests/reminders/first-day.cases.ts", h: 6, c: 0.9, uses: 0, file: "tests/reminders/first-day.cases.ts" },
];

const L = (from: string, to: string, kind: LinkKind = "relates"): MemoryLink => ({ from, to, kind });
const LINKS: MemoryLink[] = [
  L("d-localday", "s-days"), L("d-utc", "s-utc"), L("d-quiet", "s-quiet"), L("d-zone", "m-lintrule", "depends"), L("d-zone", "m-settings"),
  L("d-npm", "f-node"), L("d-npm", "f-ci"), L("d-npm", "f-dbreset"), L("d-utc", "m-store"), L("d-utc", "f-snake"),
  L("f-snake", "m-store"), L("f-localday", "m-localday", "depends"), L("f-localday", "d-localday"), L("f-midnight", "f-localday", "replaces"),
  L("d-localday", "m-localday"), L("d-localday", "m-count"), L("m-count", "m-localday"), L("m-checkins", "m-count"), L("m-checkins", "f-layout"),
  L("f-layout", "s-days"), L("f-scheduler", "m-scheduler", "depends"), L("d-dedupe", "m-scheduler"), L("d-dedupe", "f-firstday"),
  L("f-firstday", "m-scheduler"), L("j-twice", "d-dedupe"), L("j-twice", "m-scheduler"), L("f-history", "f-layout"),
  L("d-rest", "j-reminderjob"), L("d-rest", "p-plain"), L("d-quiet", "m-quiet"), L("j-reminderjob", "m-scheduler"),
  L("d-madeup", "m-settings"), L("d-madeup", "d-private"), L("f-rename", "m-settings"), L("f-rename", "d-rest"),
  L("p-dense", "p-calm", "contradicts"), L("p-calm", "s-review"), L("p-noguilt", "s-review"), L("p-status", "s-review"), L("p-plain", "s-review"),
  L("p-small", "f-ci"), L("p-case", "p-plain"), L("j-streakjob", "f-localday"), L("j-streakjob", "m-localday"), L("j-streakjob", "d-localday"),
  L("j-midnight", "f-localday"), L("j-midnight", "f-midnight"), L("s-tz", "d-utc"), L("d-private", "f-history"), L("f-lf", "m-lintrule"),
  L("f-coverage", "m-badge"), L("f-dbreset", "m-store"), L("m-badge", "s-review"),
  // links of the proposals, used once they are approved
  L("n-travel", "f-localday", "depends"), L("n-travel", "d-zone"), L("n-flight", "d-localday"), L("n-note", "p-plain"), L("n-skip", "d-quiet"),
  L("n-cases40", "d-dedupe"),
];

let items: MemoryItem[] = scenario === "empty" ? [] : SEEDS.map(make);
let pending: MemoryItem[] = scenario === "empty" ? [] : PENDING.map(make);
let links: MemoryLink[] = scenario === "empty" ? [] : LINKS;
let autoApprove = false;
let added = 0;

function find(id: string): MemoryItem {
  const it = items.find((i) => i.id === id);
  if (!it) throw new Error("That memory is gone. Reload the page.");
  return it;
}

queueMicrotask(() => {
  if (isTauri) return; // the real app never answers from this file
  registerMock("memory_graph", async (a): Promise<MemoryGraph> => {
    await wait(20);
    if (scenario === "error") fail();
    return { project: String(a.project ?? "tideline"), items, links, pending, autoApprove };
  });
  registerMock("memory_update", async (a): Promise<MemoryItem> => {
    if (scenario === "error") fail();
    const p = (a.patch ?? {}) as { title?: string; text?: string; pinned?: boolean; confirm?: boolean };
    const old = find(String(a.id));
    const next: MemoryItem = {
      ...old,
      ...(p.title !== undefined ? { title: p.title } : {}),
      ...(p.text !== undefined ? { text: p.text, origin: { kind: "you", label: "You" }, confidence: 1 } : {}),
      ...(p.pinned !== undefined ? { pinned: p.pinned } : {}),
      ...(p.confirm ? { stale: undefined, at: new Date().toISOString() } : {}),
    };
    items = items.map((i) => (i.id === old.id ? next : i));
    return next;
  });
  registerMock("memory_forget", async (a) => {
    if (scenario === "error") fail();
    const id = String(a.id);
    items = items.filter((i) => i.id !== id);
    links = links.filter((l) => l.from !== id && l.to !== id);
  });
  registerMock("memory_add", async (a): Promise<MemoryItem> => {
    if (scenario === "error") fail();
    const it: MemoryItem = {
      id: `you-${++added}`,
      type: a.type as MemoryType,
      title: String(a.title),
      text: String(a.text),
      origin: { kind: "you", label: "You" },
      at: new Date().toISOString(),
      confidence: 1,
      uses: 0,
      usedBy: [],
      pinned: false,
    };
    items = [...items, it];
    return it;
  });
  registerMock("memory_approve", async (a): Promise<MemoryItem[]> => {
    if (scenario === "error") fail();
    const ids = new Set((a.ids as string[]) ?? []);
    const moved = pending.filter((p) => ids.has(p.id));
    pending = pending.filter((p) => !ids.has(p.id));
    items = [...items, ...moved];
    return moved;
  });
  registerMock("memory_dismiss", async (a) => {
    if (scenario === "error") fail();
    const ids = new Set((a.ids as string[]) ?? []);
    pending = pending.filter((p) => !ids.has(p.id));
    links = links.filter((l) => !ids.has(l.from) && !ids.has(l.to));
  });
  registerMock("memory_used_in", async (a): Promise<MemoryItem[]> => {
    if (scenario === "error") fail();
    return memoryUsedIn(items, String(a.chat));
  });
  registerMock("memory_exclude", async (a) => {
    if (scenario === "error") fail();
    const chat = String(a.chat);
    const id = String(a.id);
    items = items.map((i) => (i.id === id ? { ...i, usedBy: i.usedBy.filter((u) => u.id !== chat) } : i));
  });
  registerMock("memory_set_auto_approve", async (a) => {
    if (scenario === "error") fail();
    autoApprove = !!a.on;
  });
});
