import { test } from "node:test";
import assert from "node:assert/strict";
import { keyLabel, matches, parseCombo } from "./keys.ts";

const ev = (key: string, mods: Partial<{ ctrlKey: boolean; shiftKey: boolean; altKey: boolean; metaKey: boolean; code: string }> = {}) => ({
  key, code: mods.code, ctrlKey: !!mods.ctrlKey, shiftKey: !!mods.shiftKey, altKey: !!mods.altKey, metaKey: !!mods.metaKey,
});

test("parses modifiers and named keys", () => {
  assert.deepEqual(parseCombo("Ctrl+Shift+Space"), { ctrl: true, shift: true, alt: false, meta: false, key: " " });
  assert.equal(parseCombo("Ctrl+Backtick").key, "`");
});

test("Ctrl+K matches only with Ctrl and without other modifiers", () => {
  assert.equal(matches(ev("k", { ctrlKey: true }), "Ctrl+K"), true);
  assert.equal(matches(ev("K", { ctrlKey: true }), "Ctrl+K"), true);
  assert.equal(matches(ev("k"), "Ctrl+K"), false);
  assert.equal(matches(ev("k", { ctrlKey: true, altKey: true }), "Ctrl+K"), false);
  assert.equal(matches(ev("K", { ctrlKey: true, shiftKey: true }), "Ctrl+K"), false);
});

test("space, backtick and digits use the physical code", () => {
  assert.equal(matches(ev(" ", { ctrlKey: true, shiftKey: true, code: "Space" }), "Ctrl+Shift+Space"), true);
  assert.equal(matches(ev(" ", { ctrlKey: true, code: "Space" }), "Ctrl+Shift+Space"), false);
  assert.equal(matches(ev("Dead", { ctrlKey: true, code: "Backquote" }), "Ctrl+Backtick"), true);
  assert.equal(matches(ev("&", { ctrlKey: true, code: "Digit1" }), "Ctrl+1"), true);
});

test("labels", () => {
  assert.equal(keyLabel("ctrl"), "Ctrl");
  assert.equal(keyLabel("k"), "K");
  assert.equal(keyLabel("Backtick"), "`");
});

test("settings style names: Slash, arrows by short name", () => {
  assert.equal(matches(ev("/", { ctrlKey: true, code: "Slash" }), "Ctrl+Slash"), true);
  assert.equal(matches(ev("ArrowLeft", { altKey: true }), "Alt+Left"), true);
  assert.equal(matches(ev("ArrowRight", { altKey: true }), "Alt+Left"), false);
  assert.equal(matches(ev(".", { ctrlKey: true }), "Ctrl+."), true);
});
