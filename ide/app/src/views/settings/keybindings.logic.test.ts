import { test } from "node:test";
import assert from "node:assert/strict";
import { DEFAULT_KEYBINDINGS } from "./defaults.ts";
import { actionLabel, canonical, capture, findConflict, resetAllPatch, rowsFor, sameCombo } from "./keybindings.logic.ts";

const ev = (code: string, key: string, mods: Partial<{ ctrlKey: boolean; shiftKey: boolean; altKey: boolean; metaKey: boolean }> = {}) => ({
  code, key, ctrlKey: false, shiftKey: false, altKey: false, metaKey: false, ...mods,
});

test("a modifier alone only reports what is held", () => {
  assert.deepEqual(capture(ev("ControlLeft", "Control", { ctrlKey: true })), { kind: "held", mods: ["Ctrl"] });
  assert.deepEqual(capture(ev("AltLeft", "Alt", { ctrlKey: true, altKey: true })), { kind: "held", mods: ["Ctrl", "Alt"] });
});

test("keys are spelled the way the settings store spells them", () => {
  assert.deepEqual(capture(ev("KeyJ", "j", { ctrlKey: true, altKey: true })), { kind: "combo", combo: "Ctrl+Alt+J" });
  assert.deepEqual(capture(ev("Backquote", "`", { ctrlKey: true })), { kind: "combo", combo: "Ctrl+Backtick" });
  assert.deepEqual(capture(ev("Slash", "/", { ctrlKey: true })), { kind: "combo", combo: "Ctrl+Slash" });
  assert.deepEqual(capture(ev("Period", ".", { ctrlKey: true })), { kind: "combo", combo: "Ctrl+." });
  assert.deepEqual(capture(ev("ArrowLeft", "ArrowLeft", { altKey: true })), { kind: "combo", combo: "Alt+Left" });
  assert.deepEqual(capture(ev("Digit1", "!", { ctrlKey: true, shiftKey: true })), { kind: "combo", combo: "Ctrl+Shift+1" });
  assert.deepEqual(capture(ev("F5", "F5")), { kind: "combo", combo: "F5" });
});

test("escape cancels, backspace clears, only with no modifier", () => {
  assert.deepEqual(capture(ev("Escape", "Escape")), { kind: "cancel" });
  assert.deepEqual(capture(ev("Backspace", "Backspace")), { kind: "clear" });
  assert.deepEqual(capture(ev("Delete", "Delete")), { kind: "clear" });
  assert.equal(capture(ev("Backspace", "Backspace", { ctrlKey: true })).kind, "combo");
});

test("a shortcut that would hijack typing or Windows is refused with a reason", () => {
  const bare = capture(ev("KeyA", "a"));
  assert.equal(bare.kind, "invalid");
  assert.match(bare.kind === "invalid" ? bare.reason : "", /Ctrl or Alt/);
  assert.equal(capture(ev("KeyA", "A", { shiftKey: true })).kind, "invalid");
  const copy = capture(ev("KeyC", "c", { ctrlKey: true }));
  assert.equal(copy.kind, "invalid");
  assert.match(copy.kind === "invalid" ? copy.reason : "", /text field/);
  assert.equal(capture(ev("F4", "F4", { altKey: true })).kind, "invalid");
  assert.equal(capture(ev("KeyE", "e", { metaKey: true })).kind, "invalid");
  assert.equal(capture(ev("MediaPlayPause", "MediaPlayPause", { ctrlKey: true })).kind, "invalid");
});

test("every spelling of a combo compares equal", () => {
  assert.equal(canonical("Ctrl+/"), canonical("ctrl+slash"));
  assert.equal(canonical("Alt+Ctrl+B"), canonical("Ctrl+Alt+B"));
  assert.equal(canonical("Ctrl+`"), canonical("Ctrl+Backtick"));
  assert.equal(canonical("Alt+ArrowLeft"), canonical("Alt+Left"));
  assert.equal(sameCombo("Ctrl+K", "ctrl+k"), true);
  assert.equal(sameCombo("", ""), false);
  assert.equal(sameCombo("Ctrl+K", "Ctrl+J"), false);
});

test("conflicts name the other action and ignore the same one", () => {
  const c = findConflict(DEFAULT_KEYBINDINGS, "sidebar.toggle", "Ctrl+K");
  assert.equal(c?.action, "palette.open");
  assert.equal(findConflict(DEFAULT_KEYBINDINGS, "palette.open", "Ctrl+K"), undefined);
  assert.equal(findConflict(DEFAULT_KEYBINDINGS, "sidebar.toggle", "Ctrl+Alt+J"), undefined);
  assert.equal(findConflict(DEFAULT_KEYBINDINGS, "sidebar.toggle", "ctrl+slash")?.action, "shortcuts.open");
});

test("rows list every known action, mark changes, and keep unknown actions", () => {
  const bindings = [
    { action: "palette.open", keys: "Ctrl+J" },
    { action: "file.save", keys: "" },
    { action: "plugin.thing", keys: "Ctrl+9" },
  ];
  const rows = rowsFor(bindings);
  assert.equal(rows.length, DEFAULT_KEYBINDINGS.length + 1);
  assert.equal(rows[0].action, "palette.open");
  assert.equal(rows[0].changed, true);
  assert.equal(rows.find((r) => r.action === "file.save")?.unbound, true);
  assert.equal(rows.find((r) => r.action === "file.save")?.changed, true);
  assert.equal(rows.find((r) => r.action === "view.chat")?.keys, "Ctrl+1", "an action the store did not report shows its default");
  const unknown = rows[rows.length - 1];
  assert.equal(unknown.label, "Plugin thing");
  assert.equal(unknown.changed, false);
  assert.deepEqual(resetAllPatch(bindings), [{ action: "palette.open", keys: "Ctrl+K" }, { action: "file.save", keys: "Ctrl+S" }]);
  assert.deepEqual(resetAllPatch(DEFAULT_KEYBINDINGS), []);
  assert.equal(actionLabel("palette.open"), "Open the command palette");
});
