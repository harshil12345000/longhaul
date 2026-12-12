import { test } from "node:test";
import assert from "node:assert/strict";
import { needsFolderCheck, planOpenChat, samePath } from "./openChat.logic.ts";

const tabs = [{ key: "chat-1", sessionId: "s-open", resumeId: null }];
const projects = [
  { id: "c:/dev/tideline", path: "C:/dev/tideline", sessions: ["s-past"] },
  { id: "c:/dev/site", path: "C:/dev/site", sessions: [] },
];

test("an open chat is shown, whatever else the request says", () => {
  assert.deepEqual(planOpenChat({ id: "s-open", project: "D:/elsewhere", account: "work" }, tabs, projects, null), { kind: "tab", key: "chat-1" });
  assert.deepEqual(planOpenChat({ id: "chat-1" }, tabs, projects, null), { kind: "tab", key: "chat-1" });
  assert.equal(needsFolderCheck({ id: "s-open", project: "D:/elsewhere" }, tabs, projects), false);
});

test("a session of a listed project opens there, matched by path", () => {
  assert.deepEqual(planOpenChat({ id: "s-new", project: "c:\\dev\\site\\" }, tabs, projects, null), { kind: "session", projectId: "c:/dev/site", path: "C:/dev/site", account: null });
  assert.deepEqual(planOpenChat({ id: "s-past" }, tabs, projects, null), { kind: "session", projectId: "c:/dev/tideline", path: "C:/dev/tideline", account: null }, "no project: the list that has the session");
  assert.equal(needsFolderCheck({ id: "s-new", project: "C:/dev/site" }, tabs, projects), false);
});

test("an unlisted project is added only when its folder exists", () => {
  const d = { id: "s-x", project: "D:/work/habit-bench" };
  assert.equal(needsFolderCheck(d, tabs, projects), true);
  assert.deepEqual(planOpenChat(d, tabs, projects, true), { kind: "session", projectId: null, path: "D:/work/habit-bench", account: null });
  assert.deepEqual(planOpenChat(d, tabs, projects, false), { kind: "missing-folder", path: "D:/work/habit-bench" });
});

test("another account rides along; the default login needs none", () => {
  assert.equal((planOpenChat({ id: "s-past", account: "work" }, tabs, projects, null) as { account: string | null }).account, "work");
  assert.equal((planOpenChat({ id: "s-past", account: "claude-default" }, tabs, projects, null) as { account: string | null }).account, null);
  assert.equal((planOpenChat({ id: "s-y", project: "D:/new", account: "work" }, tabs, projects, true) as { account: string | null }).account, "work");
});

test("nothing to go on is unknown", () => {
  assert.deepEqual(planOpenChat({ id: "s-none" }, tabs, projects, null), { kind: "unknown" });
  assert.deepEqual(planOpenChat({}, tabs, projects, null), { kind: "unknown" });
  assert.equal(samePath("C:\\A\\b\\", "c:/a/B"), true);
});
