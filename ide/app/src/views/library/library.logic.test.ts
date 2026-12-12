import { test } from "node:test";
import assert from "node:assert/strict";
import {
  applyToggle, changeLine, counts, denyRule, displayPath, frontMatter, groupByScope, matchesQuery, skillDir, skillFile,
  skillNameError, skillTemplate, slugify,
} from "./library.logic.ts";
import type { LibItem } from "./library.logic.ts";

const item = (over: Partial<LibItem>): LibItem => ({
  id: "x", kind: "skill", name: "x", description: "", scope: "user", path: "/x", enabled: true, ...over,
});

test("skill names follow the Claude Code rules", () => {
  assert.equal(skillNameError("review-copy"), null);
  assert.equal(skillNameError(""), "Give it a name.");
  assert.match(skillNameError("Review")!, /lowercase/);
  assert.match(skillNameError("9lives")!, /lowercase/);
  assert.match(skillNameError("a--b")!, /double/);
  assert.match(skillNameError("a-")!, /trailing/);
  assert.match(skillNameError("x".repeat(65))!, /64/);
  assert.match(skillNameError("pdf", ["pdf"])!, /already/);
});

test("slugify makes a valid name from a title", () => {
  assert.equal(slugify("Review Checkout copy!"), "review-checkout-copy");
  assert.equal(slugify("  Écrire des tests  "), "ecrire-des-tests");
  assert.equal(slugify("2 step deploy"), "step-deploy");
  assert.equal(skillNameError(slugify("Some Long Title ".repeat(10))), null);
});

test("skillFile writes front matter that frontMatter reads back, quoting when YAML needs it", () => {
  const f = skillFile("review-copy", "Use when: checking UI copy, #words", skillTemplate("Review copy"));
  assert.ok(f.startsWith("---\nname: review-copy\ndescription: \"Use when: checking UI copy, #words\"\n---\n\n# Review copy\n"));
  assert.deepEqual(frontMatter(f), { name: "review-copy", description: "Use when: checking UI copy, #words" });
  assert.ok(skillFile("a", "Plain words", "body").includes("description: Plain words\n"));
  assert.deepEqual(frontMatter("no front matter"), {});
  assert.deepEqual(frontMatter("---\r\nname: x\r\ndescription: 'it''s'\r\n---\r\n"), { name: "x", description: "it's" });
});

test("skillDir puts project skills under the project and personal ones under home", () => {
  assert.equal(skillDir("project", "a", "C:\\dev\\demo-shop\\", "C:/Users/me"), "C:/dev/demo-shop/.claude/skills/a");
  assert.equal(skillDir("user", "a", "C:/dev/demo-shop", "C:\\Users\\me"), "C:/Users/me/.claude/skills/a");
});

test("toggling a plugin writes enabledPlugins and keeps other keys", () => {
  const s = { model: "sonnet", enabledPlugins: { "a@m": true } };
  const off = applyToggle(s, { kind: "plugin", id: "b@m" }, false);
  assert.deepEqual(off, { model: "sonnet", enabledPlugins: { "a@m": true, "b@m": false } });
  assert.deepEqual(s.enabledPlugins, { "a@m": true }, "input is not mutated");
});

test("toggling a connector, skill or agent adds and removes exactly one deny rule", () => {
  const base = { permissions: { allow: ["Bash(pnpm test)"], deny: ["Read(.env)"] } };
  const off = applyToggle(base, { kind: "connector", id: "github" }, false);
  assert.deepEqual(off, { permissions: { allow: ["Bash(pnpm test)"], deny: ["Read(.env)", "mcp__github"] } });
  const twice = applyToggle(off, { kind: "connector", id: "github" }, false);
  assert.deepEqual(twice, off, "idempotent");
  assert.deepEqual(applyToggle(off, { kind: "connector", id: "github" }, true), base);
  // an empty permissions block disappears again
  const s = applyToggle({}, { kind: "agent", id: "ui-polisher" }, false);
  assert.deepEqual(s, { permissions: { deny: ["Agent(ui-polisher)"] } });
  assert.deepEqual(applyToggle(s, { kind: "agent", id: "ui-polisher" }, true), {});
  assert.equal(denyRule({ kind: "skill", id: "pdf" }), "Skill(skill:pdf)");
  assert.equal(denyRule({ kind: "plugin", id: "p@m" }), null);
});

test("changeLine says what will be written", () => {
  assert.equal(changeLine({ kind: "plugin", id: "p@m" }, false), '"enabledPlugins": { "p@m": false }');
  assert.equal(changeLine({ kind: "connector", id: "github" }, false), '"permissions": { "deny": ["mcp__github"] }');
  assert.equal(changeLine({ kind: "connector", id: "github" }, true), 'remove "mcp__github" from "permissions.deny"');
});

test("search and grouping", () => {
  const items = [
    item({ name: "pdf", description: "Read PDF files", scope: "user" }),
    item({ name: "checkout-rules", description: "How checkout works", scope: "project" }),
    item({ name: "review", description: "Review code", scope: "plugin", plugin: "pr-toolkit" }),
    item({ name: "api", description: "API notes", scope: "project" }),
  ];
  assert.deepEqual(items.filter((i) => matchesQuery(i, "PDF read")).map((i) => i.name), ["pdf"]);
  assert.deepEqual(items.filter((i) => matchesQuery(i, "toolkit")).map((i) => i.name), ["review"]);
  const g = groupByScope(items);
  assert.deepEqual(g.map((x) => [x.scope, x.items.map((i) => i.name)]), [["project", ["api", "checkout-rules"]], ["user", ["pdf"]], ["plugin", ["review"]]]);
  assert.deepEqual(counts(null), { skills: 0, plugins: 0, connectors: 0, agents: 0 });
});

test("displayPath shortens to the project or to ~", () => {
  assert.equal(displayPath("C:\\dev\\shop\\.claude\\skills\\a\\SKILL.md", "C:/dev/shop", "C:/Users/me"), ".claude/skills/a/SKILL.md");
  assert.equal(displayPath("C:/Users/me/.claude/agents/x.md", "C:/dev/shop", "C:/Users/me/"), "~/.claude/agents/x.md");
  assert.equal(displayPath("/etc/x", "C:/dev/shop", "C:/Users/me"), "/etc/x");
});

test("the real backend answer becomes the page's four lists (it showed an error in the app before)", async () => {
  const { toPageLibrary, checkedWords, plainError } = await import("./library.logic.ts");
  const rust = {
    items: [
      { kind: "skill", id: "big-builds", name: "big-builds", description: "Big builds.", scope: "user", path: "C:/Users/me/.claude/skills/big-builds/SKILL.md", status: null, source: null, enabled: true },
      { kind: "skill", id: "arena", name: "arena", description: null, scope: "plugin", path: "C:/p/skills/arena/SKILL.md", status: null, source: "pstack", enabled: false },
      { kind: "command", id: "bro", name: "bro", description: null, scope: "plugin", path: "C:/p/commands/bro.md", status: null, source: "pstack", enabled: true },
      { kind: "plugin", id: "pstack@market", name: "pstack", description: "Stack.", scope: "plugin", path: "C:/p", status: null, source: null, enabled: true },
      { kind: "agent", id: "planner", name: "planner", description: "Plans.", scope: "user", path: "C:/Users/me/.claude/agents/planner.md", status: null, source: null, enabled: true },
      { kind: "connector", id: "github", name: "github", description: null, scope: "user", path: null, status: "unknown", source: null, enabled: true },
      { kind: "connector", id: "claude.ai Vercel", name: "claude.ai Vercel", description: null, scope: "claude", path: null, status: "needs_login", source: null, enabled: true },
    ],
    connectors_checked: false, connectors_known: true, connectors_checked_ms: 1000, notes: ["Checking took too long."], scanned_ms: 1, took_ms: 12, cache: "disk",
    root: "C:/work/shop", home: "C:/Users/me", settings_path: "C:/work/shop/.claude/settings.local.json",
  };
  const lib = toPageLibrary(rust, "shop");
  assert.deepEqual([lib.skills.length, lib.plugins.length, lib.agents.length, lib.connectors.length], [2, 1, 1, 2], "commands go to the / menu, not a tab");
  assert.equal(lib.project, "shop");
  assert.equal(lib.settingsPath, "C:/work/shop/.claude/settings.local.json");
  const arena = lib.skills.find((s) => s.id === "arena")!;
  assert.equal(arena.enabled, false);
  assert.equal(arena.plugin, "pstack");
  assert.equal(arena.description, "");
  assert.equal(lib.plugins[0].id, "pstack@market");
  assert.equal(lib.plugins[0].contents, "1 skill, 1 command");
  assert.equal(lib.plugins[0].path, "C:/p/.claude-plugin/plugin.json");
  assert.deepEqual(lib.connectors.map((c) => c.status), ["unknown", "needs_sign_in"]);
  assert.equal(displayPath(lib.skills[0].path, lib.root, lib.home), "~/.claude/skills/big-builds/SKILL.md");
  assert.deepEqual(lib.notes, ["Checking took too long."]);
  assert.equal(lib.cache, "disk");
  // The demo answer (already the page shape) passes through.
  const demo = { project: "x", root: "r", home: "h", settingsPath: "s", skills: [item({})], plugins: [], connectors: [], agents: [] };
  assert.equal(toPageLibrary(demo, "y").skills.length, 1);
  assert.equal(checkedWords(null, 0), "Not checked yet");
  assert.equal(checkedWords(0 + 1, 5 * 60_000), "Checked 5 min ago");
  assert.equal(plainError(new Error("missing required key refresh in C:\\Users\\you\\x")), "missing required key refresh in ~\\x");
});
