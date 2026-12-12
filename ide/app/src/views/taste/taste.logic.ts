// Pure helpers for the Taste Lab: knob groups, value formatting, the one-knob line search (positions, narrowing,
// widening, which knob to ask next), beliefs in plain words, the contrast gate for accent positions, and copy
// lint highlighting. Erasable TypeScript only, tested by taste.logic.test.ts with node --experimental-strip-types.
import type { Knob } from "../../lib/ipc/gen/Knob.ts";

export type KnobGroup = "shape" | "space" | "type" | "color" | "motion";
export const GROUPS: { id: KnobGroup; label: string }[] = [
  { id: "shape", label: "Shape" },
  { id: "space", label: "Space" },
  { id: "type", label: "Type" },
  { id: "color", label: "Color" },
  { id: "motion", label: "Motion" },
];

/** Which group a knob belongs to, from its CSS variable name. */
export function groupOf(k: Pick<Knob, "css_var">): KnobGroup {
  const v = k.css_var.replace(/^--/, "");
  if (/^(radius|border|elevation)/.test(v)) return "shape";
  if (/^(space|measure|control)/.test(v)) return "space";
  if (/^(font|type|lh|tracking|weight)/.test(v)) return "type";
  if (/^(accent|neutral|surface)/.test(v)) return "color";
  return "motion";
}

export function isCategorical(k: Pick<Knob, "kind">): boolean {
  return k.kind.type === "categorical";
}

export function categories(k: Pick<Knob, "kind">): string[] {
  return k.kind.type === "categorical" ? k.kind.options : [];
}

/** The step a slider and the line search snap to. */
export function stepOf(k: Pick<Knob, "kind" | "min" | "max">): number {
  if (k.kind.type === "ordinal") return (k.max - k.min) / Math.max(1, k.kind.steps - 1);
  if (k.kind.type === "categorical") return 1;
  const span = k.max - k.min;
  if (span <= 0.1) return 0.001;
  if (span <= 1) return 0.01;
  if (span <= 3) return 0.005;
  if (span <= 30) return 0.5;
  return 1;
}

function decimals(step: number): number {
  if (step >= 1) return 0;
  return Math.min(4, Math.ceil(-Math.log10(step) - 1e-9));
}

export function snap(k: Pick<Knob, "kind" | "min" | "max">, v: number): number {
  const s = stepOf(k);
  const n = Math.round((v - k.min) / s) * s + k.min;
  const c = Math.min(k.max, Math.max(k.min, n));
  return Number(c.toFixed(decimals(s)));
}

/** A value as the owner reads it: "8 px", "1.25", "0.62", "Georgia". */
export function formatValue(k: Pick<Knob, "kind" | "min" | "max" | "unit">, v: number): string {
  if (k.kind.type === "categorical") return k.kind.options[Math.round(v)] ?? "?";
  const d = decimals(stepOf(k));
  const num = Number(v.toFixed(d));
  const text = d === 0 ? String(num) : num.toFixed(d).replace(/0+$/, "").replace(/\.$/, "");
  if (!k.unit) return text;
  if (k.unit === "deg") return `${text}°`;
  return `${text} ${k.unit}`;
}

export function formatRange(k: Pick<Knob, "kind" | "min" | "max" | "unit">, lo: number, hi: number): string {
  if (k.kind.type === "categorical") {
    const o = k.kind.options;
    const a = Math.round(lo), b = Math.round(hi);
    if (a === 0 && b === o.length - 1) return "any of " + o.length;
    return a === b ? o[a] : `${o[a]} to ${o[b]}`;
  }
  const a = formatValue(k, lo), b = formatValue(k, hi);
  if (a === b) return a;
  const unit = k.unit && k.unit !== "deg" ? ` ${k.unit}` : "";
  return unit && a.endsWith(unit) ? `${a.slice(0, -unit.length)} to ${b}` : `${a} to ${b}`;
}

/** Remaining uncertainty as a share of the full span, 0 (settled) to 1 (no idea). */
export function widthShare(k: Pick<Knob, "min" | "max" | "range_lo" | "range_hi">): number {
  const span = k.max - k.min;
  if (span <= 0) return 0;
  return Math.max(0, Math.min(1, (k.range_hi - k.range_lo) / span));
}

/** "Largest posterior uncertainty times importance" (DESIGN 17.3): the knob the next question is about. */
export function nextKnob(knobs: Knob[], skip: string[] = []): Knob | null {
  let best: Knob | null = null;
  let score = -1;
  for (const k of knobs) {
    if (skip.includes(k.id)) continue;
    const w = widthShare(k);
    if (w < 0.08) continue; // settled enough: asking again is wasted time
    const s = w * (0.35 + k.importance) * (k.answers === 0 ? 1.15 : 1);
    if (s > score) {
      score = s;
      best = k;
    }
  }
  return best;
}

/** 5 to 7 evenly spaced, snapped, distinct positions along the knob's plausible range. */
export function positions(k: Knob): number[] {
  if (k.kind.type === "categorical") {
    const lo = Math.round(k.range_lo), hi = Math.round(k.range_hi);
    const out: number[] = [];
    for (let i = lo; i <= hi && out.length < 7; i++) out.push(i);
    return out;
  }
  const n = widthShare(k) > 0.35 ? 7 : 5;
  const out: number[] = [];
  for (let i = 0; i < n; i++) {
    const v = snap(k, k.range_lo + ((k.range_hi - k.range_lo) * i) / (n - 1));
    if (!out.includes(v)) out.push(v);
  }
  return out;
}

/**
 * The owner picked position `i` of `pos`. The value moves there and the range closes in on the neighbours.
 * A pick on an edge that is not the knob's limit keeps half a step of room outside: the best value may lie there.
 */
export function narrow(k: Knob, pos: number[], i: number): Knob {
  const v = pos[i];
  if (k.kind.type === "categorical") return { ...k, value: v, range_lo: v, range_hi: v, answers: k.answers + 1 };
  const gap = pos.length > 1 ? (pos[pos.length - 1] - pos[0]) / (pos.length - 1) : stepOf(k);
  const lo = i > 0 ? pos[i - 1] : Math.max(k.min, v - gap / 2);
  const hi = i < pos.length - 1 ? pos[i + 1] : Math.min(k.max, v + gap / 2);
  return { ...k, value: v, range_lo: snap(k, lo), range_hi: snap(k, hi), answers: k.answers + 1 };
}

/** "None of these": the answer lies outside, so the range opens up by half its width on each side. */
export function widen(k: Knob): Knob {
  if (k.kind.type === "categorical") return { ...k, range_lo: k.min, range_hi: k.max };
  const w = Math.max(k.range_hi - k.range_lo, stepOf(k) * 2);
  return { ...k, range_lo: snap(k, Math.max(k.min, k.range_lo - w / 2)), range_hi: snap(k, Math.min(k.max, k.range_hi + w / 2)) };
}

export type Belief = "profile" | "open" | "leaning" | "fairly" | "sure";
export const BELIEF_WORDS: Record<Belief, string> = {
  profile: "Your stated profile",
  open: "Still open",
  leaning: "Leaning",
  fairly: "Fairly sure",
  sure: "Sure",
};

export function belief(k: Knob): Belief {
  if (k.answers === 0) return "profile";
  const w = widthShare(k);
  if (w < 0.15) return "sure";
  if (w < 0.32) return "fairly";
  if (w < 0.6) return "leaning";
  return "open";
}

/** A knob may be proposed as a rule once several answers agree on a narrow range (DESIGN 19.3 tier 4). */
export function settled(k: Knob): boolean {
  return k.answers >= 3 && widthShare(k) < 0.15;
}

/** The CSS a set of knobs stands for, as `--name: value` declarations (what the preview injects into :root). */
export function cssValue(k: Pick<Knob, "kind" | "unit">, v: number): string {
  if (k.kind.type === "categorical") return fontStack(k.kind.options[Math.round(v)] ?? "");
  if (k.unit === "px" || k.unit === "ms" || k.unit === "em" || k.unit === "ch") return `${v}${k.unit}`;
  if (k.unit === "deg") return `${v}`;
  return String(v);
}

export function fontStack(name: string): string {
  switch (name) {
    case "Commit Mono": return `"Commit Mono", ui-monospace, monospace`;
    case "Georgia": return `Georgia, "Times New Roman", serif`;
    case "Segoe UI": return `"Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif`;
    case "Instrument Sans": return `"Instrument Sans Variable", system-ui, sans-serif`;
    default: return `${JSON.stringify(name)}, system-ui, sans-serif`;
  }
}

export function cssVars(knobs: Knob[], override?: { id: string; value: number }): Record<string, string> {
  const out: Record<string, string> = {};
  for (const k of knobs) out[k.css_var] = cssValue(k, override && override.id === k.id ? override.value : k.value);
  return out;
}

export function styleText(vars: Record<string, string>): string {
  return Object.entries(vars).map(([n, v]) => `${n}: ${v}`).join("; ");
}

// ---------- contrast gate (T1): accent positions whose label would be hard to read are dropped ----------

function oklchToLinearRgb(l: number, c: number, hDeg: number): [number, number, number] {
  const h = (hDeg * Math.PI) / 180;
  const a = c * Math.cos(h), b = c * Math.sin(h);
  const l_ = l + 0.3963377774 * a + 0.2158037573 * b;
  const m_ = l - 0.1055613458 * a - 0.0638541728 * b;
  const s_ = l - 0.0894841775 * a - 1.291485548 * b;
  const L = l_ ** 3, M = m_ ** 3, S = s_ ** 3;
  const clamp = (x: number) => Math.min(1, Math.max(0, x));
  return [
    clamp(4.0767416621 * L - 3.3077115913 * M + 0.2309699292 * S),
    clamp(-1.2684380046 * L + 2.6097574011 * M - 0.3413193965 * S),
    clamp(-0.0041960863 * L - 0.7034186147 * M + 1.707614701 * S),
  ];
}

export function luminance(l: number, c: number, h: number): number {
  const [r, g, b] = oklchToLinearRgb(l, c, h);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

export function contrast(y1: number, y2: number): number {
  const [hi, lo] = y1 > y2 ? [y1, y2] : [y2, y1];
  return (hi + 0.05) / (lo + 0.05);
}

/** Text color on an accent fill: whichever of near white and near black reads better, with its ratio. */
export function inkOn(l: number, c: number, h: number): { ink: "light" | "dark"; ratio: number } {
  const y = luminance(l, c, h);
  const light = contrast(y, luminance(0.99, 0, 0));
  const dark = contrast(y, luminance(0.18, 0, 0));
  return light >= dark ? { ink: "light", ratio: light } : { ink: "dark", ratio: dark };
}

export interface Accent { l: number; c: number; h: number }

/** The accent the knobs describe, with a fallback for any missing knob. */
export function accentOf(knobs: Knob[], override?: { id: string; value: number }): Accent {
  const val = (css: string, d: number) => {
    const k = knobs.find((x) => x.css_var === css);
    if (!k) return d;
    return override && override.id === k.id ? override.value : k.value;
  };
  return { l: val("--accent-l", 0.6), c: val("--accent-c", 0.12), h: val("--accent-h", 75) };
}

/** Line search positions that pass the contrast gate (4.5:1 for the button label). Non-accent knobs pass all. */
export function gate(k: Knob, pos: number[], knobs: Knob[]): { kept: number[]; dropped: number } {
  if (!k.css_var.startsWith("--accent")) return { kept: pos, dropped: 0 };
  const kept = pos.filter((v) => {
    const a = accentOf(knobs, { id: k.id, value: v });
    return inkOn(a.l, a.c, a.h).ratio >= 4.5;
  });
  return { kept, dropped: pos.length - kept.length };
}

// ---------- copy lint highlighting ----------

export interface LintHit { start: number; end: number; rule: string; label: string }
export interface Segment { text: string; hit: LintHit | null }

/** Splits text into plain and flagged runs. Overlapping hits keep the first. */
export function segments(text: string, hits: LintHit[]): Segment[] {
  const sorted = [...hits].filter((h) => h.start >= 0 && h.end <= text.length && h.end > h.start).sort((a, b) => a.start - b.start);
  const out: Segment[] = [];
  let at = 0;
  for (const h of sorted) {
    if (h.start < at) continue;
    if (h.start > at) out.push({ text: text.slice(at, h.start), hit: null });
    out.push({ text: text.slice(h.start, h.end), hit: h });
    at = h.end;
  }
  if (at < text.length) out.push({ text: text.slice(at), hit: null });
  return out;
}

/** Where a value sits in a band, for the stylometric band bars: 0..1 positions of lo, hi and the value. */
export function bandPos(min: number, max: number, lo: number, hi: number, v: number | null) {
  const p = (x: number) => Math.max(0, Math.min(1, (x - min) / (max - min || 1)));
  return { lo: p(lo), hi: p(hi), v: v === null ? null : p(v), inside: v === null ? null : v >= lo && v <= hi };
}
