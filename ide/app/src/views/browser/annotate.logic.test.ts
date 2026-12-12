import { test } from "node:test";
import assert from "node:assert/strict";
import { arrowHead, fit, flattenSize, meaningful, normRect, strokeFor, toImage } from "./annotate.logic.ts";

test("flattenSize keeps small screenshots as they are", () => {
  assert.deepEqual(flattenSize(1280, 800), { width: 1280, height: 800, scale: 1 });
  assert.deepEqual(flattenSize(1599.6, 900.4), { width: 1600, height: 900, scale: 1 });
});

test("flattenSize scales wide screenshots down to 1600, aspect kept, never up", () => {
  const f = flattenSize(3200, 1800);
  assert.equal(f.width, 1600);
  assert.equal(f.height, 900);
  assert.equal(f.scale, 0.5);
  assert.deepEqual(flattenSize(2560, 1441, 1280), { width: 1280, height: 721, scale: 0.5 });
  assert.deepEqual(flattenSize(0, 0), { width: 1, height: 1, scale: 1 });
});

test("fit centres the picture and maps screen points back to its pixels", () => {
  const placed = fit({ width: 1000, height: 500 }, { width: 500, height: 500 });
  assert.equal(placed.scale, 0.5);
  assert.equal(placed.x, 0);
  assert.equal(placed.y, 125);
  assert.deepEqual(toImage([250, 250], placed, { width: 1000, height: 500 }), [500, 250]);
  assert.deepEqual(toImage([-20, 999], placed, { width: 1000, height: 500 }), [0, 500], "clamped to the picture");
  assert.equal(fit({ width: 100, height: 50 }, { width: 800, height: 600 }).scale, 1, "never enlarged");
});

test("normRect works in any drag direction", () => {
  assert.deepEqual(normRect([50, 40], [10, 90]), { x: 10, y: 40, w: 40, h: 50 });
});

test("arrowHead points back from the tip", () => {
  const [a, b] = arrowHead([0, 0], [100, 0], 20);
  assert.ok(a[0] < 100 && b[0] < 100);
  assert.ok(Math.abs(a[1] + b[1]) < 1e-9, "symmetric around the line");
});

test("strokeFor grows with the picture and stays readable", () => {
  assert.deepEqual(strokeFor(640), { line: 3, font: 16, head: 15 });
  assert.equal(strokeFor(1600).line, 5);
});

test("meaningful drops clicks and empty notes", () => {
  assert.equal(meaningful({ tool: "rect", colour: "red", points: [[1, 1], [2, 2]] }), false);
  assert.equal(meaningful({ tool: "arrow", colour: "red", points: [[1, 1], [40, 2]] }), true);
  assert.equal(meaningful({ tool: "text", colour: "red", points: [[1, 1]], text: "  " }), false);
  assert.equal(meaningful({ tool: "pen", colour: "blue", points: [[1, 1], [3, 3]] }), true);
});
