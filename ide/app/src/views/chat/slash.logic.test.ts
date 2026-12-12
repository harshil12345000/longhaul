import { test } from "node:test";
import assert from "node:assert/strict";
import { BUILTIN_NAMES, rankSlash, slashAction, slashLibrary, slashMenu, slashQuery, slashTag } from "./slash.logic.ts";

// The Rust `library_list` answer (names, descriptions, scope, plugin), as the app gets it.
const RUST = {
  items: [
    { kind: "skill", id: "big-builds", name: "big-builds", description: "Use for any build bigger than a few edits.", scope: "user", path: "C:/Users/me/.claude/skills/big-builds/SKILL.md", source: null, enabled: true },
    { kind: "skill", id: "verify", name: "verify", description: "Run the real checks before saying done.", scope: "user", path: "x", source: null, enabled: true },
    { kind: "skill", id: "local-rules", name: "local-rules", description: "This repo's rules.", scope: "project", path: "x", source: null, enabled: true },
    { kind: "skill", id: "arena", name: "arena", description: "Spawn N runners and compare.", scope: "plugin", path: "x", source: "pstack", enabled: true },
    { kind: "skill", id: "off", name: "off-skill", description: "", scope: "user", path: "x", source: null, enabled: false },
    { kind: "skill", id: "compact", name: "compact", description: "A skill that shadows a built in.", scope: "user", path: "x", source: null, enabled: true },
    { kind: "command", id: "ship", name: "ship", description: "Ship a PR.", scope: "user", path: "x", source: null, enabled: true },
    { kind: "command", id: "bro", name: "bro", description: "Restate.", scope: "plugin", path: "x", source: "pstack", enabled: true },
    { kind: "agent", id: "planner", name: "planner", description: "Plans the work.", scope: "user", path: "x", source: null, enabled: true },
    { kind: "plugin", id: "pstack@x", name: "pstack", description: "", scope: "plugin", path: "x", source: null, enabled: true },
    { kind: "connector", id: "github", name: "github", description: null, scope: "user", path: null, status: "unknown", source: null, enabled: true },
  ],
  connectors_checked: false,
};

test("the / menu lists the owner's skills, commands and agents with where they come from", () => {
  const lib = slashLibrary(RUST);
  assert.deepEqual(lib.map((i) => `${i.kind}:${i.insert}`), [
    "skill:big-builds", "skill:verify", "skill:local-rules", "skill:pstack:arena", "skill:compact", "command:ship", "command:pstack:bro", "agent:planner",
  ]);
  assert.equal(lib.find((i) => i.name === "local-rules")!.where, "This project");
  assert.equal(lib.find((i) => i.name === "arena")!.where, "pstack plugin");
  assert.equal(slashTag(lib.find((i) => i.name === "arena")!), "Skill · pstack plugin");
  assert.ok(!lib.some((i) => i.name === "off-skill"), "a skill turned off for this project is not offered");
  // The demo's page shape works too.
  assert.deepEqual(slashLibrary({ skills: [{ name: "pdf", description: "PDFs", scope: "user", enabled: true }], agents: [{ name: "Explore", description: "" }] }).map((i) => i.insert), ["pdf", "Explore"]);
  assert.deepEqual(slashLibrary(null), []);
});

test("typing filters and ranks: exact, starts with, word start, contains, then the description", () => {
  const lib = slashLibrary(RUST);
  assert.equal(slashQuery("/de"), "de");
  assert.equal(slashQuery("hi /de"), null);
  assert.equal(slashQuery("/de more"), null, "the menu closes once an argument is typed");
  assert.deepEqual(slashMenu("/verify", lib)!.map((i) => i.insert), ["verify"]);
  assert.equal(slashMenu("/bi", lib)![0].insert, "big-builds");
  assert.equal(slashMenu("/arena", lib)![0].insert, "pstack:arena", "a plugin skill matches by its own name");
  assert.equal(slashMenu("/pstack:", lib)![0].insert, "pstack:arena");
  assert.deepEqual(slashMenu("/rules", lib)!.map((i) => i.insert), ["local-rules"], "word start");
  assert.deepEqual(slashMenu("/runners", lib)!.map((i) => i.insert), ["pstack:arena"], "the description counts last");
  assert.deepEqual(slashMenu("/zzz", lib), []);
  const all = slashMenu("/", lib)!;
  assert.equal(all[0].kind, "longhaul", "built in first when nothing is typed");
  assert.ok(all.some((i) => i.kind === "agent" && i.name === "planner"));
  assert.ok(rankSlash(lib, "", 3).length === 3, "bounded");
});

test("built in commands stay commands and are never offered or expanded as skills", () => {
  const lib = slashLibrary(RUST);
  const compact = slashMenu("/compact", lib)!;
  assert.deepEqual(compact.map((i) => `${i.kind}:${i.insert}`), ["cli:compact"], "the skill named compact is hidden behind the command");
  assert.ok(BUILTIN_NAMES.has("clear") && BUILTIN_NAMES.has("compact") && BUILTIN_NAMES.has("model"));
  assert.deepEqual(slashAction(compact[0], "smart"), { kind: "text", text: "/compact " });
  const clear = slashMenu("/clear", lib)![0];
  assert.deepEqual(slashAction(clear, "smart"), { kind: "command", text: "/clear" });
  const model = slashMenu("/model", lib)![0];
  assert.deepEqual(slashAction(model, "smart"), { kind: "text", text: "/model " });
});

test("choosing a skill gives a chip in Smart and Slim, and /name text for the CLI with Load everything", () => {
  const lib = slashLibrary(RUST);
  const deep = lib.find((i) => i.name === "big-builds")!;
  const arena = lib.find((i) => i.name === "arena")!;
  assert.deepEqual(slashAction(deep, "smart"), { kind: "chip", skill: "big-builds" });
  assert.deepEqual(slashAction(deep, "slim"), { kind: "chip", skill: "big-builds" });
  assert.deepEqual(slashAction(deep, "full"), { kind: "text", text: "/big-builds " });
  assert.deepEqual(slashAction(arena, "full"), { kind: "text", text: "/pstack:arena " }, "the CLI names plugin skills plugin:name");
  assert.deepEqual(slashAction(arena, "smart"), { kind: "chip", skill: "arena" }, "the backend finds the SKILL.md by name");
  assert.deepEqual(slashAction(lib.find((i) => i.name === "bro")!, "smart"), { kind: "text", text: "/pstack:bro " });
  assert.deepEqual(slashAction(lib.find((i) => i.name === "planner")!, "smart"), { kind: "text", text: "Use the planner agent: " });
});
