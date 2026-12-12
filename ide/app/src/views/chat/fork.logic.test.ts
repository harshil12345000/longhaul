import { test } from "node:test";
import assert from "node:assert/strict";
import type { Item } from "./chat.logic.ts";
import { checkpointOf, forkBlocked, forkItems, forkPoint, forkToast, forkWords, forkable, promptsIn } from "./fork.logic.ts";

const u = (key: string, text: string): Item => ({ kind: "user", key, text, images: 0, echoed: true });
const a = (key: string): Item => ({ kind: "assistant", key, messageId: key, parts: [{ kind: "text", text: "ok" }], streaming: false, model: "m" });
const items: Item[] = [u("u1", "Add a login page"), a("a1"), u("u2", "Make it blue"), a("a2"), u("u3", "Make  it\nblue"), a("a3")];

test("a fork point is the message's text and which occurrence of it it is", () => {
  assert.deepEqual(forkPoint(items, "u1"), { text: "Add a login page", occurrence: 0 });
  assert.deepEqual(forkPoint(items, "u2"), { text: "Make it blue", occurrence: 0 });
  assert.deepEqual(forkPoint(items, "u3"), { text: "Make  it\nblue", occurrence: 1 }, "white space does not tell two messages apart");
  assert.equal(forkPoint(items, "a1"), null, "only your own messages");
  assert.equal(forkPoint(items, "nope"), null);
  assert.equal(forkPoint([u("s", "/compact")], "s"), null, "slash commands are not fork points");
});

test("slash commands and the stop notice are not forkable", () => {
  assert.equal(forkable("Fix the bug"), true);
  assert.equal(forkable("/compact"), false);
  assert.equal(forkable("[Request interrupted by user]"), false);
  assert.equal(forkable("   "), false);
});

test("the new chat starts with the rows before the message (rewind) or through its reply (fork)", () => {
  assert.deepEqual(forkItems(items, "u2", "rewind").map((x) => x.key), ["u1", "a1"]);
  assert.deepEqual(forkItems(items, "u2", "fork").map((x) => x.key), ["u1", "a1", "u2", "a2"]);
  assert.deepEqual(forkItems(items, "u3", "fork").map((x) => x.key), items.map((x) => x.key), "the last turn keeps everything");
  assert.deepEqual(forkItems(items, "nope", "fork"), []);
  assert.equal(promptsIn(forkItems(items, "u3", "rewind")), 2);
});

test("the actions say why they are off", () => {
  assert.equal(forkBlocked({ running: false, jobLive: false, hasSession: true }), null);
  assert.match(forkBlocked({ running: true, jobLive: false, hasSession: true })!, /reply to finish/);
  assert.match(forkBlocked({ running: true, jobLive: true, hasSession: true })!, /long-horizon job/, "a working job wins");
  assert.match(forkBlocked({ running: false, jobLive: false, hasSession: false })!, /no saved conversation/);
});

test("the dialog states exactly what happens", () => {
  const f = forkWords("fork", false, null);
  assert.match(f.body, /up to and including this message/);
  assert.match(f.body, /Nothing is deleted and no files change/);
  assert.equal(f.confirm, "Fork from here");
  const r = forkWords("rewind", false, null);
  assert.match(r.body, /just before this message/);
  assert.match(r.body, /Your files stay as they are now/);
  assert.equal(r.confirm, "Rewind to here");
  const two = forkWords("rewind", true, 2);
  assert.match(two.body, /2 files go back to how they were before this message/);
  assert.equal(two.confirm, "Rewind and put 2 files back");
  assert.match(forkWords("rewind", true, 1).body, /1 file goes back to how it was/);
  assert.match(forkWords("rewind", true, 0).body, /No files changed/);
  assert.equal(forkWords("rewind", true, 0).confirm, "Rewind to here");
});

test("the toast names what changed", () => {
  assert.match(forkToast("rewind", 0).description, /Change the message and send it/);
  assert.match(forkToast("rewind", 3).description, /3 files are back/);
  assert.equal(forkToast("fork", 0).title, "Forked into a new chat");
});

test("a checkpoint event belongs to the latest message you sent", () => {
  const json = JSON.stringify({ type: "checkpoint", turn_id: "t-9" });
  assert.deepEqual(checkpointOf(items, json), { userKey: "u3", turnId: "t-9" });
  assert.equal(checkpointOf(items, JSON.stringify({ type: "other" })), null);
  assert.equal(checkpointOf(items, "{broken"), null);
  assert.equal(checkpointOf([a("x")], json), null);
});
