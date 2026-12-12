import { test } from "node:test";
import assert from "node:assert/strict";
import {
  emptyForm, looksLikeSecret, parseModelNames, specForEntry, toEntry, toTestSpec, validateEnvName, validateForm, validateName,
} from "./wizard.logic.ts";

test("model names split on lines and commas and keep slashes and colons", () => {
  assert.deepEqual(parseModelNames("gpt-4o-mini\nmeta/llama-3.1:8b, gpt-4o-mini ,\n\n  qwen2.5 "), ["gpt-4o-mini", "meta/llama-3.1:8b", "qwen2.5"]);
  assert.deepEqual(parseModelNames("  "), []);
  assert.equal(parseModelNames(Array.from({ length: 40 }, (_, i) => `m${i}`).join("\n")).length, 20);
});

test("the key variable is a name, never a key", () => {
  assert.equal(validateEnvName("OPENAI_API_KEY"), null);
  assert.equal(validateEnvName("_x1"), null);
  assert.match(validateEnvName("") ?? "", /name of the environment variable/);
  assert.match(validateEnvName("my key") ?? "", /letters, digits/i);
  assert.match(validateEnvName("1ABC") ?? "", /letters, digits/i);
  assert.match(validateEnvName("sk-proj-abcdefghijklmnop1234") ?? "", /never stores keys/);
  assert.match(validateEnvName("ghp\x5fabcdefghijklmnopqrstuvwxyz0123456789") ?? "", /never stores keys/);
  assert.equal(looksLikeSecret("OPENAI_API_KEY"), false);
  assert.equal(looksLikeSecret("MY_PROVIDER_TOKEN_NAME"), false);
  assert.equal(looksLikeSecret("a8Fk2LmQ9xZ4pR7sT1vB6nC3dE5gH8jKw"), true);
});

test("names are required, short, one line and not taken", () => {
  assert.match(validateName("", []) ?? "", /Give it a name/);
  assert.match(validateName("x".repeat(41), []) ?? "", /40/);
  assert.match(validateName("a\nb", []) ?? "", /single line/);
  assert.match(validateName("team llama", ["Team Llama"]) ?? "", /already exists/);
  assert.equal(validateName("Team Llama", ["Other"]), null);
});

test("each kind asks for its own fields", () => {
  assert.deepEqual(validateForm(emptyForm("claude"), []), {});
  assert.deepEqual(validateForm(emptyForm("codex"), []), {});
  const cli = validateForm(emptyForm("cli"), []);
  assert.deepEqual(Object.keys(cli).sort(), ["command", "name"]);
  const fixed = validateForm({ ...emptyForm("cli"), name: "A", command: "a", cwd: "fixed" }, []);
  assert.match(fixed.cwdPath ?? "", /folder/);
  const flag = validateForm({ ...emptyForm("cli"), name: "A", command: "a", modelFlag: "--model x" }, []);
  assert.match(flag.modelFlag ?? "", /one word/);
  const api = validateForm(emptyForm("api"), []);
  assert.deepEqual(Object.keys(api).sort(), ["baseUrl", "keyEnv", "modelNames", "name"]);
  const ok = validateForm({ ...emptyForm("api"), name: "Local", baseUrl: "http://localhost:11434/v1", modelNames: "llama3", keyEnv: "LOCAL_KEY" }, []);
  assert.deepEqual(ok, {});
  const badUrl = validateForm({ ...emptyForm("api"), name: "Local", baseUrl: "localhost:11434", modelNames: "llama3", keyEnv: "LOCAL_KEY" }, []);
  assert.ok(badUrl.baseUrl);
});

test("the provider and the test request carry names, never a key", () => {
  const f = { ...emptyForm("api"), name: " Team Llama ", baseUrl: "https://api.example.test/v1", modelNames: "llama-3\nllama-3-70b", keyEnv: "TEAM_LLAMA_KEY" };
  const e = toEntry(f);
  assert.equal(e.type, "api");
  assert.equal(e.name, "Team Llama");
  assert.equal(e.defaultModel, "llama-3");
  assert.deepEqual(e.models.map((m) => m.id), ["llama-3", "llama-3-70b"]);
  assert.deepEqual(e.api, { baseUrl: "https://api.example.test/v1", keyEnv: "TEAM_LLAMA_KEY" });
  assert.deepEqual(toTestSpec(f), { kind: "api", name: "Team Llama", base_url: "https://api.example.test/v1", key_env: "TEAM_LLAMA_KEY", model: "llama-3" });
  assert.deepEqual(specForEntry(e), { kind: "api", name: "Team Llama", base_url: "https://api.example.test/v1", key_env: "TEAM_LLAMA_KEY", model: "llama-3" });
});

test("a command line agent keeps how it takes the prompt, where it runs and the model flag", () => {
  const f = { ...emptyForm("cli"), name: "Aider", command: "aider --yes", promptVia: "arg" as const, cwd: "fixed" as const, cwdPath: "D:/work", modelFlag: "--model", modelNames: "sonnet, gpt-4o" };
  const e = toEntry(f);
  assert.deepEqual(e.cli, { command: "aider --yes", promptVia: "arg", cwd: "fixed", cwdPath: "D:/work", modelFlag: "--model" });
  assert.equal(e.defaultModel, "sonnet");
  assert.equal(e.models.length, 2);
  const t = toTestSpec(f);
  assert.equal(t.prompt_via, "arg");
  assert.equal(t.cwd, "D:/work");
  assert.equal(t.model, "sonnet");
  const plain = toEntry({ ...emptyForm("cli"), name: "Plain", command: "plain", modelNames: "ignored" });
  assert.deepEqual(plain.models, [], "model names only count when there is a model flag");
  assert.equal(toTestSpec({ ...emptyForm("cli"), name: "Plain", command: "plain" }).cwd, null);
});

test("the built in kinds make the standard entries", () => {
  assert.equal(toEntry(emptyForm("claude")).models.length, 4);
  assert.equal(toEntry(emptyForm("codex")).id, "codex");
  assert.deepEqual(toTestSpec(emptyForm("claude")), { kind: "claude", name: "Claude Code" });
});
