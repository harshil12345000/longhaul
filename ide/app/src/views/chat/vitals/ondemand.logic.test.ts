import { test } from "node:test";
import assert from "node:assert/strict";
import {
  contextFor, EMPTY_INVENTORY, hideSecrets, learnToolCounts, loadCounts, mcpPrefix, missingServerOffer, serverTokens, shownWithSkills,
  skillsNamed, SKILL_WIRE_CHARS, startupMode, stripSlashSkill, toolRows, toolsInventory, withSkills, type Inventory,
} from "./ondemand.logic.ts";
import { slashEntries, toLibraryItems } from "../chat.logic.ts";

const RUST = {
  items: [
    { kind: "skill", name: "big-builds", description: "Use for builds", scope: "user", path: "C:/Users/me/.claude/skills/big-builds/SKILL.md", status: null, source: null },
    { kind: "skill", name: "verify", description: "Before saying done", scope: "user", path: "C:/x/SKILL.md", status: null, source: null },
    { kind: "agent", name: "planner", description: "Plans", scope: "user", path: "C:/x.md", status: null, source: null },
    { kind: "plugin", name: "engineering", description: "Eng tools", scope: "plugin", path: "C:/p", status: null, source: null },
    { kind: "connector", name: "claude.ai Vercel", description: null, scope: "claude", path: null, status: "connected", source: null },
    { kind: "connector", name: "pencil", description: null, scope: "claude", path: null, status: "connected", source: null },
    { kind: "connector", name: "plugin:engineering:gmail", description: "Failed to connect", scope: "claude", path: null, status: "failed", source: null },
    { kind: "connector", name: "claude.ai Stripe", description: null, scope: "claude", path: null, status: "needs_login", source: null },
  ],
  connectors_checked: true, notes: [], scanned_ms: 1,
};

test("the inventory keeps names, descriptions and status only, from the Rust shape and the Library page shape", () => {
  const inv = toolsInventory(RUST);
  assert.deepEqual(inv.servers.map((s) => s.name), ["claude.ai Vercel", "pencil", "plugin:engineering:gmail", "claude.ai Stripe"]);
  assert.equal(inv.servers[3].status, "needs_sign_in");
  assert.equal(inv.skills.length, 2);
  assert.equal(inv.serversKnown, true);
  assert.ok(!JSON.stringify(inv).includes("SKILL.md"), "no paths");
  const page = toolsInventory({ skills: [{ name: "pdf", description: "PDFs", enabled: true, path: "C:/s/SKILL.md" }], connectors: [{ name: "github", status: "needs_sign_in", path: "C:/.mcp.json" }], agents: [], plugins: [] });
  assert.deepEqual(page.servers, [{ name: "github", description: "", status: "needs_sign_in" }]);
  assert.ok(!JSON.stringify(page).includes(".mcp.json"));
  assert.deepEqual(toolsInventory(null), EMPTY_INVENTORY);
});

test("Slim wins, Load everything is full, Smart is the default", () => {
  assert.equal(startupMode({ slim: true, smart: true, loadAll: true }), "slim");
  assert.equal(startupMode({ slim: false, smart: true, loadAll: true }), "full");
  assert.equal(startupMode({ slim: false, smart: false, loadAll: false }), "full");
  assert.equal(startupMode({ slim: false, smart: true, loadAll: false }), "smart");
});

test("the chat_start context sends the added servers and every known server name, only in Smart startup", () => {
  const inv = toolsInventory(RUST);
  assert.deepEqual(contextFor("smart", ["pencil", "gone"], inv), { startup: "smart", load_mcp: ["pencil"], known_mcp: ["claude.ai Vercel", "pencil", "plugin:engineering:gmail", "claude.ai Stripe"] });
  assert.deepEqual(contextFor("full", ["pencil"], inv), { startup: "full", load_mcp: [], known_mcp: [] });
});

test("tool counts per server are learned from tool names and turned into a token estimate", () => {
  assert.equal(mcpPrefix("claude.ai Vercel"), "mcp__claude_ai_Vercel");
  const counts = learnToolCounts(["Read", "mcp__claude_ai_Vercel__list_projects", "mcp__claude_ai_Vercel__get_project", "mcp__pencil__batch_get"], { mcp__rea: 263 });
  assert.deepEqual(counts, { mcp__rea: 263, mcp__claude_ai_Vercel: 2, mcp__pencil: 1 });
  assert.equal(serverTokens("claude.ai Vercel", counts), 62);
  assert.equal(serverTokens("claude.ai Stripe", counts), null);
});

test("the tools list: add for servers in Smart, remove once added, use for skills, search and filter", () => {
  const inv = toolsInventory(RUST);
  const rows = toolRows(inv, { mode: "smart", added: ["pencil"], counts: { mcp__claude_ai_Vercel: 306 }, query: "", filter: "all" });
  const by = (n: string) => rows.find((r) => r.name === n)!;
  assert.equal(rows[0].name, "pencil", "loaded first");
  assert.equal(by("pencil").action, "remove");
  assert.equal(by("pencil").state, "In this chat");
  assert.equal(by("claude.ai Vercel").action, "add");
  assert.equal(by("claude.ai Vercel").cost, "about 9.5k tokens");
  assert.equal(by("plugin:engineering:gmail").action, null, "a server that does not start is not offered");
  assert.equal(by("claude.ai Stripe").state, "Needs sign in");
  assert.equal(by("big-builds").action, "use");
  assert.equal(by("big-builds").cost, "loads when used");
  assert.deepEqual(toolRows(inv, { mode: "smart", added: [], counts: {}, query: "verc", filter: "all" }).map((r) => r.name), ["claude.ai Vercel"]);
  assert.ok(toolRows(inv, { mode: "smart", added: [], counts: {}, query: "", filter: "skills" }).every((r) => r.kind === "skill"));
  assert.ok(toolRows(inv, { mode: "full", added: [], counts: {}, query: "", filter: "servers" }).every((r) => r.loaded && r.action === null));
  assert.ok(toolRows(inv, { mode: "slim", added: [], counts: {}, query: "", filter: "all" }).every((r) => r.action === null));
});

test("loaded now versus available", () => {
  const inv = toolsInventory(RUST);
  const smart = loadCounts("smart", ["pencil"], inv);
  assert.deepEqual(smart.map((c) => [c.key, c.now, c.all]), [["servers", 1, 4], ["skills", 0, 2], ["agents", 1, 1], ["plugins", 1, 1]]);
  const full = loadCounts("full", [], inv);
  assert.deepEqual(full.map((c) => [c.key, c.now, c.all]), [["servers", 4, 4], ["skills", 2, 2], ["agents", 1, 1], ["plugins", 1, 1]]);
});

test("a message that clearly calls a skill is found; plain words are not", () => {
  const skills = ["big-builds", "verify", "pdf"];
  assert.deepEqual(skillsNamed("/big-builds build the parser", skills), ["big-builds"]);
  assert.deepEqual(skillsNamed("Please use the verify skill before you stop", skills), ["verify"]);
  assert.deepEqual(skillsNamed("run skill big-builds on this", skills), ["big-builds"]);
  assert.deepEqual(skillsNamed("verify that the build works", skills), [], "a bare word is not a call");
  assert.deepEqual(skillsNamed("use the unknown skill", skills), []);
  assert.deepEqual(stripSlashSkill("/verify the login", skills), { text: "the login", skill: "verify" });
  assert.deepEqual(stripSlashSkill("/compact", skills), { text: "/compact", skill: null });
});

test("skill bodies go in bounded, with secrets hidden, and the transcript shows only the skill name", () => {
  const secret = "token: ghp\x5fabcdefghijklmnopqrstuvwxyz0123456789 and sk-ant\x2dapi03-AbCdEfGhIjKlMnOpQrSt";
  const wire = withSkills("fix the bug", [{ name: "big-builds", body: `Do it well. ${secret}` }]);
  assert.ok(wire.includes('<skill name="big-builds">'));
  assert.ok(wire.endsWith("fix the bug"));
  assert.ok(!wire.includes("ghp\x5fabcdef") && !wire.includes("sk-ant\x2dapi03"), wire);
  const huge = withSkills("go", [{ name: "a", body: "x".repeat(SKILL_WIRE_CHARS) }, { name: "b", body: "y".repeat(SKILL_WIRE_CHARS) }]);
  assert.ok(huge.length < SKILL_WIRE_CHARS + 400, String(huge.length));
  assert.equal(withSkills("plain", []), "plain");
  assert.equal(shownWithSkills("fix the bug", ["big-builds"]), "Skill: big-builds\n\nfix the bug");
  assert.equal(hideSecrets("API_KEY=abcdefghijk"), "API_KEY=[hidden]");
});

test("Add <server>? only when the reply says a tool is missing and names one installed server", () => {
  const inv: Inventory = toolsInventory(RUST);
  assert.equal(missingServerOffer("I don't have access to Vercel tools in this chat.", inv, [], "smart"), "claude.ai Vercel");
  assert.equal(missingServerOffer("I don't have access to Vercel tools.", inv, ["claude.ai Vercel"], "smart"), null, "already added");
  assert.equal(missingServerOffer("Vercel deploys are fast.", inv, [], "smart"), null, "no missing tool said");
  assert.equal(missingServerOffer("I can't access Gmail here.", inv, [], "smart"), null, "the only Gmail does not start");
  assert.equal(missingServerOffer("I don't have Vercel tools.", inv, [], "full"), null);
});

test("the / menu reads the Rust library answer too (it was empty in the app)", () => {
  const items = toLibraryItems(RUST);
  assert.deepEqual(items.map((i) => [i.kind, i.name]), [["skill", "big-builds"], ["skill", "verify"], ["agent", "planner"]]);
  assert.ok(slashEntries("/big", items)!.some((e) => e.name === "big-builds" && e.kind === "skill"));
});
