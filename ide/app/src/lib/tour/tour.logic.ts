// The first run tour: the step list, which element a step points at, where its card goes, and when the tour
// starts by itself. Pure functions only (erasable TypeScript) so `node --test` runs them.

export interface TourStep {
  id: string;
  title: string;
  /** At most 25 words. */
  body: string;
  /** Test ids to point at, best first. The first one on screen wins. Empty: a centered card. */
  anchors: string[];
  /** Point at the box around every anchor on screen (a group, like three rail icons) instead of the first. */
  union?: boolean;
  /** The view to open so the anchor can exist. */
  view?: string;
  /** Said under the body in a quieter line, for an honest caveat. */
  note?: string;
  /** Draw the five stage job diagram (JOB_STAGES) in the card. */
  jobDiagram?: boolean;
}

export interface JobStage {
  /** Short bold lead, two or three words. */
  lead: string;
  text: string;
  /** The stage where a task is kept or undone draws both outcomes. */
  fork?: boolean;
}

/** What a job is, in five stages. The tour's "What is a job?" step and the chat's job card both draw these. */
export const JOB_STAGES: readonly JobStage[] = [
  { lead: "You describe the goal.", text: "Longhaul writes a plan of small tasks." },
  { lead: "Each task gets a check:", text: "a test that fails now and must pass." },
  { lead: "You press Test the checks,", text: "then Approve and start." },
  { lead: "It works on its own branch", text: "while you are away. A task is kept only if its check passes, otherwise it is undone.", fork: true },
  { lead: "In the morning", text: "you read what was kept and thrown away, and press Prove it on anything." },
];

export const JOB_NOTE = "Checked jobs are new and still being proven.";

export const TOUR_STEPS: readonly TourStep[] = [
  {
    id: "welcome",
    title: "Welcome to Longhaul",
    body: "Longhaul works on big jobs while you are away, and only keeps work that passed a check.",
    anchors: [],
  },
  {
    id: "project",
    title: "Add a project",
    body: "Pick a folder on your computer. Every chat and job stays with its project.",
    anchors: ["project-add", "project-switcher"],
    view: "chat",
  },
  {
    id: "chat",
    title: "Start a chat",
    body: "Long-horizon is on by default: Longhaul plans first and works on Auto. Switch it off for a plain chat.",
    anchors: ["lh-toggle", "composer"],
    view: "chat",
  },
  {
    id: "job",
    title: "What is a job?",
    body: "Big work Longhaul does on its own, task by task. It keeps only work that passed its check.",
    note: JOB_NOTE,
    anchors: [],
    jobDiagram: true,
  },
  {
    id: "plan",
    title: "The plan and its checks",
    body: "A job starts with a plan card in the chat. Test the checks, then Approve and start.",
    anchors: ["plan-card"],
    view: "chat",
  },
  {
    id: "panel",
    title: "The right panel",
    body: "Job, Changes, Explorer, Terminal, Preview and Team open in a panel beside the chat. Ctrl+Alt+B shows or hides it.",
    anchors: ["right-panel", "right-panel-toggle"],
    view: "chat",
  },
  {
    id: "rail",
    title: "Memory, Style and Library",
    body: "What Longhaul remembers, how your code should look, and the skills it can use. Memory appears once it holds something.",
    anchors: ["rail-memory", "rail-taste", "rail-library"],
    union: true,
  },
  {
    id: "settings",
    title: "Settings",
    body: "Add accounts, turn on voice and choose a slim startup. You can take this tour again from the sidebar.",
    anchors: ["rail-settings"],
  },
];

export function wordCount(s: string): number {
  return s.trim().split(/\s+/).filter(Boolean).length;
}

export interface Rect {
  top: number;
  left: number;
  width: number;
  height: number;
}
export interface Viewport {
  width: number;
  height: number;
}

/** A rect counts as on screen when it has a size and at least 8 px of it is inside the window. */
export function onScreen(r: Rect | null | undefined, vp: Viewport): r is Rect {
  if (!r || r.width < 2 || r.height < 2) return false;
  const w = Math.min(r.left + r.width, vp.width) - Math.max(r.left, 0);
  const h = Math.min(r.top + r.height, vp.height) - Math.max(r.top, 0);
  return w >= 8 && h >= 8;
}

export type Target = { kind: "anchor"; testid: string; rect: Rect } | { kind: "center" };

/** Where a step points: the first anchor on screen (or the box around all of them for a group), else the
 *  middle of the window with no spotlight. `rects` maps a test id to its measured box, null when missing. */
export function pickTarget(step: TourStep, rects: Record<string, Rect | null | undefined>, vp: Viewport): Target {
  const shown = step.anchors.filter((id) => onScreen(rects[id], vp));
  if (!shown.length) return { kind: "center" };
  if (!step.union) return { kind: "anchor", testid: shown[0], rect: rects[shown[0]] as Rect };
  const rs = shown.map((id) => rects[id] as Rect);
  const top = Math.min(...rs.map((r) => r.top));
  const left = Math.min(...rs.map((r) => r.left));
  const bottom = Math.max(...rs.map((r) => r.top + r.height));
  const right = Math.max(...rs.map((r) => r.left + r.width));
  return { kind: "anchor", testid: shown[0], rect: { top, left, width: right - left, height: bottom - top } };
}

/** The spotlight hole: the anchor with some room around it, kept inside the window. */
export function hole(r: Rect, vp: Viewport, pad = 6): Rect {
  const left = Math.max(2, r.left - pad);
  const top = Math.max(2, r.top - pad);
  const right = Math.min(vp.width - 2, r.left + r.width + pad);
  const bottom = Math.min(vp.height - 2, r.top + r.height + pad);
  return { top, left, width: Math.max(0, right - left), height: Math.max(0, bottom - top) };
}

export type Side = "right" | "bottom" | "left" | "top" | "center";
export interface Placement {
  top: number;
  left: number;
  side: Side;
}

/** Where the card goes next to a hole: the first side with room (right, bottom, left, top), clamped inside
 *  the window with a margin. A hole so big that no side fits (a whole panel) puts the card over its middle. */
export function placeCard(h: Rect | null, card: { width: number; height: number }, vp: Viewport, gap = 12, margin = 12): Placement {
  const clampX = (x: number) => Math.round(Math.min(Math.max(margin, x), Math.max(margin, vp.width - card.width - margin)));
  const clampY = (y: number) => Math.round(Math.min(Math.max(margin, y), Math.max(margin, vp.height - card.height - margin)));
  if (!h) return { top: clampY((vp.height - card.height) / 2), left: clampX((vp.width - card.width) / 2), side: "center" };
  const midY = h.top + h.height / 2 - card.height / 2;
  const midX = h.left + h.width / 2 - card.width / 2;
  if (h.left + h.width + gap + card.width + margin <= vp.width) return { top: clampY(midY), left: Math.round(h.left + h.width + gap), side: "right" };
  if (h.top + h.height + gap + card.height + margin <= vp.height) return { top: Math.round(h.top + h.height + gap), left: clampX(midX), side: "bottom" };
  if (h.left - gap - card.width >= margin) return { top: clampY(midY), left: Math.round(h.left - gap - card.width), side: "left" };
  if (h.top - gap - card.height >= margin) return { top: Math.round(h.top - gap - card.height), left: clampX(midX), side: "top" };
  return { top: clampY(midY), left: clampX(midX), side: "center" };
}

export interface StartInput {
  tourSeen: boolean;
  /** location.search */
  search: string;
  /** navigator.webdriver: automated test browsers never get the tour unless the URL asks for it. */
  webdriver: boolean;
}

/** Whether the tour opens by itself at launch. `?tour=on` forces it, `?tour=off` stops it. */
export function shouldAutoStart(i: StartInput): boolean {
  const q = new URLSearchParams(i.search).get("tour");
  if (q === "off") return false;
  if (q === "on") return true;
  if (i.webdriver) return false;
  return !i.tourSeen;
}

/** The step to open at: a saved step from Later when it is still valid, else the first. */
export function resumeStep(saved: number | null | undefined, count = TOUR_STEPS.length): number {
  return typeof saved === "number" && Number.isInteger(saved) && saved >= 0 && saved < count ? saved : 0;
}

export interface TourMemory {
  tourSeen: boolean;
  /** The step to come back to next launch; null when there is nothing to resume. */
  tourStep: number | null;
}

/** What is remembered when the tour closes. Skip and Done: never again by itself. Later: come back here. */
export function afterClose(how: "skip" | "done" | "later", step: number): TourMemory {
  if (how === "later") return { tourSeen: false, tourStep: step };
  return { tourSeen: true, tourStep: null };
}
