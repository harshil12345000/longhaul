import { test } from "node:test";
import assert from "node:assert/strict";
import {
  addRef, annotationRef, chipLabel, elementRef, MAX_REFS, pageName, refImages, refToText, shortSelector, withRefs, type PickedElement,
} from "./composerRefs.logic.ts";

const EL: PickedElement = {
  selector: "[data-testid=\"plans\"] button.primary", tag: "button", classes: ["primary"], role: "button", name: "Start", text: "Start",
  rect: { x: 10, y: 20, width: 120, height: 36 }, snippet: "<button class=\"primary\">Start</button>",
  styles: { color: "rgb(255, 255, 255)", background: "rgb(31, 35, 40)", "font-size": "15px", margin: "0px", "border-radius": "7px", display: "inline-block" },
  url: "http://localhost:5173/pricing", title: "Pricing · tideline-web",
};

test("chipLabel: short selector, the element's name and the page", () => {
  assert.equal(chipLabel(EL), "button.primary \"Start\" · Pricing");
  assert.equal(shortSelector("main > div:nth-of-type(2) > a.cta"), "a.cta");
  assert.equal(pageName("", "http://localhost:5173/reports/weekly"), "weekly");
  assert.equal(pageName("", "http://localhost:5173/"), "localhost:5173");
});

test("elementRef keeps only the key styles that say something", () => {
  const r = elementRef(EL, "AAAA", "r1");
  assert.deepEqual(r.styles, { color: "rgb(255, 255, 255)", background: "rgb(31, 35, 40)", "font-size": "15px", "border-radius": "7px" });
  assert.equal(r.kind, "element");
  const long = elementRef({ ...EL, snippet: "x".repeat(4000) }, undefined, "r2");
  assert.equal(long.snippet?.length, 1500);
});

test("a chip becomes [Element: selector on url] with the snippet and styles before the message", () => {
  const r = elementRef(EL, "AAAA", "r1");
  const text = withRefs("Make this button bigger", [r]);
  assert.ok(text.startsWith("[Element: [data-testid=\"plans\"] button.primary on http://localhost:5173/pricing (\"Pricing · tideline-web\")]"));
  assert.ok(text.includes("```html\n<button class=\"primary\">Start</button>\n```"));
  assert.ok(text.includes("Styles: color: rgb(255, 255, 255); background: rgb(31, 35, 40); font-size: 15px; border-radius: 7px"));
  assert.ok(text.endsWith("\n\nMake this button bigger"));
  assert.equal(withRefs("hi", []), "hi");
  assert.equal(withRefs("", [r]), refToText(r));
});

test("annotation chips carry the note and the picture", () => {
  const a = annotationRef("http://localhost:5173/", "Home", "  the gap   here is too big ", "BBBB", "a1");
  assert.equal(refToText(a), "[Annotated screenshot of http://localhost:5173/ (\"Home\"): the gap here is too big. The picture is attached.]");
  const imgs = refImages([elementRef(EL, undefined, "r0"), a]);
  assert.equal(imgs.length, 1);
  assert.equal(imgs[0].media_type, "image/png");
  assert.equal(imgs[0].data, "BBBB");
});

test("at most five chips", () => {
  let list = [] as ReturnType<typeof addRef>;
  for (let i = 0; i < 7; i++) list = addRef(list, elementRef(EL, undefined, `r${i}`));
  assert.equal(list.length, MAX_REFS);
  assert.equal(list[4].id, "r4");
});
