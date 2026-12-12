import { test } from "node:test";
import assert from "node:assert/strict";
import type { Knob } from "../../lib/ipc/gen/Knob.ts";
import {
  belief, formatRange, formatValue, gate, groupOf, inkOn, narrow, nextKnob, positions, segments, settled, snap, widen,
  widthShare, cssVars,
} from "./taste.logic.ts";

const knob = (p: Partial<Knob> = {}): Knob => ({
  id: "radius-base", label: "Corner radius", css_var: "--radius-base", unit: "px", kind: { type: "continuous" },
  min: 0, max: 24, value: 8, range_lo: 0, range_hi: 24, answers: 0, importance: 0.5, ...p,
});

test("groups come from the CSS variable", () => {
  assert.equal(groupOf({ css_var: "--radius-base" }), "shape");
  assert.equal(groupOf({ css_var: "--space-unit" }), "space");
  assert.equal(groupOf({ css_var: "--type-ratio" }), "type");
  assert.equal(groupOf({ css_var: "--accent-h" }), "color");
  assert.equal(groupOf({ css_var: "--motion-duration" }), "motion");
});

test("values read in plain units", () => {
  assert.equal(formatValue(knob(), 8), "8 px");
  assert.equal(formatValue(knob(), 7.5), "7.5 px");
  assert.equal(formatValue(knob({ unit: "", min: 1.067, max: 1.5 }), 1.25), "1.25");
  assert.equal(formatRange(knob(), 6, 9), "6 to 9 px");
  const cat = knob({ kind: { type: "categorical", options: ["A", "B", "C"] }, min: 0, max: 2 });
  assert.equal(formatValue(cat, 1), "B");
});

test("a wide range gets 7 distinct positions from low to high, a narrow one 5", () => {
  const p = positions(knob());
  assert.equal(p.length, 7);
  assert.equal(p[0], 0);
  assert.equal(p[6], 24);
  assert.deepEqual([...new Set(p)], p);
  assert.equal(positions(knob({ range_lo: 6, range_hi: 10 })).length, 5);
});

test("picking a middle position narrows the range to its neighbours and counts an answer", () => {
  const k = knob();
  const p = positions(k); // 0 4 8 12 16 20 24
  const n = narrow(k, p, 2);
  assert.equal(n.value, 8);
  assert.equal(n.range_lo, 4);
  assert.equal(n.range_hi, 12);
  assert.equal(n.answers, 1);
  assert.ok(widthShare(n) < widthShare(k));
});

test("picking an edge keeps half a step of room beyond it, but never past the knob limit", () => {
  const k = knob({ range_lo: 8, range_hi: 16 });
  const p = positions(k); // 8 10 12 14 16
  const n = narrow(k, p, 0);
  assert.equal(n.range_lo, 7);
  assert.equal(n.range_hi, 10);
  const atLimit = narrow(knob(), positions(knob()), 0);
  assert.equal(atLimit.range_lo, 0);
});

test("none of these widens the range by half its width on each side, clamped", () => {
  const w = widen(knob({ range_lo: 8, range_hi: 12 }));
  assert.equal(w.range_lo, 6);
  assert.equal(w.range_hi, 14);
  const c = widen(knob({ range_lo: 0, range_hi: 20 }));
  assert.equal(c.range_lo, 0);
  assert.equal(c.range_hi, 24);
});

test("the next question goes to the widest range weighted by importance, skipping settled knobs", () => {
  const a = knob({ id: "a", range_lo: 0, range_hi: 24, importance: 0.2, answers: 1 });
  const b = knob({ id: "b", range_lo: 0, range_hi: 20, importance: 0.9, answers: 1 });
  const s = knob({ id: "s", range_lo: 8, range_hi: 9, importance: 1 });
  assert.equal(nextKnob([a, b, s])?.id, "b");
  assert.equal(nextKnob([a, b, s], ["b"])?.id, "a");
  assert.equal(nextKnob([s]), null);
});

test("beliefs and settled knobs", () => {
  assert.equal(belief(knob()), "profile");
  assert.equal(belief(knob({ answers: 2, range_lo: 6, range_hi: 9 })), "sure");
  assert.equal(belief(knob({ answers: 1, range_lo: 4, range_hi: 16 })), "leaning");
  assert.equal(settled(knob({ answers: 4, range_lo: 6, range_hi: 9 })), true);
  assert.equal(settled(knob({ answers: 1, range_lo: 6, range_hi: 9 })), false);
});

test("snap respects ordinal steps", () => {
  const o = knob({ kind: { type: "ordinal", steps: 4 }, min: 0, max: 3 });
  assert.equal(snap(o, 1.4), 1);
  assert.equal(snap(o, 2.6), 3);
});

test("contrast gate drops accent lightness positions where the label cannot be read", () => {
  // Mid lightness accents fail 4.5:1 with both white and black labels; very dark and very light pass.
  assert.ok(inkOn(0.45, 0.1, 75).ratio >= 4.5);
  assert.equal(inkOn(0.45, 0.1, 75).ink, "light");
  assert.equal(inkOn(0.78, 0.1, 75).ink, "dark");
  const L = knob({ id: "accent-l", css_var: "--accent-l", unit: "", min: 0.45, max: 0.75, range_lo: 0.525, range_hi: 0.625, value: 0.6 });
  const C = knob({ id: "accent-c", css_var: "--accent-c", unit: "", min: 0.03, max: 0.25, value: 0.12 });
  const H = knob({ id: "accent-h", css_var: "--accent-h", unit: "deg", min: 0, max: 360, value: 75 });
  const pos = positions(L);
  const g = gate(L, pos, [L, C, H]);
  assert.ok(g.dropped >= 1, "some mid positions are dropped");
  assert.ok(g.kept.length >= 3);
  assert.deepEqual(gate(knob(), [1, 2], []), { kept: [1, 2], dropped: 0 });
});

test("css vars use units and honour an override", () => {
  const v = cssVars([knob(), knob({ id: "m", css_var: "--motion-duration", unit: "ms", value: 120 })], { id: "radius-base", value: 12 });
  assert.equal(v["--radius-base"], "12px");
  assert.equal(v["--motion-duration"], "120ms");
});

test("lint segments split flagged runs and skip overlaps", () => {
  const s = segments("Oops! We just can't seem to find it.", [
    { start: 0, end: 5, rule: "exclaim", label: "Exclamation" },
    { start: 3, end: 8, rule: "x", label: "overlap" },
    { start: 14, end: 29, rule: "hedge", label: "Hedging" },
  ]);
  assert.deepEqual(s.map((x) => x.text), ["Oops!", " We just ", "can't seem to f", "ind it."]);
  assert.equal(s[0].hit?.rule, "exclaim");
  assert.equal(s[1].hit, null);
});
