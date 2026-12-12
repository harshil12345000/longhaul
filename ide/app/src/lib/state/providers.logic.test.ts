import { test } from "node:test";
import assert from "node:assert/strict";
import {
  addProvider, customStatus, defaultState, enableEverywhere, enabledProviders, isEnabled, normalize, removeProvider, rolesOf, setDefaultModel,
  setEnabled, setEnabledIn, setRole, slug, typeLabel, uniqueId, usageLeft,
} from "./providers.logic.ts";
import type { ProviderEntry } from "./providers.logic.ts";

const api = (name: string): ProviderEntry => ({
  id: "x", type: "api", name, enabled: true, offIn: [], defaultModel: "m1", models: [{ id: "m1", label: "m1" }],
  api: { baseUrl: "https://example.test/v1", keyEnv: "EXAMPLE_API_KEY" },
});

test("a first run has Claude Code and Codex, with Claude Code for new chats", () => {
  const s = defaultState();
  assert.deepEqual(s.providers.map((p) => p.id), ["claude", "codex"]);
  assert.equal(s.roles.chat, "claude");
  assert.deepEqual(normalize(null), s);
  assert.deepEqual(normalize({ nope: 1 }), s);
});

test("ids are slugs and stay unique", () => {
  assert.equal(slug("Team Llama 3!"), "team-llama-3");
  assert.equal(slug("***"), "agent");
  assert.equal(slug("x".repeat(60)).length <= 32, true);
  const a = addProvider(defaultState(), api("Team Llama"));
  const b = addProvider(a.state, api("Team Llama"));
  assert.equal(a.entry.id, "team-llama");
  assert.equal(b.entry.id, "team-llama-2");
  assert.equal(uniqueId(b.state.providers, "team-llama"), "team-llama-3");
});

test("a built in kind is never added twice", () => {
  const s = defaultState();
  const again = addProvider(s, { ...s.providers[0], id: "whatever" });
  assert.equal(again.state, s);
  assert.equal(again.entry.id, "claude");
  const gone = removeProvider(s, "codex");
  const back = addProvider(gone, s.providers[1]);
  assert.deepEqual(back.state.providers.map((p) => p.id), ["claude", "codex"]);
});

test("removing a provider clears its roles", () => {
  let s = addProvider(defaultState(), api("Team Llama")).state;
  s = setRole(s, "planner", "team-llama");
  s = setRole(s, "builder", "team-llama");
  assert.deepEqual(rolesOf(s, "team-llama"), ["planner", "builder"]);
  s = removeProvider(s, "team-llama");
  assert.equal(s.providers.length, 2);
  assert.equal(s.roles.planner, undefined);
  assert.equal(s.roles.chat, "claude");
});

test("enabled everywhere, off everywhere, off in one project", () => {
  let s = defaultState();
  assert.equal(isEnabled(s, "claude", "p1"), true);
  s = setEnabledIn(s, "claude", "p1", false);
  assert.equal(isEnabled(s, "claude", "p1"), false);
  assert.equal(isEnabled(s, "claude", "p2"), true);
  assert.equal(isEnabled(s, "claude"), true, "without a project it is enabled");
  s = setEnabledIn(s, "claude", "p1", false);
  assert.deepEqual(s.providers[0].offIn, ["p1"], "no duplicates");
  s = setEnabledIn(s, "claude", "p1", true);
  assert.deepEqual(s.providers[0].offIn, []);
  s = setEnabled(s, "codex", false);
  assert.deepEqual(enabledProviders(s, "p2").map((p) => p.id), ["claude"]);
  s = enableEverywhere(setEnabledIn(s, "claude", "p9", false), "claude");
  assert.deepEqual(s.providers[0].offIn, []);
  assert.equal(isEnabled(s, "nope"), false);
});

test("role defaults can be set and cleared", () => {
  let s = setRole(defaultState(), "reviewer", "codex");
  assert.equal(s.roles.reviewer, "codex");
  s = setRole(s, "reviewer", null);
  assert.equal(s.roles.reviewer, undefined);
});

test("default model and saved state survive a round trip", () => {
  let s = addProvider(defaultState(), api("Team Llama")).state;
  s = setDefaultModel(s, "claude", "opus");
  s = setRole(s, "judge", "team-llama");
  const back = normalize(JSON.parse(JSON.stringify(s)));
  assert.deepEqual(back, s);
  assert.equal(back.providers[0].defaultModel, "opus");
});

test("normalize drops bad entries, duplicates and roles that point nowhere, and never invents a key", () => {
  const bad = normalize({
    providers: [
      { id: "claude", type: "claude" },
      { id: "claude", type: "claude", name: "dup" },
      { id: "x", type: "api" },
      { id: "y", type: "cli", cli: { command: "mycli", promptVia: "arg" } },
      { id: "z", type: "api", api: { baseUrl: "https://a.test", keyEnv: "A_KEY", apiKey: "sk-secret" } },
      "junk",
      { id: "", type: "cli" },
      { id: "w", type: "nope" },
    ],
    roles: { chat: "claude", planner: "ghost", nonsense: "claude" },
  });
  assert.deepEqual(bad.providers.map((p) => p.id), ["claude", "y", "z"]);
  assert.equal(bad.providers[1].cli?.promptVia, "arg");
  assert.equal(bad.providers[1].cli?.cwd, "project");
  assert.equal(JSON.stringify(bad).includes("sk-secret"), false, "only the variable name is kept");
  assert.deepEqual(bad.roles, { chat: "claude" });
  assert.equal(bad.providers[0].models.length, 4, "a built in entry gets its models back");
});

test("usage left reads the tightest window and says whether it is a guess", () => {
  assert.equal(usageLeft([]), null);
  assert.equal(usageLeft([{ utilization: null, resets_at: null, source: "observed" }]), null);
  const u = usageLeft([
    { utilization: 0.41, resets_at: 5, source: "observed" },
    { utilization: 0.62, resets_at: 9, source: "estimated" },
  ]);
  assert.equal(u?.estimated, true);
  assert.equal(u?.resetsAt, 9);
  assert.ok(Math.abs((u?.left ?? 0) - 0.38) < 1e-9);
  assert.equal(usageLeft([{ utilization: 1.4, resets_at: null, source: "observed" }])?.left, 0);
});

test("status of a provider Longhaul cannot detect comes from its last test", () => {
  const e = api("A");
  assert.equal(customStatus(e).words, "Not tested");
  assert.equal(customStatus({ ...e, lastTest: { ok: true, at: 1 } }).words, "Ready");
  assert.equal(customStatus({ ...e, lastTest: { ok: false, at: 1, message: "no" } }).words, "Test failed");
  assert.equal(typeLabel("cli"), "Command line agent");
});
