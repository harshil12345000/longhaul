// Browser mock for the review queue and the Taste Lab. Answers `review_queue`, `review_resolve`,
// `taste_knobs`, `taste_set_knob`, `taste_copy` and `taste_pick_copy` for the made up Tideline habit app.
// Knobs follow the default knob table (shape, space, type, color, motion). Card images are inline SVG renders of
// the made up Tideline web app (the Today page, the streak badge, the weekly summary email) at 1280 and 390 px,
// before and after a change. Everything is made up: no real people or data.
// Scenarios from `?mock=`: `empty` (nothing yet), `error` (every call fails), anything else is the rich demo.
import { registerMock } from "../index";
import { demoNight } from "./night";
import type { CardVerdict, Knob, ReviewCard } from "../gen";
import type { Direction, Principle, Question, Reference, StyleDoc, StyleState } from "../../../views/taste/style.logic";
import { BRIEF_MAX, briefOf } from "../../../views/taste/style.logic";

const scenario = new URLSearchParams(location.search).get("mock") ?? "";
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
function fail(): never {
  throw new Error("The Longhaul backend did not answer.");
}

// ---------------------------------------------------------------- knobs

const K = (
  id: string, label: string, unit: string, min: number, max: number, value: number,
  lo = min, hi = max, answers = 0, importance = 0.5, kind: Knob["kind"] = { type: "continuous" },
): Knob => ({ id, label, css_var: `--${id}`, unit, kind, min, max, value, range_lo: lo, range_hi: hi, answers, importance });

const FONTS = ["Instrument Sans", "Segoe UI", "Georgia", "Commit Mono"];

let knobs: Knob[] = [
  // shape
  K("radius-base", "Corner radius", "px", 0, 24, 8, 6, 9, 4, 0.8),
  K("radius-ratio", "Radius ratio", "", 1.25, 2, 1.5, 1.25, 2, 0, 0.3),
  K("radius-control", "Control roundness", "", 0, 1, 0.25, 0, 0.6, 1, 0.5),
  K("border-width", "Border width", "px", 0, 2, 1, 0.5, 1.5, 1, 0.35),
  K("elevation", "Elevation", "", 0, 3, 1, 0, 3, 0, 0.4, { type: "ordinal", steps: 4 }),
  // space
  K("space-unit", "Spacing unit", "px", 2, 8, 4, 3, 6.5, 2, 0.9),
  K("space-ratio", "Spacing ratio", "", 1.25, 2, 1.5, 1.25, 2, 0, 0.45),
  K("control-height", "Control height", "px", 32, 48, 40, 32, 48, 0, 0.6),
  K("measure", "Line length", "ch", 50, 80, 66, 56, 76, 1, 0.4),
  // type
  K("font-family", "Typeface", "", 0, 3, 0, 0, 3, 0, 0.7, { type: "categorical", options: FONTS }),
  K("font-size-base", "Body size", "px", 14, 20, 16, 15, 18, 2, 0.75),
  K("type-ratio", "Type scale", "", 1.067, 1.5, 1.25, 1.125, 1.333, 1, 0.65),
  K("lh-body", "Body line height", "", 1.35, 1.8, 1.55, 1.35, 1.8, 0, 0.4),
  K("lh-heading", "Heading line height", "", 1, 1.3, 1.15, 1, 1.3, 0, 0.25),
  K("tracking-heading", "Heading tracking", "em", -0.04, 0.02, -0.015, -0.04, 0.02, 0, 0.3),
  K("weight-heading", "Heading weight", "", 500, 800, 650, 550, 750, 1, 0.5),
  // color
  K("accent-l", "Accent lightness", "", 0.45, 0.75, 0.52, 0.45, 0.75, 0, 0.55),
  K("accent-c", "Accent chroma", "", 0.03, 0.25, 0.11, 0.06, 0.2, 1, 0.5),
  K("accent-h", "Accent hue", "deg", 0, 360, 75, 60, 95, 3, 0.7),
  K("neutral-chroma", "Neutral warmth", "", 0, 0.03, 0.008, 0, 0.03, 0, 0.3),
  K("surface-step", "Surface contrast", "", 0.01, 0.06, 0.03, 0.01, 0.06, 0, 0.35),
  // motion
  K("motion-duration", "Motion duration", "ms", 0, 400, 160, 80, 260, 1, 0.3),
];

// ---------------------------------------------------------------- SVG renders of the Tideline web app

const FONT = "Segoe UI, system-ui, sans-serif";
const esc = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;");
const r = (x: number, y: number, w: number, h: number, fill: string, rx = 0, extra = "") =>
  `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${rx}" fill="${fill}" ${extra}/>`;
const t = (x: number, y: number, s: string, size: number, fill: string, weight = 400, anchor = "start") =>
  `<text x="${x}" y="${y}" font-family="${FONT}" font-size="${size}" font-weight="${weight}" fill="${fill}" text-anchor="${anchor}">${esc(s)}</text>`;
const svg = (w: number, h: number, body: string) =>
  `data:image/svg+xml;charset=utf-8,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">${body}</svg>`)}`;

const INK = "#16201f", MUTED = "#5d6b69", LINE = "#dde6e4", PAGE = "#f5f9f8", CARD = "#ffffff", BRAND = "#1f6f6a";

interface Look { pad: number; gap: number; radius: number; tidy: boolean }
const BEFORE: Look = { pad: 10, gap: 6, radius: 0, tidy: false };
const AFTER: Look = { pad: 24, gap: 16, radius: 10, tidy: true };

const ITEMS = [
  { name: "Drink water", note: "12 day streak", time: "08:00", swatch: "#a9d3e0" },
  { name: "Read 10 pages", note: "Done today", time: "21:00", swatch: "#c9dcae" },
  { name: "Walk after lunch", note: "Rest day used", time: "13:00", swatch: "#e8cf96" },
];

function header(w: number, L: Look, phone: boolean): string {
  const h = phone ? 52 : 64;
  return (
    r(0, 0, w, h, CARD) + r(0, h - 1, w, 1, LINE) +
    t(L.pad + 4, h / 2 + 6, "tideline", phone ? 17 : 19, INK, 700) +
    (phone
      ? t(w - L.pad - 4, h / 2 + 5, "Today (3)", 14, INK, 600, "end")
      : t(w - L.pad - 300, h / 2 + 5, "Habits", 14, MUTED) + t(w - L.pad - 190, h / 2 + 5, "Weekly", 14, MUTED) + t(w - L.pad - 4, h / 2 + 5, "Today (3)", 14, INK, 600, "end"))
  );
}

function itemRow(x: number, y: number, w: number, it: (typeof ITEMS)[number], L: Look, phone: boolean, i: number): string {
  const th = phone ? 64 : 84;
  const ragged = L.tidy ? 0 : [0, 14, -6][i];
  const timeX = x + w - L.pad + ragged;
  return (
    r(x + L.pad, y, th, th, it.swatch, L.radius * 0.7) +
    t(x + L.pad + th + L.gap + 4, y + (phone ? 22 : 28), it.name, phone ? 15 : 16, INK, 600) +
    t(x + L.pad + th + L.gap + 4, y + (phone ? 42 : 50), it.note, phone ? 13 : 14, MUTED) +
    r(x + L.pad + th + L.gap + 4, y + (phone ? 50 : 60), phone ? 74 : 86, phone ? 22 : 24, CARD, L.radius * 0.6, `stroke="${LINE}"`) +
    t(x + L.pad + th + L.gap + 4 + (phone ? 37 : 43), y + (phone ? 66 : 77), "Check in", 13, INK, 400, "middle") +
    t(timeX, y + (phone ? 22 : 28), it.time, phone ? 15 : 16, INK, 600, "end")
  );
}

function listDesktop(L: Look): string {
  const w = 1280, h = 800;
  let b = r(0, 0, w, h, PAGE) + header(w, L, false);
  const top = 64 + L.pad * 2 + 8;
  b += t(96, top + 26, "Today", 32, INK, 700);
  b += t(96, top + 54, "Three habits today. Each one shows its streak and reminder time.", 15, MUTED);
  const listY = top + 78, listW = 700;
  b += r(96, listY, listW, ITEMS.length * (84 + L.gap * 2) + L.pad * 2, CARD, L.radius, `stroke="${LINE}"`);
  ITEMS.forEach((it, i) => {
    const y = listY + L.pad + i * (84 + L.gap * 2);
    b += itemRow(96, y, listW, it, L, false, i);
    if (i < ITEMS.length - 1) b += r(96 + L.pad, y + 84 + L.gap, listW - L.pad * 2, 1, LINE);
  });
  const sx = 96 + listW + (L.tidy ? 32 : 18), sy = listY + (L.tidy ? 0 : 22), sw = 1280 - 96 - sx;
  b += r(sx, sy, sw, 252 + L.pad, CARD, L.radius, `stroke="${LINE}"`);
  b += t(sx + L.pad + 4, sy + L.pad + 22, "This week", 17, INK, 700);
  const rows: [string, string][] = [["Check-ins", "18"], ["Rest days", "1"], ["Longest streak", "12 days"]];
  rows.forEach(([a, v], i) => {
    const y = sy + L.pad + 62 + i * (L.tidy ? 32 : 24);
    b += t(sx + L.pad + 4, y, a, 15, i === 2 ? INK : MUTED, i === 2 ? 700 : 400);
    b += t(sx + sw - L.pad - 4 + (L.tidy ? 0 : i * 5), y, v, 15, INK, i === 2 ? 700 : 500, "end");
  });
  const by = sy + L.pad + (L.tidy ? 168 : 150);
  b += r(sx + L.pad, by, sw - L.pad * 2 + (L.tidy ? 0 : 26), L.tidy ? 46 : 36, INK, L.radius * 0.7);
  b += t(sx + L.pad + (L.tidy ? (sw - L.pad * 2) / 2 : 14), by + (L.tidy ? 29 : 23), L.tidy ? "See the weekly summary" : "CHECK IN ALL NOW", 15, "#ffffff", 600, L.tidy ? "middle" : "start");
  b += t(sx + sw / 2, by + (L.tidy ? 74 : 58), "Edit habits", 14, BRAND, 500, "middle");
  return svg(w, h, b);
}

function listPhone(L: Look): string {
  const w = 390, h = 844;
  let b = r(0, 0, w, h, PAGE) + header(w, L, true);
  const top = 52 + L.pad + 10;
  b += t(L.pad + 4, top + 24, "Today", 26, INK, 700);
  b += t(L.pad + 4, top + 48, "Three habits today.", 13, MUTED);
  const listY = top + 66, listW = w - L.pad * 2;
  b += r(L.pad, listY, listW, ITEMS.length * (64 + L.gap * 2) + L.pad, CARD, L.radius, `stroke="${LINE}"`);
  ITEMS.forEach((it, i) => {
    const y = listY + L.pad / 2 + L.gap + i * (64 + L.gap * 2);
    b += itemRow(L.pad, y, listW + (L.tidy ? 0 : 30), it, L, true, i);
  });
  const sy = listY + ITEMS.length * (64 + L.gap * 2) + L.pad + L.gap + 12;
  b += r(L.pad, sy, listW, 190, CARD, L.radius, `stroke="${LINE}"`);
  b += t(L.pad + 16, sy + 30, "This week", 16, INK, 700);
  [["Check-ins", "18"], ["Rest days", "1"], ["Longest streak", "12 days"]].forEach(([a, v], i) => {
    const y = sy + 62 + i * 26;
    b += t(L.pad + 16, y, a, 14, i === 2 ? INK : MUTED, i === 2 ? 700 : 400);
    b += t(w - L.pad - 16, y, v, 14, INK, i === 2 ? 700 : 500, "end");
  });
  const by = sy + 190 + L.gap + 10;
  const bw = L.tidy ? listW : listW + 48; // before: the button runs off the screen
  b += r(L.pad, by, bw, L.tidy ? 50 : 40, INK, L.radius * 0.7);
  b += t(L.pad + bw / 2, by + (L.tidy ? 31 : 26), L.tidy ? "See the weekly summary" : "CHECK IN ALL NOW", 15, "#ffffff", 600, "middle");
  return svg(w, h, b);
}

function weeklyEmail(phone: boolean, L: Look): string {
  const w = phone ? 390 : 1280, h = phone ? 844 : 800;
  const cw = phone ? w - L.pad * 2 : 600, cx = (w - cw) / 2;
  let b = r(0, 0, w, h, "#e8efed");
  b += r(cx, 40, cw, h - 80, CARD, L.radius, `stroke="${LINE}"`);
  let y = 40 + L.pad + 32;
  b += t(cx + L.pad + 8, y, "tideline", 18, INK, 700);
  y += L.tidy ? 48 : 34;
  b += t(cx + L.pad + 8, y, L.tidy ? "Your week: 18 check-ins" : "WEEKLY DIGEST #10482", phone ? 19 : 24, INK, 700);
  y += L.tidy ? 30 : 22;
  b += t(cx + L.pad + 8, y, L.tidy ? "Three habits kept going. Water is at 12 days." : "Dear user, your weekly habit report is ready in the dashboard.", 14, MUTED);
  y += L.tidy ? 34 : 18;
  ITEMS.forEach((it) => {
    b += r(cx + L.pad + 8, y, 44, 44, it.swatch, L.radius * 0.5);
    b += t(cx + L.pad + 64, y + 18, it.name, 15, INK, 600);
    b += t(cx + L.pad + 64, y + 37, it.note, 13, MUTED);
    b += t(cx + cw - L.pad - 8 + (L.tidy ? 0 : 18), y + 18, it.time, 15, INK, 600, "end");
    y += 44 + L.gap + (L.tidy ? 10 : 2);
  });
  y += 8;
  b += r(cx + L.pad + 8, y, cw - L.pad * 2 - 16, 1, LINE);
  y += 30;
  b += t(cx + L.pad + 8, y, "Best day", 16, INK, 700) + t(cx + cw - L.pad - 8, y, "Tuesday", 16, INK, 700, "end");
  y += L.tidy ? 40 : 26;
  const bw = L.tidy ? 180 : cw - L.pad * 2 - 16;
  b += r(cx + L.pad + 8, y, bw, 44, L.tidy ? INK : "#2f6fde", L.radius * 0.7);
  b += t(cx + L.pad + 8 + bw / 2, y + 28, L.tidy ? "Open my week" : "CLICK HERE TO VIEW", 14, "#ffffff", 600, "middle");
  return svg(w, h, b);
}

function streakBadge(phone: boolean, L: Look): string {
  const w = phone ? 390 : 1280, h = phone ? 844 : 800;
  let b = r(0, 0, w, h, PAGE) + header(w, L, phone);
  const fx = phone ? L.pad : 360, fw = phone ? w - L.pad * 2 : 560;
  let y = (phone ? 52 : 64) + 36;
  b += t(fx + 4, y, "Drink water", phone ? 24 : 30, INK, 700);
  y += 22;
  if (L.tidy) {
    b += r(fx, y, fw, 70, "#e9f5f3", L.radius * 0.7, `stroke="#a8d4cd"`);
    b += r(fx, y, 4, 70, BRAND, 0);
    b += t(fx + 18, y + 28, "12 day streak", 15, "#124a46", 700);
    b += t(fx + 18, y + 50, phone ? "Counted in your local day." : "Counted in your local day, so travel does not break it.", 14, "#124a46");
    y += 90;
  } else {
    b += r(fx, y, fw, 40, "#d91c1c", 0);
    b += t(fx + 10, y + 26, "STREAK: 0 (TZ_RESET)!!", 14, "#ffffff", 700);
    y += 52;
  }
  const field = (label: string, val: string, half = 0) => {
    const fwid = half ? (fw - L.gap) / 2 : fw;
    const x = half === 2 ? fx + fwid + L.gap : fx;
    let s = t(x + 2, y, label, 13, MUTED, 500);
    s += r(x, y + 8, fwid, 42, CARD, L.radius * 0.6, `stroke="${label === "Time zone" && L.tidy ? BRAND : LINE}" stroke-width="${label === "Time zone" && L.tidy ? 2 : 1}"`);
    s += t(x + 14, y + 35, val, 15, INK);
    return s;
  };
  b += field("Goal", "8 glasses a day");
  y += 72 + L.gap;
  b += field("Time zone", phone ? "Lisbon" : "Lisbon (Europe/Lisbon), from your settings");
  y += 72 + L.gap;
  b += field("Reminder", "08:00", 1) + field("Rest day", "Sunday", 2);
  y += 72 + L.gap + 10;
  b += r(fx, y, fw, 48, INK, L.radius * 0.7);
  b += t(fx + fw / 2, y + 30, "Check in for today", 15, "#ffffff", 600, "middle");
  return svg(w, h, b);
}

// ---------------------------------------------------------------- review cards

const now = Date.now();
const opt = (id: string, label: string, images: string[], value: number | null = null) => ({ id, label, images, value });

function cards(): ReviewCard[] {
  return [
    {
      id: "C-101", kind: { type: "provisional", oid: "O4" }, priority: 0.92, created: now - 52 * 60e3,
      title: "The Today page has more breathing room",
      detail: "Habit rows and the week panel now share one spacing scale. The automatic check passed on phone, tablet and desktop.",
      options: [opt("after", "New spacing", [listDesktop(AFTER), listPhone(AFTER)]), opt("before", "Old spacing", [listDesktop(BEFORE), listPhone(BEFORE)])],
    },
    {
      id: "C-102", kind: { type: "taste_line", knob: "direction:q-density" }, priority: 0.81, created: now - 40 * 60e3,
      title: "Which Today page feels more like Tideline?",
      detail: "Three directions for how much fits on one screen. Pick one, and say why if you like: your reason becomes a style principle.",
      options: [opt("airy", "Airy", []), opt("balanced", "Balanced", []), opt("compact", "Compact", [])],
    },
    {
      id: "C-103", kind: { type: "provisional", oid: "O7" }, priority: 0.74, created: now - 35 * 60e3,
      title: "A clearer streak badge on the habit page",
      detail: "The badge shows the count in words and says the streak is counted in your local day. Old badge on the right.",
      options: [opt("after", "New badge", [streakBadge(false, AFTER), streakBadge(true, AFTER)]), opt("before", "Old badge", [streakBadge(false, BEFORE), streakBadge(true, BEFORE)])],
    },
    {
      id: "C-104", kind: { type: "copy_pick", key: "habits.empty.body" }, priority: 0.62, created: now - 30 * 60e3,
      title: "What should the empty Today page say?",
      detail: "Shown to a new user before they add their first habit.",
      options: [
        opt("v1", "No habits yet. Add one small thing you want to do every day.", []),
        opt("v2", "You have no habits. Add habits to get started.", []),
        opt("v3", "Oops! Nothing to track yet!", []),
      ],
    },
    {
      id: "C-105", kind: { type: "question", oid: "O5" }, priority: 0.55, created: now - 26 * 60e3,
      title: "How should the app show reminder times?",
      detail: "The weekly summary check needs one format for every reminder time in the app.",
      options: [opt("clock24", "08:00", []), opt("clock12", "8:00 am", []), opt("words", "In the morning", [])],
    },
    {
      id: "C-106", kind: { type: "provisional", oid: "O9" }, priority: 0.48, created: now - 18 * 60e3,
      title: "A calmer weekly summary email",
      detail: "The email leads with the week's check-ins and has one button. The automatic check passed in light and dark mail apps.",
      options: [opt("after", "New email", [weeklyEmail(false, AFTER), weeklyEmail(true, AFTER)]), opt("before", "Old email", [weeklyEmail(false, BEFORE), weeklyEmail(true, BEFORE)])],
    },
    {
      id: "C-107", kind: { type: "question", oid: null }, priority: 0.31, created: now - 9 * 60e3,
      title: "Should a missed day show a nudge the next morning?",
      detail: "The AI judges split. One says it helps people come back, the other that it feels like nagging. Your call.",
      options: [opt("yes", "A gentle nudge", []), opt("no", "Nothing, just the streak", [])],
    },
  ];
}

let queue: ReviewCard[] = cards();
const inboxListeners = new Set<() => void>();

/** The Inbox cards, which are also the live demo job's cards (kernel.ts), so every Needs you count agrees. */
export function inboxCards(): ReviewCard[] {
  return scenario === "empty" ? [] : queue;
}

/** Called after a decision leaves the queue. */
export function onInboxChange(fn: () => void): () => void {
  inboxListeners.add(fn);
  return () => inboxListeners.delete(fn);
}

const notes: Record<string, { prefer: number; of: number; models: string[]; others: string[]; quote: string; votes: { model: string; vote: string; reason: string }[] }> = {
  "C-101": {
    prefer: 2, of: 3, models: ["Claude Opus", "GPT-5 Codex"], others: ["Claude Sonnet"], quote: "Tighter rhythm, the week panel lines up with the list.",
    votes: [
      { model: "Claude Opus", vote: "new", reason: "Week panel aligns with the list top; spacing scale is consistent." },
      { model: "GPT-5 Codex", vote: "new", reason: "Row padding reads calmer at 390 px; no overflow." },
      { model: "Claude Sonnet", vote: "old", reason: "Old version shows one more habit above the fold on desktop." },
    ],
  },
  "C-103": {
    prefer: 3, of: 3, models: ["Claude Opus", "GPT-5 Codex", "Claude Sonnet"], others: [], quote: "Says the count in words and why it is safe.",
    votes: [
      { model: "Claude Opus", vote: "new", reason: "Plain words, the time zone field is marked." },
      { model: "GPT-5 Codex", vote: "new", reason: "No internal code shown to the user." },
      { model: "Claude Sonnet", vote: "new", reason: "Calmer color, the count still stands out." },
    ],
  },
  "C-106": {
    prefer: 1, of: 2, models: ["GPT-5 Codex"], others: ["Claude Opus"], quote: "Cleaner, but the best day is now harder to find.",
    votes: [
      { model: "GPT-5 Codex", vote: "new", reason: "One button, clearer summary." },
      { model: "Claude Opus", vote: "old", reason: "Best day moved below the fold in narrow mail apps." },
    ],
  },
};

/** A small unified diff: each pair is [old line, new line]; equal pairs are context, "" means no line. */
function DIFF(path: string, lines: [string, string][]): string {
  const body: string[] = [];
  let a = 0, b = 0;
  for (const [o, n] of lines) {
    if (o === n) { body.push(` ${o}`); a++; b++; continue; }
    if (o) { body.push(`-${o}`); a++; }
    if (n) { body.push(`+${n}`); b++; }
  }
  return [`diff --git a/${path} b/${path}`, `--- a/${path}`, `+++ b/${path}`, `@@ -1,${a} +1,${b} @@`, ...body, ""].join("\n");
}

const digest = () => ({
  landed: [
    {
      id: "L1", title: "A check-in counts for the user's local day", files: ["src/streaks/localDay.ts", "tests/streaks/local-day.test.ts"], added: 38, removed: 6, checks: 4, asked: false,
      diff: DIFF("src/streaks/localDay.ts", [["export function localDay(at: Date, zone: string): string {", "export function localDay(at: Date, zone: string): string {"], ["  return at.toISOString().slice(0, 10);", ""], ["", "  const parts = new Intl.DateTimeFormat(\"en-CA\", { timeZone: zone }).format(at);"], ["", "  return parts; // YYYY-MM-DD in the user's own day"], ["}", "}"]]),
    },
    {
      id: "L2", title: "A streak survives a change of time zone", files: ["src/streaks/timezone.ts"], added: 12, removed: 9, checks: 3, asked: false,
      diff: DIFF("src/streaks/timezone.ts", [["const day = localDay(c.at, user.zone);", "const day = localDay(c.at, c.zone ?? user.zone);"], ["", "// A check-in keeps the zone it was made in."]]),
    },
    {
      id: "L3", title: "The Today page has more breathing room", files: ["web/pages/today.tsx", "web/styles.css"], added: 24, removed: 31, checks: 3, asked: true,
      diff: DIFF("web/styles.css", [["  --space-row: 6px;", "  --space-row: 12px;"], ["  --radius-card: 0;", "  --radius-card: 10px;"]]),
    },
    {
      id: "L4", title: "A clearer streak badge on the habit page", files: ["web/components/StreakBadge.tsx"], added: 38, removed: 12, checks: 4, asked: true,
      diff: DIFF("web/components/StreakBadge.tsx", [["<p className=\"err\">STREAK: {count} ({code})!!</p>", "<p className=\"badge\">{count} day streak</p>"], ["", "<p>Counted in your local day.</p>"]]),
    },
  ],
  files: 6, added: 112, removed: 58, checksPassed: 14, checksRun: 15,
  usage: { share: 0.18, source: "observed", provider: "claude" },
  needsYou: 0,
});


// ---------------------------------------------------------------- copy

const hit = (text: string, frag: string, rule: string, label: string) => {
  const start = text.indexOf(frag);
  return { start, end: start + frag.length, rule, label };
};
const variant = (id: string, text: string, attrs: string[], lints: [string, string, string][] = []) => ({
  id, text, attrs, lint: lints.map(([f, rule, label]) => hit(text, f, rule, label)),
});

const copyQuestions = () => [
  {
    key: "habits.empty.body", context: "empty" as const, where: "Today page, under the empty heading", around: "You have no habits yet",
    picked: null as string | null,
    variants: [
      variant("v1", "No habits yet. Add one small thing you want to do every day.", ["short", "grade 4", "you", "plain"]),
      variant("v2", "You have no habits. Add habits to get started.", ["short", "grade 5", "you", "repeats heading"], [["You have no habits.", "echo", "Repeats the heading"]]),
      variant("v3", "Oops! Nothing to track yet!", ["short", "grade 3", "cute"], [["Oops!", "exclaim", "Exclamation"], ["Nothing to track yet!", "cute", "Cute phrasing"]]),
      variant("v4", "It seems that no habit entries have been configured for this account yet.", ["long", "grade 9", "hedged"], [["It seems that", "hedge", "Hedging"], ["habit entries have been configured", "wordy", "Wordy"]]),
    ],
  },
  {
    key: "habits.checkin.button", context: "button" as const, where: "Habit page, the main button under the streak", picked: null as string | null,
    variants: [
      variant("v1", "Check in for today", ["4 words", "verb first", "says the result"]),
      variant("v2", "Check in", ["2 words", "verb first"]),
      variant("v3", "Submit", ["1 word", "vague"], [["Submit", "vague", "Says nothing about checking in"]]),
      variant("v4", "Proceed to mark this habit as done now", ["8 words", "verb first"], [["Proceed to", "filler", "Filler words"], ["now", "filler", "Filler word"]]),
    ],
  },
  {
    key: "streaks.reset.title", context: "error" as const, where: "Habit page, the note when a streak ends",
    around: "Start again today: one check-in starts a new streak.", picked: null as string | null,
    variants: [
      variant("v1", "Your streak ended after a missed day", ["7 words", "plain", "says why"]),
      variant("v2", "Streak reset", ["2 words", "plain"]),
      variant("v3", "Error: STREAK_TZ_RESET", ["code", "jargon"], [["STREAK_TZ_RESET", "jargon", "Internal code"]]),
      variant("v4", "Unfortunately, something happened to your streak!", ["6 words", "hedged"], [["Unfortunately,", "hedge", "Hedging"], ["something happened", "vague", "Vague"], ["!", "exclaim", "Exclamation"]]),
    ],
  },
];

let copy = copyQuestions();

const voice = {
  samples: [
    { text: "Time for a glass of water. One tap checks it in.", source: "Reminder, written by you" },
    { text: "Twelve days in a row. Tomorrow counts in your own time zone, wherever you are.", source: "Streak note on the habit page" },
    { text: "Your streak ended after a missed day. One check-in starts a new one.", source: "Streak reset note" },
  ],
  bands: [
    { id: "words", label: "Words per sentence", unit: "", min: 0, max: 20, lo: 5, hi: 11 },
    { id: "grade", label: "Reading grade", unit: "", min: 1, max: 12, lo: 3, hi: 6 },
    { id: "exclaim", label: "Exclamation marks", unit: "per 100 words", min: 0, max: 6, lo: 0, hi: 0.5 },
    { id: "hedges", label: "Hedging words", unit: "per 100 words", min: 0, max: 10, lo: 0, hi: 1 },
  ],
  learned: [
    { text: "Say what happened, then what to do.", support: 9 },
    { text: "Lead buttons with a verb and name the result.", support: 6 },
    { text: "No exclamation marks and no guilt about missed days.", support: 7 },
    { text: "Encourage, never nag.", support: 5 },
  ],
  measures: {
    "habits.empty.body": { v1: { words: 12, grade: 3.8, exclaim: 0, hedges: 0 }, v2: { words: 5, grade: 4.6, exclaim: 0, hedges: 0 }, v3: { words: 5, grade: 4.2, exclaim: 2, hedges: 1.4 }, v4: { words: 12, grade: 8.1, exclaim: 0, hedges: 7.1 } },
    "habits.checkin.button": { v1: { words: 4, grade: 2, exclaim: 0, hedges: 0 }, v2: { words: 2, grade: 3.5, exclaim: 0, hedges: 0 }, v3: { words: 1, grade: 4, exclaim: 0, hedges: 0 }, v4: { words: 8, grade: 7, exclaim: 0, hedges: 0 } },
    "streaks.reset.title": { v1: { words: 7, grade: 3.5, exclaim: 0, hedges: 0 }, v2: { words: 2, grade: 6, exclaim: 0, hedges: 0 }, v3: { words: 2, grade: 11, exclaim: 0, hedges: 0 }, v4: { words: 6, grade: 9, exclaim: 1, hedges: 4.3 } },
  } as Record<string, Record<string, Record<string, number>>>,
};

// ---------------------------------------------------------------- handlers

function register() {
  registerMock("review_queue", async () => {
    if (scenario === "error") fail();
    await wait(60);
    if (scenario === "empty") return { cards: [], since: null, notes: {} };
    return {
      cards: queue,
      since: { away_s: Math.max(0, Math.round((Date.now() - demoNight().end) / 1000)), retired: 4, parked: 1, questions: queue.length, quota_used: 0.18, provider: "claude" },
      notes,
      digest: digest(),
    };
  });
  registerMock("review_resolve", async (args) => {
    if (scenario === "error") fail();
    const id = String(args.card);
    const v = args.verdict as CardVerdict;
    await wait(220 + (id.charCodeAt(id.length - 1) % 3) * 90);
    if (!v || !queue.some((c) => c.id === id)) throw new Error(`Card ${id} is no longer in the queue.`);
    queue = queue.filter((c) => c.id !== id);
    inboxListeners.forEach((fn) => fn());
  });
  registerMock("taste_knobs", async () => {
    if (scenario === "error") fail();
    await wait(40);
    return scenario === "empty" ? [] : knobs;
  });
  registerMock("taste_set_knob", async (args) => {
    if (scenario === "error") fail();
    const k = args.knob as Knob;
    knobs = knobs.map((x) => (x.id === k.id ? k : x));
  });
  registerMock("taste_copy", async () => {
    if (scenario === "error") fail();
    await wait(40);
    return scenario === "empty" ? { questions: [], voice: null } : { questions: copy, voice };
  });
  registerMock("taste_pick_copy", async (args) => {
    if (scenario === "error") fail();
    copy = copy.map((q) => (q.key === args.key ? { ...q, picked: String(args.variant) } : q));
  });
}

// ---------------------------------------------------------------- style

const SERIF = `Georgia, "Times New Roman", serif`;
const SANS = `"Instrument Sans Variable", system-ui, sans-serif`;
const SYS = `"Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif`;

const dir = (id: string, name: string, summary: string, traits: string[], principle: string, vars: Record<string, string>): Direction =>
  ({ id, name, summary, traits, principle, vars });

const QUESTIONS: Question[] = [
  {
    id: "q-type", dimension: "typography", screen: "Today page",
    directions: [
      dir("editorial", "Editorial", "Serif headings, bookish rhythm, quiet color.", ["serif", "generous", "quiet"], "Serif headings and a bookish rhythm.",
        { "--font-family": SERIF, "--weight-heading": "600", "--tracking-heading": "-0.01em", "--radius-base": "2px", "--space-unit": "5px", "--type-ratio": "1.3", "--accent-l": "0.45", "--accent-c": "0.07", "--accent-h": "60" }),
      dir("technical", "Technical", "Tight system type, clear numbers, square edges.", ["system font", "tight", "precise"], "Tight, precise type with clear numbers.",
        { "--font-family": SYS, "--weight-heading": "650", "--tracking-heading": "-0.02em", "--radius-base": "3px", "--radius-control": "0", "--space-unit": "3px", "--type-ratio": "1.125", "--accent-l": "0.5", "--accent-c": "0.13", "--accent-h": "250" }),
      dir("friendly", "Friendly", "Round shapes, warm color, heavier headings.", ["round", "warm", "heavy headings"], "Round, warm and friendly type.",
        { "--font-family": SANS, "--weight-heading": "760", "--tracking-heading": "-0.02em", "--radius-base": "16px", "--radius-control": "1", "--space-unit": "5px", "--type-ratio": "1.25", "--accent-l": "0.66", "--accent-c": "0.16", "--accent-h": "45", "--elevation": "2" }),
    ],
  },
  {
    id: "q-color", dimension: "color", screen: "Today page",
    directions: [
      dir("brass", "Quiet brass", "Warm neutrals, one muted accent.", ["muted", "warm"], "Quiet, warm accents; color only for the main action.", { "--accent-l": "0.5", "--accent-c": "0.1", "--accent-h": "80", "--neutral-chroma": "0.012" }),
      dir("green", "Deep green", "Cool, calm, trustworthy.", ["cool", "calm"], "Deep, calm greens.", { "--accent-l": "0.45", "--accent-c": "0.09", "--accent-h": "155" }),
      dir("coral", "Bright coral", "Loud and energetic.", ["loud", "energetic"], "Bright, energetic color.", { "--accent-l": "0.66", "--accent-c": "0.19", "--accent-h": "30" }),
    ],
  },
  {
    id: "q-density", dimension: "layout", screen: "Today page",
    directions: [
      dir("airy", "Airy", "Lots of space, fewer things per screen.", ["spacious", "slow"], "Prefer generous whitespace over dividers.", { "--space-unit": "7px", "--space-ratio": "1.6", "--control-height": "46px", "--border-width": "0px", "--elevation": "1" }),
      dir("balanced", "Balanced", "Comfortable spacing, clear groups.", ["comfortable"], "Comfortable spacing with clear groups.", { "--space-unit": "4.5px", "--space-ratio": "1.5", "--control-height": "40px" }),
      dir("compact", "Compact", "More on one screen, tighter rows.", ["dense", "fast"], "Fit more on one screen; tight rows.", { "--space-unit": "2.5px", "--space-ratio": "1.35", "--control-height": "32px", "--font-size-base": "14px" }),
    ],
  },
  {
    id: "q-personality", dimension: "personality", screen: "Today page",
    directions: [
      dir("soft", "Soft", "Rounded, raised, gentle.", ["rounded", "raised"], "Soft, rounded controls that feel gentle.", { "--radius-base": "14px", "--radius-control": "0.8", "--elevation": "2", "--border-width": "0px" }),
      dir("crisp", "Crisp", "Thin borders, small radius, flat.", ["flat", "bordered"], "Crisp, flat controls with thin borders.", { "--radius-base": "4px", "--radius-control": "0.1", "--elevation": "0", "--border-width": "1px" }),
      dir("bold", "Bold", "Square, heavy, high contrast.", ["square", "heavy"], "Bold, square controls with heavy type.", { "--radius-base": "0px", "--radius-control": "0", "--border-width": "2px", "--weight-heading": "800", "--accent-l": "0.3", "--accent-c": "0.05" }),
    ],
  },
];

function refTile(title: string, bg: string, ink: string, accent: string, round: number, busy: boolean): string {
  let b = r(0, 0, 320, 200, bg) + r(0, 0, 320, 26, busy ? accent : bg) + t(14, 18, title, 11, busy ? "#ffffff" : ink, 700);
  b += r(14, 42, 150, 14, ink, 2, `opacity="0.85"`) + r(14, 64, 210, 7, ink, 2, `opacity="0.35"`) + r(14, 76, 180, 7, ink, 2, `opacity="0.35"`);
  b += r(14, 100, 140, 80, busy ? "#f6d84a" : "#e9e3d8", round) + r(166, 100, 140, 80, busy ? "#ff5aa0" : "#dfe7dc", round);
  b += r(14, 186, 80, 0, ink);
  if (busy) b += t(240, 60, "3 ALERTS!!", 18, "#d81b1b", 800, "middle") + r(196, 70, 110, 22, accent, 11) + t(251, 85, "ACT NOW", 10, "#ffffff", 700, "middle");
  else b += r(196, 64, 110, 24, accent, round / 2) + t(251, 80, "Check in", 10, "#ffffff", 600, "middle");
  return svg(320, 200, b);
}

const P = (id: string, dimension: Principle["dimension"], text: string, answers: number, stated: boolean, evidence: string[]): Principle =>
  ({ id, dimension, text, answers, stated, evidence });

const doc = (o: Partial<StyleDoc>): StyleDoc => ({ vibe: { text: "", chips: [] }, references: [], principles: [], asked: [], stopped: [], ...o });

const REFS: Reference[] = [
  { id: "r1", kind: "image", src: refTile("A quiet journaling app", "#f4f8f7", "#1c2a28", "#1f6f6a", 6, false), title: "A journaling app, today's entry", verdict: "like", note: "Calm, lots of air, today's one thing is easy to find." },
  { id: "r2", kind: "image", src: refTile("ALERT CENTER", "#ffffff", "#111111", "#7a2cff", 12, true), title: "A busy alert dashboard", verdict: "not", note: "Red badges everywhere, purple gradients. Never this." },
  { id: "r3", kind: "url", src: "https://example.com/journal/gentle-habit-apps", title: "example.com/journal/gentle-habit-apps", verdict: "like", note: "Progress reads like a diary: one column, clear words, no guilt." },
];

export function styleSeed(): StyleState {
  return {
    inheritPersonal: true,
    questions: QUESTIONS,
    personal: doc({
      vibe: { text: "Quiet, precise tools that respect people's time.", chips: ["calm", "minimal"] },
      principles: [
        P("u1", "color", "Never use purple gradients.", 0, true, ["You wrote this"]),
        P("u2", "accessibility", "Text contrast at least 4.5 to 1, everywhere.", 0, true, ["You wrote this"]),
        P("u3", "voice", "No emoji in the interface.", 0, true, ["You wrote this"]),
      ],
    }),
    project: doc({
      vibe: { text: "Calm and encouraging, like a good morning routine. Soft colors, clear progress, nothing shouty.", chips: ["calm", "clear", "warm"] },
      references: REFS,
      principles: [
        P("p1", "layout", "Prefer generous whitespace over dividers.", 4, false, [
          "On the Today page you picked Airy over Balanced and Compact",
          "On the habits page you picked Airy over Compact",
          "You accepted the new weekly summary spacing",
          "You rejected the dense history table, because \"too cramped\"",
        ]),
        P("p2", "voice", "Buttons say what they do: Check in for today, not Submit.", 0, true, ["You wrote this"]),
        P("p3", "hierarchy", "One primary action per screen.", 2, false, ["You picked the habit page with one button over two", "You rejected a page with two filled buttons"]),
        P("p4", "color", "Status is a word plus a color, never color alone.", 1, false, ["You liked the journaling app reference"]),
        P("p5", "structure", "Show the streak and the next reminder on every habit row.", 3, false, ["Three picks on Today layouts put the streak first"]),
        P("p6", "voice", "A missed day is never a scolding: plain words, no red.", 0, true, ["You wrote this"]),
      ],
      asked: [],
      stopped: [],
    }),
    parts: [
      { id: "today", label: "Today page", doc: doc({ principles: [P("c1", "layout", "One habit per row on desktop.", 1, false, ["You accepted the habit rows on desktop"])] }) },
      { id: "badge", label: "Streak badge", doc: doc({ principles: [P("k1", "voice", "The badge says the count in words: 12 days.", 0, true, ["You wrote this"])] }) },
      { id: "email", label: "Weekly email", doc: doc({}) },
      { id: "buttons", label: "Buttons", doc: doc({}) },
    ],
  };
}

let style = styleSeed();

function registerStyle() {
  registerMock("style_get", async () => {
    if (scenario === "error") fail();
    await wait(50);
    return scenario === "empty" ? null : style;
  });
  registerMock("style_set", async (args) => {
    if (scenario === "error") fail();
    style = args.doc as typeof style;
  });
  // The demo renders the brief with the same rules as the backend (memory/style.rs render_brief).
  registerMock("style_brief", async (args) => {
    if (scenario === "error") fail();
    const b = scenario === "empty" ? { text: "", principles: 0, guessesLeftOut: 0 } : briefOf(style, !!args.includeGuesses);
    return { text: b.text, chars: [...b.text].length, max_chars: BRIEF_MAX, principles: b.principles, guesses_left_out: b.guessesLeftOut };
  });
}

queueMicrotask(() => {
  register();
  registerStyle();
});
