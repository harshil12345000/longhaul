// Pure rules for Style: scopes and inheritance, principles and how sure we are about
// them, learning from a picked direction, and which question to ask next. Erasable TypeScript only, tested by
// style.logic.test.ts with node --experimental-strip-types.

export type DimensionId =
  | "voice" | "layout" | "hierarchy" | "color" | "typography" | "imagery" | "motion" | "personality" | "structure" | "accessibility";

export const DIMENSIONS: { id: DimensionId; label: string; hint: string }[] = [
  { id: "voice", label: "Voice and wording", hint: "How buttons, errors and empty states talk" },
  { id: "layout", label: "Layout and density", hint: "How much air, how much on one screen" },
  { id: "hierarchy", label: "Visual hierarchy", hint: "What the eye sees first" },
  { id: "color", label: "Color mood", hint: "Quiet or loud, warm or cool" },
  { id: "typography", label: "Typography mood", hint: "Editorial, technical, friendly" },
  { id: "imagery", label: "Imagery", hint: "Photos, illustration, icons" },
  { id: "motion", label: "Motion feel", hint: "Still, snappy or playful" },
  { id: "personality", label: "Component personality", hint: "Soft, crisp or bold controls" },
  { id: "structure", label: "Content structure", hint: "What comes first on a page" },
  { id: "accessibility", label: "Accessibility", hint: "How strict about contrast, size and focus" },
];

export const VIBE_CHIPS = ["calm", "editorial", "dense", "playful", "technical", "warm", "minimal", "bold", "friendly", "premium"];

export type Confidence = "guess" | "likely" | "sure";
export const CONFIDENCE_WORDS: Record<Confidence, string> = { guess: "Guess", likely: "Likely", sure: "Sure" };

export interface Principle {
  id: string;
  dimension: DimensionId;
  text: string;
  /** How many of your picks back it. */
  answers: number;
  /** You wrote or edited it yourself. */
  stated: boolean;
  evidence: string[];
  /** Set when this principle replaces an inherited one. */
  overrides?: string;
}

export interface Reference {
  id: string;
  kind: "image" | "url";
  src: string;
  title: string;
  verdict: "like" | "not";
  note: string;
}

export interface StyleDoc {
  vibe: { text: string; chips: string[] };
  references: Reference[];
  principles: Principle[];
  /** Question ids already answered or skipped: never asked twice. */
  asked: string[];
  /** Dimensions you said to stop asking about. */
  stopped: DimensionId[];
}

export interface Direction {
  id: string;
  name: string;
  summary: string;
  traits: string[];
  /** The principle a pick teaches when you do not say why. */
  principle: string;
  /** CSS variables that render this direction on a real screen. */
  vars: Record<string, string>;
}

export interface Question {
  id: string;
  dimension: DimensionId;
  /** The real screen it is drawn on, for example "Cart page". */
  screen: string;
  directions: Direction[];
}

export interface ScopeTarget { id: string; label: string; doc: StyleDoc }

export interface StyleState {
  project: StyleDoc;
  personal: StyleDoc;
  /** One component or page. */
  parts: ScopeTarget[];
  /** The project starts from your personal defaults (an explicit choice, off for new projects). */
  inheritPersonal: boolean;
  questions: Question[];
}

export type Scope = { kind: "project" } | { kind: "personal" } | { kind: "part"; id: string };

export function emptyDoc(): StyleDoc {
  return { vibe: { text: "", chips: [] }, references: [], principles: [], asked: [], stopped: [] };
}

/** Fewer than three answers is a guess; a principle you wrote yourself is sure. */
export function confidence(p: Pick<Principle, "answers" | "stated">): Confidence {
  if (p.stated) return "sure";
  if (p.answers < 3) return "guess";
  if (p.answers < 6) return "likely";
  return "sure";
}

const RANK: Record<Confidence, number> = { guess: 1, likely: 2, sure: 3 };

/** The best confidence among a dimension's principles, or null when nothing is known. */
export function dimensionConfidence(ps: Principle[], d: DimensionId): Confidence | null {
  let best: Confidence | null = null;
  for (const p of ps) {
    if (p.dimension !== d) continue;
    const c = confidence(p);
    if (!best || RANK[c] > RANK[best]) best = c;
  }
  return best;
}

export interface Shown { p: Principle; from: "personal" | "project" | null }

export function docOf(s: StyleState, scope: Scope): StyleDoc {
  if (scope.kind === "project") return s.project;
  if (scope.kind === "personal") return s.personal;
  return s.parts.find((x) => x.id === scope.id)?.doc ?? emptyDoc();
}

/**
 * The principles that apply in a scope: its own, then inherited ones it has not overridden. The project inherits
 * from your personal defaults only when you turned that on; a component or page inherits from the project.
 */
export function effective(s: StyleState, scope: Scope): Shown[] {
  const own = docOf(s, scope).principles;
  const replaced = new Set(own.map((p) => p.overrides).filter(Boolean));
  const out: Shown[] = own.map((p) => ({ p, from: null }));
  const add = (ps: Shown[]) => {
    for (const x of ps) if (!replaced.has(x.p.id) && !(x.p.overrides && replaced.has(x.p.overrides))) out.push(x);
  };
  if (scope.kind === "project" && s.inheritPersonal) add(s.personal.principles.map((p) => ({ p, from: "personal" as const })));
  if (scope.kind === "part") add(effective(s, { kind: "project" }).map((x) => ({ p: x.p, from: x.from ?? ("project" as const) })));
  return out;
}

let seq = 0;
export function newId(prefix: string): string {
  seq += 1;
  return `${prefix}-${Date.now().toString(36)}-${seq}`;
}

/** Copies an inherited principle into this scope so you can change it there. The original stays where it was. */
export function override(doc: StyleDoc, p: Principle, text?: string): StyleDoc {
  const copy: Principle = { ...p, id: newId("p"), overrides: p.id, text: text ?? p.text, stated: text !== undefined ? true : p.stated, evidence: [...p.evidence, "Overridden here"] };
  return { ...doc, principles: [...doc.principles, copy] };
}

/** Sentence case, single spaces, a full stop at the end. */
export function tidy(text: string): string {
  const t = text.replace(/\s+/g, " ").trim();
  if (!t) return "";
  const s = t[0].toUpperCase() + t.slice(1);
  return /[.!?]$/.test(s) ? s : s + ".";
}

/**
 * You picked `pick` from a question. The question is never asked again. Your "why", when given, becomes a
 * principle in your words; otherwise the direction's own principle is learned. Picking the same idea again
 * adds an answer to the existing principle instead of a duplicate.
 */
export function answer(doc: StyleDoc, q: Question, pickId: string, why: string): { doc: StyleDoc; learned: Principle | null } {
  const dir = q.directions.find((d) => d.id === pickId);
  const asked = doc.asked.includes(q.id) ? doc.asked : [...doc.asked, q.id];
  if (!dir) return { doc: { ...doc, asked }, learned: null };
  const others = q.directions.filter((d) => d.id !== pickId).map((d) => d.name);
  const ev = `On the ${q.screen.toLowerCase()} you picked ${dir.name} over ${others.join(" and ")}`;
  const text = tidy(why) || tidy(dir.principle);
  const same = doc.principles.find((p) => p.dimension === q.dimension && p.text.toLowerCase() === text.toLowerCase());
  if (same) {
    const learned = { ...same, answers: same.answers + 1, evidence: [...same.evidence, ev] };
    return { doc: { ...doc, asked, principles: doc.principles.map((p) => (p.id === same.id ? learned : p)) }, learned };
  }
  const learned: Principle = { id: newId("p"), dimension: q.dimension, text, answers: 1, stated: false, evidence: [why.trim() ? `${ev}, because "${why.trim()}"` : ev] };
  return { doc: { ...doc, asked, principles: [...doc.principles, learned] }, learned };
}

export function skip(doc: StyleDoc, q: Question): StyleDoc {
  return doc.asked.includes(q.id) ? doc : { ...doc, asked: [...doc.asked, q.id] };
}

export function stopAsking(doc: StyleDoc, d: DimensionId): StyleDoc {
  return doc.stopped.includes(d) ? doc : { ...doc, stopped: [...doc.stopped, d] };
}

/** Ask only where we are unsure: never a question already asked, never a stopped dimension, never a sure one. */
export function nextQuestion(qs: Question[], doc: StyleDoc, known: Principle[]): Question | null {
  for (const q of qs) {
    if (doc.asked.includes(q.id) || doc.stopped.includes(q.dimension)) continue;
    if (dimensionConfidence(known, q.dimension) === "sure") continue;
    return q;
  }
  return null;
}

/** Explicitly carries a project principle into your personal defaults. Nothing generalizes without this click. */
export function promote(personal: StyleDoc, p: Principle): StyleDoc {
  if (personal.principles.some((x) => x.text.toLowerCase() === p.text.toLowerCase())) return personal;
  const copy: Principle = { ...p, id: newId("p"), overrides: undefined, evidence: [...p.evidence, "Added from a project by you"] };
  return { ...personal, principles: [...personal.principles, copy] };
}

export function editPrinciple(doc: StyleDoc, id: string, text: string): StyleDoc {
  const t = tidy(text);
  if (!t) return removePrinciple(doc, id);
  return { ...doc, principles: doc.principles.map((p) => (p.id === id ? { ...p, text: t, stated: true, evidence: p.evidence.includes("Edited by you") ? p.evidence : [...p.evidence, "Edited by you"] } : p)) };
}

export function addPrinciple(doc: StyleDoc, dimension: DimensionId, text: string): StyleDoc {
  const t = tidy(text);
  if (!t) return doc;
  return { ...doc, principles: [...doc.principles, { id: newId("p"), dimension, text: t, answers: 0, stated: true, evidence: ["You wrote this"] }] };
}

export function removePrinciple(doc: StyleDoc, id: string): StyleDoc {
  return { ...doc, principles: doc.principles.filter((p) => p.id !== id) };
}

/** A pasted address as a reference: adds https:// when missing; null when it is not a web address. */
export function urlReference(raw: string): Reference | null {
  const t = raw.trim();
  if (!t || /\s/.test(t)) return null;
  let u: URL;
  try {
    u = new URL(/^[a-z]+:\/\//i.test(t) ? t : `https://${t}`);
  } catch {
    return null;
  }
  if (u.protocol !== "https:" && u.protocol !== "http:") return null;
  if (!u.hostname.includes(".")) return null;
  return { id: newId("r"), kind: "url", src: u.href, title: u.hostname.replace(/^www\./, "") + (u.pathname !== "/" ? u.pathname : ""), verdict: "like", note: "" };
}

// ---------------------------------------------------------------- the brief Claude reads

/** The longest brief a chat gets (the same bound as the backend, memory/style.rs MAX_BRIEF_CHARS). */
export const BRIEF_MAX = 1200;

/** Built in secret shapes (a subset of the backend's redactor): a line that holds one is never sent. */
const SECRET = [
  /-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----/,
  /\b(?:proxy-)?authorization[ \t]*:/i,
  /\b[a-z0-9_-]*(?:password|passwd|token|secret|api[_-]?key)=\S+/i,
  /\bbearer[ \t]+[A-Za-z0-9\-._~+/]{8,}/i,
  /\bsk-[A-Za-z0-9_-]{16,}/,
  /\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{20,}/,
  /\bgithub_pat_[A-Za-z0-9_]{20,}/,
  /\b(?:AKIA|ASIA)[0-9A-Z]{16}\b/,
];

export function looksSecret(text: string): boolean {
  return SECRET.some((r) => r.test(text));
}

const isBan = (t: string) => /^(never|no|don't|do not|avoid|not) /i.test(t.trim());

/**
 * The short plain text block a chat of this project gets: Sure and Likely principles first, then the vibe, then
 * what to avoid; a Guess only when asked; whole lines within BRIEF_MAX; never a line that looks like a secret.
 * Mirrors `render_brief` in the backend (used by the browser demo; the desktop app asks the backend).
 */
export function briefOf(s: StyleState, includeGuesses: boolean): { text: string; principles: number; guessesLeftOut: number } {
  const clean = (t: string) => {
    const l = t.replace(/\s+/g, " ").trim();
    return l && !looksSecret(l) ? l : null;
  };
  const all = effective(s, { kind: "project" }).map((x) => ({ p: x.p, c: confidence(x.p) }));
  const guessesLeftOut = includeGuesses ? 0 : all.filter((x) => x.c === "guess").length;
  const kept = all.filter((x) => includeGuesses || x.c !== "guess").sort((a, b) => RANK[b.c] - RANK[a.c]);
  const dos: [string, boolean][] = [];
  const avoid: [string, boolean][] = [];
  for (const { p, c } of kept) {
    const t = clean(p.text);
    if (!t) continue;
    (isBan(t) ? avoid : dos).push([`- [${CONFIDENCE_WORDS[c]}] ${t}`, true]);
  }
  for (const r of s.project.references.filter((r) => r.verdict === "not")) {
    const what = clean(r.title) ?? (r.src.startsWith("data:") ? null : clean(r.src));
    if (!what) continue;
    const note = clean(r.note);
    avoid.push([note ? `- Not like ${what}: ${note}` : `- Not like ${what}`, false]);
  }
  const vibe: string[] = [];
  const chips = s.project.vibe.chips.map(clean).filter((c): c is string => !!c);
  if (chips.length) vibe.push(`Vibe: ${chips.join(", ")}.`);
  const vt = clean(s.project.vibe.text);
  if (vt) vibe.push(vt);

  const lines: string[] = [];
  let len = 0;
  let principles = 0;
  const push = (l: string) => {
    const extra = lines.length ? 1 : 0;
    if (len + extra + [...l].length > BRIEF_MAX) return false;
    lines.push(l);
    len += extra + [...l].length;
    return true;
  };
  if (dos.length && push("Principles:")) for (const [l, isP] of dos) { if (!push(l)) break; if (isP) principles++; }
  for (const l of vibe) if (!push(l)) break;
  if (avoid.length && push("Avoid:")) for (const [l, isP] of avoid) { if (!push(l)) break; if (isP) principles++; }
  while (lines.length && (lines[lines.length - 1] === "Principles:" || lines[lines.length - 1] === "Avoid:")) lines.pop();
  return { text: lines.join("\n"), principles, guessesLeftOut };
}

export function renderBrief(s: StyleState, includeGuesses = false): string {
  return briefOf(s, includeGuesses).text;
}
