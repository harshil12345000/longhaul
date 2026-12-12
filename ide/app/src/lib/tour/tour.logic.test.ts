import { test } from "node:test";
import assert from "node:assert/strict";
import { JOB_NOTE, JOB_STAGES, TOUR_STEPS, afterClose, hole, onScreen, pickTarget, placeCard, resumeStep, shouldAutoStart, wordCount } from "./tour.logic.ts";

const vp = { width: 980, height: 620 };

test("the tour has 8 or fewer steps, each short, with unique ids", () => {
  assert.ok(TOUR_STEPS.length >= 5 && TOUR_STEPS.length <= 8);
  assert.equal(new Set(TOUR_STEPS.map((s) => s.id)).size, TOUR_STEPS.length);
  for (const s of TOUR_STEPS) {
    assert.ok(wordCount(s.body) <= 25, `${s.id} body has ${wordCount(s.body)} words`);
    assert.ok(s.title.length > 0 && s.title.length <= 32, `${s.id} title`);
    assert.ok(!/ - | — /.test(s.body), `${s.id} uses a dash as punctuation`);
  }
});

test("the steps follow the brief in order and the first one says what Longhaul is", () => {
  assert.deepEqual(TOUR_STEPS.map((s) => s.id), ["welcome", "project", "chat", "job", "plan", "panel", "rail", "settings"]);
  assert.equal(TOUR_STEPS[0].body, "Longhaul works on big jobs while you are away, and only keeps work that passed a check.");
  assert.equal(TOUR_STEPS[0].anchors.length, 0);
  assert.match(TOUR_STEPS[4].body, /Test the checks, then Approve and start/);
  assert.match(TOUR_STEPS[3].note ?? "", /new and still being proven/);
  assert.match(TOUR_STEPS[2].body, /on by default/);
});

test("onScreen needs a size and some overlap with the window", () => {
  assert.equal(onScreen(null, vp), false);
  assert.equal(onScreen({ top: 10, left: 10, width: 0, height: 20 }, vp), false);
  assert.equal(onScreen({ top: 10, left: 2000, width: 40, height: 20 }, vp), false);
  assert.equal(onScreen({ top: -100, left: 10, width: 40, height: 20 }, vp), false);
  assert.equal(onScreen({ top: 10, left: 10, width: 40, height: 20 }, vp), true);
});

test("pickTarget takes the first anchor on screen", () => {
  const step = TOUR_STEPS[1];
  const r = { top: 100, left: 60, width: 200, height: 28 };
  assert.deepEqual(pickTarget(step, { "project-add": r }, vp), { kind: "anchor", testid: "project-add", rect: r });
  const sw = { top: 4, left: 90, width: 100, height: 24 };
  assert.deepEqual(pickTarget(step, { "project-add": null, "project-switcher": sw }, vp), { kind: "anchor", testid: "project-switcher", rect: sw });
});

test("pickTarget falls back to a centered card when nothing is on screen", () => {
  assert.deepEqual(pickTarget(TOUR_STEPS[4], {}, vp), { kind: "center" });
  assert.deepEqual(pickTarget(TOUR_STEPS[4], { "plan-card": { top: 0, left: 0, width: 0, height: 0 } }, vp), { kind: "center" });
  assert.deepEqual(pickTarget(TOUR_STEPS[0], { anything: { top: 1, left: 1, width: 10, height: 10 } }, vp), { kind: "center" });
});

test("a group step points at the box around every anchor on screen", () => {
  const rail = TOUR_STEPS[6];
  const t = pickTarget(rail, {
    "rail-memory": { top: 100, left: 6, width: 32, height: 32 },
    "rail-taste": { top: 136, left: 6, width: 32, height: 32 },
    "rail-library": { top: 172, left: 6, width: 32, height: 32 },
  }, vp);
  assert.deepEqual(t, { kind: "anchor", testid: "rail-memory", rect: { top: 100, left: 6, width: 32, height: 104 } });
});

test("hole pads the anchor and stays inside the window", () => {
  assert.deepEqual(hole({ top: 100, left: 100, width: 50, height: 20 }, vp), { top: 94, left: 94, width: 62, height: 32 });
  const h = hole({ top: 0, left: 0, width: 40, height: 20 }, vp);
  assert.equal(h.top, 2);
  assert.equal(h.left, 2);
});

test("placeCard prefers the right, then below, then left, then above, and stays inside 980x620", () => {
  const card = { width: 320, height: 170 };
  const rail = placeCard({ top: 94, left: 2, width: 40, height: 110 }, card, vp);
  assert.equal(rail.side, "right");
  const wide = placeCard({ top: 40, left: 300, width: 600, height: 40 }, card, vp);
  assert.equal(wide.side, "bottom");
  const rightEdge = placeCard({ top: 300, left: 700, width: 270, height: 300 }, card, vp);
  assert.equal(rightEdge.side, "left");
  const composer = placeCard({ top: 450, left: 150, width: 820, height: 160 }, card, vp);
  assert.equal(composer.side, "top");
  for (const p of [rail, wide, rightEdge, composer]) {
    assert.ok(p.left >= 12 && p.left + card.width <= vp.width - 12, `x in window: ${JSON.stringify(p)}`);
    assert.ok(p.top >= 12 && p.top + card.height <= vp.height - 12, `y in window: ${JSON.stringify(p)}`);
  }
});

test("placeCard centers with no hole, and over the middle when no side has room", () => {
  const card = { width: 320, height: 170 };
  assert.deepEqual(placeCard(null, card, vp), { top: 225, left: 330, side: "center" });
  const huge = placeCard({ top: 20, left: 20, width: 940, height: 580 }, card, vp);
  assert.equal(huge.side, "center");
});

test("the tour starts by itself only on a fresh profile, never in automated runs unless asked", () => {
  assert.equal(shouldAutoStart({ tourSeen: false, search: "", webdriver: false }), true);
  assert.equal(shouldAutoStart({ tourSeen: true, search: "", webdriver: false }), false);
  assert.equal(shouldAutoStart({ tourSeen: false, search: "", webdriver: true }), false);
  assert.equal(shouldAutoStart({ tourSeen: true, search: "?tour=on", webdriver: true }), true);
  assert.equal(shouldAutoStart({ tourSeen: false, search: "?mock=empty&tour=off", webdriver: false }), false);
});

test("Skip and Done remember the tour as seen; Later remembers the step", () => {
  assert.deepEqual(afterClose("skip", 3), { tourSeen: true, tourStep: null });
  assert.deepEqual(afterClose("done", 6), { tourSeen: true, tourStep: null });
  assert.deepEqual(afterClose("later", 3), { tourSeen: false, tourStep: 3 });
});

test("resumeStep only resumes a valid saved step", () => {
  assert.equal(resumeStep(3), 3);
  assert.equal(resumeStep(null), 0);
  assert.equal(resumeStep(99), 0);
  assert.equal(resumeStep(-1), 0);
  assert.equal(resumeStep(1.5), 0);
});

test("the job step explains a job in five stages, with the honest note, as a centered card", () => {
  const job = TOUR_STEPS.find((s) => s.id === "job")!;
  assert.equal(job.title, "What is a job?");
  assert.equal(job.jobDiagram, true);
  assert.equal(job.anchors.length, 0);
  assert.equal(job.note, JOB_NOTE);
  assert.equal(JOB_NOTE, "Checked jobs are new and still being proven.");
  assert.equal(JOB_STAGES.length, 5);
  const all = JOB_STAGES.map((s) => `${s.lead} ${s.text}`).join(" ");
  for (const w of [/plan/, /check/, /fails now and must pass/, /Test the checks/, /Approve and start/, /own branch/, /kept only if its check passes/, /undone/, /kept and thrown away/, /Prove it/]) assert.match(all, w);
  assert.equal(JOB_STAGES.filter((s) => s.fork).length, 1, "one stage draws kept and undone");
  for (const s of JOB_STAGES) assert.ok(!/ - | — /.test(s.text), "no dash as punctuation");
});
