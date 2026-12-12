import { test } from "node:test";
import assert from "node:assert/strict";
import {
  addPrinciple, answer, confidence, dimensionConfidence, editPrinciple, effective, emptyDoc, nextQuestion, override, promote,
  skip, stopAsking, tidy, urlReference, type Principle, type Question, type StyleState,
  BRIEF_MAX, briefOf, renderBrief,
} from "./style.logic.ts";

const p = (id: string, text: string, o: Partial<Principle> = {}): Principle => ({ id, dimension: "layout", text, answers: 0, stated: true, evidence: [], ...o });
const q = (id: string, dimension: Question["dimension"] = "typography"): Question => ({
  id, dimension, screen: "Cart page",
  directions: [
    { id: "a", name: "Editorial", summary: "", traits: [], principle: "Headings in a serif", vars: {} },
    { id: "b", name: "Technical", summary: "", traits: [], principle: "Mono numbers", vars: {} },
    { id: "c", name: "Friendly", summary: "", traits: [], principle: "Round and warm", vars: {} },
  ],
});
const state = (o: Partial<StyleState> = {}): StyleState => ({
  project: { ...emptyDoc(), principles: [p("p1", "Generous whitespace.")] },
  personal: { ...emptyDoc(), principles: [p("u1", "Never use purple gradients.", { dimension: "color" }), p("u2", "No emoji.", { dimension: "voice" })] },
  parts: [{ id: "cart", label: "Cart page", doc: { ...emptyDoc(), principles: [p("c1", "Total before the button.")] } }],
  inheritPersonal: true,
  questions: [],
  ...o,
});

test("fewer than three answers is a guess, then likely, then sure; your own words are sure", () => {
  assert.equal(confidence({ answers: 1, stated: false }), "guess");
  assert.equal(confidence({ answers: 2, stated: false }), "guess");
  assert.equal(confidence({ answers: 3, stated: false }), "likely");
  assert.equal(confidence({ answers: 6, stated: false }), "sure");
  assert.equal(confidence({ answers: 0, stated: true }), "sure");
});

test("the project inherits personal defaults only when turned on, with a marker", () => {
  const on = effective(state(), { kind: "project" });
  assert.deepEqual(on.map((x) => [x.p.id, x.from]), [["p1", null], ["u1", "personal"], ["u2", "personal"]]);
  const off = effective(state({ inheritPersonal: false }), { kind: "project" });
  assert.deepEqual(off.map((x) => x.p.id), ["p1"], "never silently applied");
  const personal = effective(state(), { kind: "personal" });
  assert.deepEqual(personal.map((x) => x.from), [null, null]);
});

test("a component inherits from the project, which may carry personal ones", () => {
  const e = effective(state(), { kind: "part", id: "cart" });
  assert.deepEqual(e.map((x) => [x.p.id, x.from]), [["c1", null], ["p1", "project"], ["u1", "personal"], ["u2", "personal"]]);
});

test("overriding an inherited principle replaces it in this scope only", () => {
  const s = state();
  const u1 = s.personal.principles[0];
  const project = override(s.project, u1, "Purple is fine for the sale badge only");
  const e = effective({ ...s, project }, { kind: "project" });
  assert.equal(e.filter((x) => x.p.id === "u1").length, 0);
  const mine = e.find((x) => x.p.overrides === "u1");
  assert.ok(mine);
  assert.equal(mine.from, null);
  assert.equal(mine.p.stated, true);
  assert.equal(s.personal.principles[0].text, "Never use purple gradients.", "the personal layer is untouched");
});

test("a pick with a why learns the why as a guess, and the question is never asked again", () => {
  const { doc, learned } = answer(emptyDoc(), q("q1"), "a", "  feels like a  good shop ");
  assert.equal(learned?.text, "Feels like a good shop.");
  assert.equal(learned?.dimension, "typography");
  assert.equal(confidence(learned!), "guess");
  assert.match(learned!.evidence[0], /picked Editorial over Technical and Friendly/);
  assert.deepEqual(doc.asked, ["q1"]);
  assert.equal(nextQuestion([q("q1")], doc, doc.principles), null);
});

test("a pick without a why learns the direction's principle; picking it again adds an answer", () => {
  let d = emptyDoc();
  for (const id of ["q1", "q2", "q3"]) d = answer(d, q(id), "a", "").doc;
  assert.equal(d.principles.length, 1);
  assert.equal(d.principles[0].text, "Headings in a serif.");
  assert.equal(d.principles[0].answers, 3);
  assert.equal(confidence(d.principles[0]), "likely");
});

test("ask only where unsure: skip stopped dimensions, sure dimensions and asked questions", () => {
  const qs = [q("q1", "typography"), q("q2", "color"), q("q3", "layout")];
  let d = emptyDoc();
  const known = [p("x", "Calm colors.", { dimension: "color", stated: true })];
  assert.equal(nextQuestion(qs, d, known)?.id, "q1");
  d = stopAsking(d, "typography");
  assert.equal(nextQuestion(qs, d, known)?.id, "q3", "color is sure, typography stopped");
  d = skip(d, qs[2]);
  assert.equal(nextQuestion(qs, d, known), null);
  assert.equal(dimensionConfidence(known, "color"), "sure");
  assert.equal(dimensionConfidence(known, "motion"), null);
});

test("promoting to personal defaults is explicit and does not duplicate", () => {
  const per = promote(emptyDoc(), p("p1", "Generous whitespace."));
  assert.equal(per.principles.length, 1);
  assert.equal(promote(per, p("p9", "generous whitespace.")).principles.length, 1);
});

test("editing makes it yours; empty text removes it; adding tidies", () => {
  const d = { ...emptyDoc(), principles: [p("p1", "Old.", { stated: false, answers: 1 })] };
  const e = editPrinciple(d, "p1", "buttons say what they do");
  assert.equal(e.principles[0].text, "Buttons say what they do.");
  assert.equal(e.principles[0].stated, true);
  assert.equal(editPrinciple(d, "p1", "   ").principles.length, 0);
  assert.equal(addPrinciple(emptyDoc(), "voice", "no exclamation marks").principles[0].text, "No exclamation marks.");
  assert.equal(tidy("Done!"), "Done!");
});

test("pasted addresses become references; junk does not", () => {
  assert.equal(urlReference("example.com/calm-checkout")?.src, "https://example.com/calm-checkout");
  assert.equal(urlReference("example.com/calm-checkout")?.title, "example.com/calm-checkout");
  assert.equal(urlReference("not a url"), null);
  assert.equal(urlReference("javascript:alert(1)"), null);
  assert.equal(urlReference("localhost"), null);
});

test("the brief: Sure and Likely first, then the vibe, then Avoid; a Guess only when asked", () => {
  const s = state({
    inheritPersonal: false,
    project: {
      ...emptyDoc(),
      vibe: { text: "A quiet tool.", chips: ["calm"] },
      references: [{ id: "r", kind: "url", src: "https://example.com/busy", title: "example.com/busy", verdict: "not", note: "too loud" }],
      principles: [
        p("g", "Hand drawn icons.", { stated: false, answers: 1 }),
        p("l", "One main action per screen.", { stated: false, answers: 4 }),
        p("s", "Buttons say what they do."),
        p("n", "Never use purple gradients."),
      ],
    },
  });
  const b = renderBrief(s);
  const at = (n: string) => { const i = b.indexOf(n); assert.ok(i >= 0, `missing ${n} in ${b}`); return i; };
  assert.ok(at("[Sure] Buttons say") < at("[Likely] One main action"));
  assert.ok(at("One main action") < at("Vibe: calm."));
  assert.ok(at("A quiet tool.") < at("Avoid:"));
  assert.ok(at("Avoid:") < at("Never use purple gradients."));
  assert.ok(b.includes("Not like example.com/busy: too loud"));
  assert.ok(!b.includes("Hand drawn"), "a guess stays out");
  assert.equal(briefOf(s, false).guessesLeftOut, 1);
  assert.ok(renderBrief(s, true).includes("[Guess] Hand drawn icons."));
  assert.equal(renderBrief(state({ project: emptyDoc(), personal: emptyDoc(), inheritPersonal: false })), "");
});

test("the brief is bounded to whole lines and never carries a secret", () => {
  const many = Array.from({ length: 200 }, (_, i) => p(`p${i}`, `Principle number ${i} says something long enough to matter.`));
  const s = state({ inheritPersonal: false, project: { ...emptyDoc(), principles: [p("k", "Use sk-ant\x2dREALLOOKINGSECRET1234567890 to call."), ...many] } });
  const b = renderBrief(s);
  assert.ok([...b].length <= BRIEF_MAX);
  assert.ok(b.includes("Principle number 0") && !b.includes("Principle number 199"));
  assert.ok(!b.includes("sk-ant"));
});
