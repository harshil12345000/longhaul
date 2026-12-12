import { test } from "node:test";
import assert from "node:assert/strict";
import { accountForStart, isNotSignedInError, shownAccount, signInWarning, statusStale, withStatus } from "./accounts.gate.logic.ts";
import type { AccountLike } from "./accounts.logic.ts";

const list: AccountLike[] = [
  { id: "claude-default", kind: "claude", label: "Default", signed_in: true },
  { id: "codex-default", kind: "codex", label: "Default", signed_in: true },
  { id: "claude-work", kind: "claude", label: "work", signed_in: false },
  { id: "claude-personal", kind: "claude", label: "personal", signed_in: false },
];

test("two new chats in the same project each start on their OWN pick (the owner's bug: the last pick won for both)", () => {
  const shared = { project: null, last: "claude-personal" };
  assert.equal(accountForStart(list, { own: "claude-work", ...shared }, false), "claude-work");
  assert.equal(accountForStart(list, { own: "claude-default", ...shared }, false), "claude-default");
  assert.equal(accountForStart(list, { own: "claude-personal", ...shared }, false), "claude-personal");
});

test("a start always names an account: project default, last used, else the default login", () => {
  assert.equal(accountForStart(list, { project: "claude-work", last: "claude-personal" }, false), "claude-work");
  assert.equal(accountForStart(list, { project: "claude-gone", last: "claude-personal" }, false), "claude-personal");
  assert.equal(accountForStart(list, {}, false), "claude-default");
  assert.equal(accountForStart([], { last: "claude-work" }, false), "claude-default", "an unloaded list never picks a remembered id it cannot check");
  assert.equal(accountForStart(list, { last: "codex-default" }, false), "claude-default", "a Codex account never starts a Claude chat");
});

test("a chat's own pick is sent even when it vanished, so the backend refuses in words instead of falling back", () => {
  assert.equal(accountForStart(list, { own: "claude-removed", last: "claude-work" }, false), "claude-removed");
});

test("a resumed session runs where its transcript lives: its remembered account, else the default login", () => {
  assert.equal(accountForStart(list, { session: "claude-work", project: "claude-personal" }, true), "claude-work");
  assert.equal(accountForStart(list, { project: "claude-personal", last: "claude-personal" }, true), "claude-default");
  assert.equal(accountForStart(list, { own: "claude-personal", session: "claude-work" }, true), "claude-personal", "opened from another account's history");
});

test("the CLI's answer replaces the quick check from when the list was loaded (it said Not signed in after a sign in)", () => {
  const merged = withStatus(list, { "claude-work": { signed_in: true } });
  assert.equal(merged.find((a) => a.id === "claude-work")?.signed_in, true);
  assert.equal(merged.find((a) => a.id === "claude-personal")?.signed_in, false, "unknown stays as listed");
  assert.equal(merged[0], list[0], "unchanged rows keep their identity");
});

test("the pill names the account the process really runs on once started", () => {
  assert.equal(shownAccount("claude-default", "claude-work"), "claude-default");
  assert.equal(shownAccount(null, "claude-work"), "claude-work");
});

test("the header warns only for a signed out account, in plain words, and never promises a fallback", () => {
  const w = signInWarning(list[3], false);
  assert.ok(w?.startsWith("Claude · personal is not signed in."));
  assert.match(w!, /never switches it to another account/);
  assert.equal(signInWarning(list[2], true), null);
  assert.equal(signInWarning(list[2], null), null, "unknown is not a warning");
  assert.equal(signInWarning(null, false), null);
});

test("the backend refusal is recognised; other errors are not", () => {
  assert.ok(isNotSignedInError("Claude · personal is not signed in, so this chat did not start. It will not use another account instead. Sign in to it, then send again."));
  assert.ok(!isNotSignedInError("Claude Code could not start: boom"));
  assert.ok(!isNotSignedInError(null));
});

test("status is asked again only when never asked or old", () => {
  assert.ok(statusStale(undefined, 1000, 500));
  assert.ok(!statusStale(800, 1000, 500));
  assert.ok(statusStale(400, 1000, 500));
});
