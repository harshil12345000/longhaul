import { test } from "node:test";
import assert from "node:assert/strict";
import { accountLabel, accountTitle, emailWords, choicesFor, continueChoices, labelError, pickAccount, showAccounts, signInWords } from "./accounts.logic.ts";
import type { AccountLike } from "./accounts.logic.ts";

const list: AccountLike[] = [
  { id: "claude-default", kind: "claude", label: "Default", signed_in: true },
  { id: "codex-default", kind: "codex", label: "Default", signed_in: true },
  { id: "claude-work", kind: "claude", label: "work", signed_in: true },
  { id: "claude-personal", kind: "claude", label: "personal", signed_in: false },
];

test("labels read like the pill: provider then account", () => {
  assert.equal(accountLabel(list[2]), "Claude · work");
  assert.equal(accountLabel(list[1]), "Codex · Default");
});

test("accounts show only when there are two or more", () => {
  assert.equal(showAccounts(list), true);
  assert.equal(showAccounts([list[0]]), false);
  assert.equal(showAccounts([]), false);
});

test("the picker lists only the providers the chat may use", () => {
  assert.deepEqual(choicesFor(list, ["claude"]).map((a) => a.id), ["claude-default", "claude-work", "claude-personal"]);
});

test("a chat starts on its own account, then the session's, the project's, the last used, else the default login", () => {
  assert.equal(pickAccount(list, "claude", { chat: "claude-work", project: "claude-personal" }), "claude-work");
  assert.equal(pickAccount(list, "claude", { session: "claude-personal", project: "claude-work" }), "claude-personal");
  assert.equal(pickAccount(list, "claude", { project: "claude-work", last: "claude-personal" }), "claude-work");
  assert.equal(pickAccount(list, "claude", { last: "claude-personal" }), "claude-personal");
  assert.equal(pickAccount(list, "claude", {}), null);
  assert.equal(pickAccount(list, "claude", { chat: "claude-gone", project: "codex-default" }), null, "removed ids and other providers are skipped");
});

test("continue on offers the other accounts of the same provider, signed in first", () => {
  assert.deepEqual(continueChoices(list, "claude-personal").map((a) => a.id), ["claude-default", "claude-work"]);
  assert.deepEqual(continueChoices(list, null).map((a) => a.id), ["claude-work", "claude-personal"]);
  assert.deepEqual(continueChoices(list, "codex-default"), []);
});

test("names follow the backend rule", () => {
  assert.equal(labelError(list, "claude", "  "), "Give the account a name.");
  assert.match(labelError(list, "claude", "x".repeat(41)) ?? "", /40/);
  assert.match(labelError(list, "claude", "Default") ?? "", /Default/);
  assert.match(labelError(list, "claude", "WORK") ?? "", /already/);
  assert.equal(labelError(list, "codex", "work"), null, "the same name on another provider is fine");
  assert.equal(labelError(list, "claude", "work", "claude-work"), null, "renaming to its own name");
});

test("sign in words", () => {
  assert.equal(signInWords(true), "Signed in");
  assert.equal(signInWords(false), "Not signed in");
  assert.equal(signInWords(null), "Sign in unknown");
});

test("the email shows when known; the placeholder only under advanced detail and never for a signed out account", () => {
  assert.equal(emailWords("jane@example.com", true, false), "jane@example.com");
  assert.equal(emailWords("  a@example.com ", true, true), "a@example.com");
  assert.equal(emailWords(null, true, false), null);
  assert.equal(emailWords(undefined, null, false), null);
  assert.equal(emailWords(null, true, true), "Email not available");
  assert.equal(emailWords("", null, true), "Email not available");
  assert.equal(emailWords(null, false, true), null, "signed out: there is no email to wait for");
});

test("the picker tooltip adds the email to the label", () => {
  assert.equal(accountTitle(list[2], "b@example.com"), "Claude · work · b@example.com");
  assert.equal(accountTitle(list[2], null), "Claude · work");
  assert.equal(accountTitle(list[2], "  "), "Claude · work");
});
