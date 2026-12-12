import { test } from "node:test";
import assert from "node:assert/strict";
import { blockReason, cleanTitle, deleteWords, liveTrash, markMap, pinFirst, purgeWords, sortSessions, titleOf, type Mark } from "./manage.logic.ts";

const DAY = 86_400_000;
const s = (id: string, title = id) => ({ session_id: id, title, updated_ms: 0 });
const m = (id: string, x: Partial<Mark>): Mark => ({ session_id: id, title: null, pinned: false, archived: false, ...x });

test("a custom title wins over the chat's own title, an empty one does not", () => {
  const marks = markMap([m("a", { title: "Checkout flow" }), m("b", { title: "  " })]);
  assert.equal(titleOf("a", "Fix the bug", marks), "Checkout flow");
  assert.equal(titleOf("b", "Fix the bug", marks), "Fix the bug");
  assert.equal(titleOf(null, "New chat", marks), "New chat");
});

test("titles are one line, trimmed, at most 200 characters; empty clears", () => {
  assert.equal(cleanTitle("  Checkout \n flow "), "Checkout flow");
  assert.equal(cleanTitle("   "), null);
  assert.equal(cleanTitle("x".repeat(250))?.length, 200);
});

test("sessions: deleted are hidden, archived go to their group, pinned first, custom titles applied", () => {
  const list = [s("1"), s("2"), s("3"), s("4"), s("5")];
  const marks = markMap([m("2", { pinned: true, title: "Pinned one" }), m("3", { archived: true }), m("4", { archived: true, pinned: true })]);
  const out = sortSessions(list, marks, new Set(["5"]));
  assert.deepEqual(out.pinned.map((x) => x.title), ["Pinned one"]);
  assert.deepEqual(out.rest.map((x) => x.session_id), ["1"]);
  assert.deepEqual(out.archived.map((x) => x.session_id), ["3", "4"], "archived wins over pinned");
  assert.equal(list[1].title, "2", "the input list is not changed");
});

test("open chats: pinned move to the top, order kept otherwise", () => {
  const tabs = [{ sessionId: "a" }, { sessionId: null }, { sessionId: "b" }];
  assert.deepEqual(pinFirst(tabs, markMap([m("b", { pinned: true })])).map((t) => t.sessionId), ["b", "a", null]);
  assert.equal(pinFirst(tabs, {}), tabs);
});

test("recently deleted: days left and only items inside their 7 days", () => {
  const now = 100 * DAY;
  assert.equal(purgeWords(now + 6.5 * DAY, now), "6 days left");
  assert.equal(purgeWords(now + 1.2 * DAY, now), "1 day left");
  assert.equal(purgeWords(now + 3600_000, now), "less than a day left");
  const t = (id: string, deleted: number) => ({ id, session_id: id, title: id, account_id: "claude-default", project: "p", deleted_ms: deleted, purge_ms: deleted + 7 * DAY });
  assert.deepEqual(liveTrash([t("old", now - 8 * DAY), t("a", now - 2 * DAY), t("b", now - DAY)], now).map((x) => x.id), ["b", "a"]);
});

test("a running or unsaved chat cannot be deleted, with the reason in plain words", () => {
  assert.match(blockReason({ sessionId: null, running: false }) ?? "", /not saved/);
  assert.match(blockReason({ sessionId: "a", running: true }) ?? "", /running/);
  assert.match(blockReason({ sessionId: "a", running: false, jobLive: true }) ?? "", /running/);
  assert.equal(blockReason({ sessionId: "a", running: false }), null);
});

test("the delete confirmation names the chat and says it can be put back", () => {
  const w = deleteWords("Checkout flow");
  assert.equal(w.title, "Delete “Checkout flow”?");
  assert.match(w.body, /7 days/);
  assert.ok(deleteWords("x".repeat(80)).title.length <= 70, "a long name is cut to 60 characters");
});
