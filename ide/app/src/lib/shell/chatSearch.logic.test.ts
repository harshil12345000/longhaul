import { test } from "node:test";
import assert from "node:assert/strict";
import { Latest, hitRanges, normalizeQuery, projectLabel, shouldSearch, whenLabel } from "./chatSearch.logic.ts";

test("queries are trimmed and collapsed, and need two characters", () => {
  assert.equal(normalizeQuery("  quiet \n hours "), "quiet hours");
  assert.equal(shouldSearch(" a "), false);
  assert.equal(shouldSearch("ab"), true);
});

test("the whole query is highlighted where it occurs, case insensitive", () => {
  assert.deepEqual(hitRanges("The Quiet hours rule and quiet hours again", "quiet  HOURS"), [[4, 15], [25, 36]]);
});

test("without the whole query each longer word is highlighted", () => {
  assert.deepEqual(hitRanges("hours before the quiet time", "quiet hours"), [[0, 5], [17, 22]]);
  assert.deepEqual(hitRanges("a c b", "a b"), [], "one letter words are not highlighted alone");
  assert.deepEqual(hitRanges("", "x"), []);
  assert.deepEqual(hitRanges("text", "  "), []);
});

test("overlapping matches merge", () => {
  assert.deepEqual(hitRanges("handoffs", "hand handoff"), [[0, 7]]);
  assert.deepEqual(hitRanges("abab", "ab ba"), [[0, 4]]);
});

test("project label is the folder name", () => {
  assert.equal(projectLabel("C:/dev/tideline-mobile"), "tideline-mobile");
  assert.equal(projectLabel("C:\\dev\\tideline\\"), "tideline");
  assert.equal(projectLabel(""), "");
});

test("when labels are short plain words", () => {
  const now = new Date(2026, 11, 11, 12, 0).getTime();
  assert.equal(whenLabel(now - 10e3, now), "just now");
  assert.equal(whenLabel(now - 5 * 60e3, now), "5 min ago");
  assert.equal(whenLabel(now - 3 * 3600e3, now), "3 h ago");
  assert.equal(whenLabel(now - 30 * 3600e3, now), "yesterday");
  assert.equal(whenLabel(now - 4 * 86400e3, now), "4 days ago");
  assert.equal(whenLabel(new Date(2026, 10, 2).getTime(), now), "2 Nov");
  assert.equal(whenLabel(new Date(2025, 10, 2).getTime(), now), "2 Nov 2025");
  assert.equal(whenLabel(now + 5000, now), "just now", "a clock a little ahead is not the future");
});

test("only the newest request may set results", () => {
  const l = new Latest();
  const a = l.next();
  const b = l.next();
  assert.equal(l.isCurrent(a), false);
  assert.equal(l.isCurrent(b), true);
});
