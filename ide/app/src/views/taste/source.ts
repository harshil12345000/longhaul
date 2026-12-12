// Where the review queue and the Taste Lab get their data. In the desktop app it is the kernel: cards and knobs
// come from the active run's view, verdicts and knob changes go out as kernel commands. In a plain browser the
// mock in lib/ipc/mock/taste.ts answers the `review_*` and `taste_*` commands with a believable run of the made up Tideline habit app.
// Copy variants, lint hits and the voice profile have no kernel API yet; the desktop app shows them empty.
import { call, isTauri } from "../../lib/ipc/index";
import { browser, kernel, style } from "../../lib/ipc/api";
import { app } from "../../lib/state/app.svelte";
import type { CardVerdict, Knob, ReviewCard, StyleBrief, StyleState as GenStyleState } from "../../lib/ipc/gen";
import { digestFromRecords, sinceFromRecords, type Digest, type Since } from "../review/review.logic";
import type { LintHit } from "./taste.logic";
import type { StyleState } from "./style.logic";

export interface JudgeNote {
  /** How many AI reviewers preferred the new version, out of how many. */
  prefer: number;
  of: number;
  /** Models that preferred it, and the others. */
  models: string[];
  others: string[];
  quote: string;
  /** Raw per reviewer detail, shown only with "Show advanced detail". */
  votes: { model: string; vote: string; reason: string }[];
}

export interface ReviewQueue {
  cards: ReviewCard[];
  since: Since | null;
  /** Judge panel notes per card id, when the panel looked at it. */
  notes: Record<string, JudgeNote>;
  /** The morning digest of the last job; computed from records when the backend does not send one. */
  digest?: Digest | null;
}

export type CopyContext = "button" | "heading" | "error" | "empty" | "toast";

export interface CopyVariant {
  id: string;
  text: string;
  /** Plain attribute words, for example "short", "grade 5", "you". */
  attrs: string[];
  lint: LintHit[];
}

export interface CopyQuestion {
  key: string;
  context: CopyContext;
  /** Where the string lives, for example "Cart page, below the empty cart heading". */
  where: string;
  /** Supporting text shown around the string in context. */
  around?: string;
  variants: CopyVariant[];
  picked: string | null;
}

export interface VoiceBand {
  id: string;
  label: string;
  unit: string;
  min: number;
  max: number;
  lo: number;
  hi: number;
}

export interface VoiceProfile {
  samples: { text: string; source: string }[];
  bands: VoiceBand[];
  learned: { text: string; support: number }[];
  /** Stylometric values: string key, then variant id, then band id. */
  measures: Record<string, Record<string, Record<string, number>>>;
}

export interface CopyState {
  questions: CopyQuestion[];
  voice: VoiceProfile | null;
}

function run(): string | null {
  return app.activeRun;
}

export const reviewSource = {
  async queue(lastSeen: number): Promise<ReviewQueue> {
    if (!isTauri) return call<ReviewQueue>("review_queue", { lastSeen });
    const r = run();
    if (!r) return { cards: [], since: null, notes: {} };
    const v = await kernel.view(r);
    const needsYou = v.cards.filter((c) => c.kind.type !== "provisional").length;
    return {
      cards: v.cards,
      since: lastSeen ? sinceFromRecords(app.records, lastSeen, Date.now()) : null,
      notes: {},
      digest: digestFromRecords(app.records, lastSeen, needsYou),
    };
  },
  async resolve(card: string, verdict: CardVerdict): Promise<void> {
    if (!isTauri) return call<void>("review_resolve", { card, verdict });
    const r = run();
    if (!r) throw new Error("No run is open.");
    return kernel.command({ type: "resolve_card", run: r, card, verdict });
  },
  /** An image reference on a card: a data or http URL is used as is; a blob hash has no browser URL yet. */
  imageUrl(ref: string): string | null {
    return /^(data:|https?:|blob:|asset:)/.test(ref) ? ref : null;
  },
};

export const tasteSource = {
  async knobs(): Promise<Knob[]> {
    if (!isTauri) return call<Knob[]>("taste_knobs");
    const r = run();
    if (!r) return [];
    return (await kernel.view(r)).knobs;
  },
  async setKnob(knob: Knob): Promise<void> {
    if (!isTauri) return call<void>("taste_set_knob", { knob });
    const r = run();
    if (!r) throw new Error("No run is open.");
    return kernel.command({ type: "set_knob", run: r, knob });
  },
  async copy(): Promise<CopyState> {
    if (!isTauri) return call<CopyState>("taste_copy");
    const r = run();
    if (!r) return { questions: [], voice: null };
    const v = await kernel.view(r);
    const questions: CopyQuestion[] = v.cards
      .filter((c) => c.kind.type === "copy_pick")
      .map((c) => ({
        key: c.kind.type === "copy_pick" ? c.kind.key : c.id,
        context: "button",
        where: c.title,
        variants: c.options.map((o) => ({ id: o.id, text: o.label, attrs: [], lint: [] })),
        picked: null,
      }));
    return { questions, voice: null };
  },
  async pickCopy(key: string, variant: string): Promise<void> {
    if (!isTauri) return call<void>("taste_pick_copy", { key, variant });
    const r = run();
    if (!r) throw new Error("No run is open.");
    const v = await kernel.view(r);
    const card = v.cards.find((c) => c.kind.type === "copy_pick" && c.kind.key === key);
    if (card) await kernel.command({ type: "resolve_card", run: r, card: card.id, verdict: { type: "pick", option: variant } });
  },
  /** Also restyle the project's page in the browser pane, when one is open (desktop only). */
  inject(css: string): void {
    if (!isTauri) return;
    const js = `(()=>{let s=document.getElementById("longhaul-taste");if(!s){s=document.createElement("style");s.id="longhaul-taste";document.head.appendChild(s)}s.textContent=${JSON.stringify(`:root{${css}}`)}})()`;
    browser.eval("browser-main", js).catch(() => {});
  },
};

const OLD_KEY = (cwd: string) => `longhaul.style.${cwd}`;

/** Earlier builds kept the style in this browser profile only. Moves it to the data folder once, when the stored
 *  style of the project is still empty; returns what was moved, or null. */
async function moveOldStyle(cwd: string, stored: StyleState): Promise<StyleState | null> {
  const empty = (d: StyleState["project"]) => !d.principles.length && !d.references.length && !d.vibe.text.trim() && !d.vibe.chips.length;
  try {
    const raw = localStorage.getItem(OLD_KEY(cwd));
    if (!raw) return null;
    if (!empty(stored.project)) {
      localStorage.removeItem(OLD_KEY(cwd));
      return null;
    }
    const old = JSON.parse(raw) as StyleState;
    const next: StyleState = { ...old, personal: empty(stored.personal) ? old.personal : stored.personal, questions: [] };
    await style.set(cwd, next as unknown as GenStyleState);
    localStorage.removeItem(OLD_KEY(cwd));
    return next;
  } catch {
    return null;
  }
}

/**
 * Style. The desktop app stores it per project folder in Longhaul's data folder
 * (`style_get` / `style_set`; personal defaults are shared by every project) and no directions are generated yet
 * (so nothing is asked). The browser mock serves the demo style with questions.
 */
export const styleSource = {
  async get(): Promise<StyleState | null> {
    if (!isTauri) return call<StyleState | null>("style_get", { project: app.cwd ?? "" });
    if (!app.cwd) return null;
    const s = (await style.get(app.cwd)) as unknown as StyleState;
    const moved = await moveOldStyle(app.cwd, s);
    return { ...(moved ?? s), questions: [] };
  },
  async put(state: StyleState): Promise<void> {
    if (!isTauri) return call<void>("style_set", { project: app.cwd ?? "", doc: state });
    if (!app.cwd) throw new Error("Open a project folder first.");
    return style.set(app.cwd, { ...state, questions: [] } as unknown as GenStyleState);
  },
  /** Exactly what a chat of this project gets. */
  async brief(includeGuesses = false): Promise<StyleBrief | null> {
    if (isTauri && !app.cwd) return null;
    return isTauri ? style.brief(app.cwd!, includeGuesses) : call<StyleBrief>("style_brief", { project: app.cwd ?? "", includeGuesses });
  },
};
