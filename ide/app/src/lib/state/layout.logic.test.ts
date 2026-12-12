import { test } from "node:test";
import assert from "node:assert/strict";
import {
  PANEL_TABS, applyOrder, dropSlot, emptyLayout, hide, isUnread, moveTo, movedWords, parseLayout, reorder, show, shownTabs, sortChats, step, unreadCount, unreadIds,
} from "./layout.logic.ts";

const id = (x: string) => x;

test("applyOrder puts known ids in the saved order and ignores stale ids", () => {
  assert.deepEqual(applyOrder(["a", "b", "c"], id, ["c", "gone", "a", "b"]), ["c", "a", "b"]);
  assert.deepEqual(applyOrder(["a", "b"], id, undefined), ["a", "b"]);
  assert.deepEqual(applyOrder(["a", "b"], id, []), ["a", "b"]);
});

test("new ids go to the end for tabs and to the start for chats, keeping their own order", () => {
  assert.deepEqual(applyOrder(["new1", "a", "new2", "b"], id, ["b", "a"], "end"), ["b", "a", "new1", "new2"]);
  assert.deepEqual(applyOrder(["new1", "a", "new2", "b"], id, ["b", "a"], "start"), ["new1", "new2", "b", "a"]);
});

test("moveTo moves and clamps; an unknown id changes nothing", () => {
  assert.deepEqual(moveTo(["a", "b", "c", "d"], "a", 2), ["b", "c", "a", "d"]);
  assert.deepEqual(moveTo(["a", "b", "c", "d"], "d", 0), ["d", "a", "b", "c"]);
  assert.deepEqual(moveTo(["a", "b"], "a", 99), ["b", "a"]);
  assert.deepEqual(moveTo(["a", "b"], "a", -3), ["a", "b"]);
  assert.deepEqual(moveTo(["a", "b"], "x", 0), ["a", "b"]);
});

test("reorder keeps ids that are not shown after the shown list", () => {
  assert.deepEqual(reorder(["x", "b", "a", "y"], ["a", "b", "c"], "c", 0), ["c", "a", "b", "x", "y"]);
  assert.deepEqual(reorder(undefined, ["a", "b"], "b", 0), ["b", "a"]);
});

test("step moves one place and stops at the edges", () => {
  assert.equal(step(["a", "b", "c"], "b", -1), 0);
  assert.equal(step(["a", "b", "c"], "b", 1), 2);
  assert.equal(step(["a", "b", "c"], "a", -1), null);
  assert.equal(step(["a", "b", "c"], "c", 1), null);
  assert.equal(step(["a"], "z", 1), null);
});

test("dropSlot finds the line between rows and the final index", () => {
  const mids = [10, 30, 50, 70]; // four rows 20 px tall
  assert.deepEqual(dropSlot(mids, 5, 2), { slot: 0, to: 0 });
  assert.deepEqual(dropSlot(mids, 45, 0), { slot: 2, to: 1 }, "dragging down: the row leaves its old place first");
  assert.deepEqual(dropSlot(mids, 99, 0), { slot: 4, to: 3 });
  assert.deepEqual(dropSlot(mids, 35, 1), { slot: 2, to: 1 }, "just below itself: no change");
  assert.deepEqual(dropSlot(mids, 25, 1), { slot: 1, to: 1 }, "just above itself: no change");
});

test("moved words for screen readers count from one", () => {
  assert.equal(movedWords("Preview", 1, 5), "Moved Preview to position 2 of 5");
});

test("hide keeps locked ids and the last shown one; show brings an id back", () => {
  const all = ["a", "b", "c"];
  assert.deepEqual(hide([], "b", all), ["b"]);
  assert.deepEqual(hide(["b"], "b", all), ["b"], "hiding twice changes nothing");
  assert.deepEqual(hide([], "chat", ["chat", "x"], ["chat"]), [], "a locked id cannot be hidden");
  assert.deepEqual(hide(["a", "b"], "c", all), ["a", "b"], "the last shown one stays");
  assert.deepEqual(show(["a", "b"], "a"), ["b"]);
});

test("shownTabs leaves hidden tabs out except the one the chat opened", () => {
  const tabs = ["changes", "files", "terminal", "preview"];
  assert.deepEqual(shownTabs(tabs, id, ["preview", "changes", "files", "terminal"], ["terminal"]), ["preview", "changes", "files"]);
  assert.deepEqual(shownTabs(tabs, id, ["preview"], ["terminal"], "terminal"), ["preview", "changes", "files", "terminal"]);
  assert.deepEqual(shownTabs(["job", ...tabs], id, [...PANEL_TABS], []), ["job", "changes", "files", "terminal", "preview"], "the default order has Job first");
});

test("sortChats: recent keeps the list, name sorts, manual uses the saved order with new chats on top", () => {
  const items = [{ id: "1", n: "beta" }, { id: "2", n: "Alpha" }, { id: "3", n: "gamma 10" }, { id: "4", n: "gamma 9" }];
  const ids = (l: typeof items) => l.map((x) => x.id);
  assert.deepEqual(ids(sortChats(items, (x) => x.id, (x) => x.n, "recent", ["4"])), ["1", "2", "3", "4"]);
  assert.deepEqual(ids(sortChats(items, (x) => x.id, (x) => x.n, undefined, undefined)), ["1", "2", "3", "4"]);
  assert.deepEqual(ids(sortChats(items, (x) => x.id, (x) => x.n, "name", undefined)), ["2", "1", "4", "3"]);
  assert.deepEqual(ids(sortChats(items, (x) => x.id, (x) => x.n, "manual", ["3", "1"])), ["2", "4", "3", "1"]);
});

test("parseLayout survives damage and keeps forward compatible ids", () => {
  assert.deepEqual(parseLayout(null), emptyLayout());
  assert.deepEqual(parseLayout("{nope"), emptyLayout());
  assert.deepEqual(parseLayout("[1,2]"), emptyLayout());
  const l = parseLayout(JSON.stringify({
    v: 1, projects: ["p2", "p1", "p1", 5], chats: { p1: ["s2", "s1"], p2: "bad" }, sort: { p1: "manual", p2: "weird" },
    panelTabs: ["preview", "future-tab", "changes"], panelHidden: ["terminal"], rail: [], railHidden: ["chat", "memory", "settings"], extra: true,
  }));
  assert.deepEqual(l.projects, ["p2", "p1"], "duplicates and non strings dropped");
  assert.deepEqual(l.chats, { p1: ["s2", "s1"] });
  assert.deepEqual(l.sort, { p1: "manual" });
  assert.deepEqual(l.panelTabs, ["preview", "future-tab", "changes"], "an unknown tab id is kept for later");
  assert.deepEqual(l.panelHidden, ["terminal"]);
  assert.deepEqual(l.rail, emptyLayout().rail, "an empty rail order falls back to the default");
  assert.deepEqual(l.railHidden, ["memory"], "Chats and Settings can never be hidden");
  // A saved order that does not know a new tab: it is appended.
  assert.deepEqual(shownTabs(["job", "changes", "files", "terminal", "preview", "team"], id, l.panelTabs, l.panelHidden), ["preview", "changes", "job", "files", "team"]);
});

test("unread: a tab flag or a saved mark shows the dot", () => {
  const marks = { s1: { unread: true }, s2: { unread: false } };
  assert.equal(isUnread("s1", false, marks), true);
  assert.equal(isUnread("s2", false, marks), false);
  assert.equal(isUnread(null, true, marks), true, "a chat not saved yet uses its own flag");
  assert.equal(isUnread("s3", false, marks), false);
});

test("unread count leaves out archived and deleted chats and counts each chat once", () => {
  const marks = { s1: { unread: true }, s2: { unread: true, archived: true }, s3: { unread: true }, s4: { unread: false } };
  const tabs = [{ sessionId: "s1", unread: true }, { sessionId: null, unread: true }, { sessionId: "s4", unread: true }, { sessionId: "s2", unread: true }];
  assert.equal(unreadCount(marks, new Set(["s3"]), tabs), 3, "s1 once, the unsaved tab, s4 from its tab flag");
  assert.deepEqual(unreadIds(["s1", "s2", "s4", "s9"], marks), ["s1", "s2"]);
});
