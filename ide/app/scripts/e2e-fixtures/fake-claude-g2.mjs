// A fake `claude` for scripts/e2e-library-slash.mjs. Never a real CLI, never a model, never a network call.
//
//   claude --version            a version line
//   claude auth status --json   signed in
//   claude mcp list             after FAKE_MCP_LIST_MS (default 8000: the owner's 61 servers are slow), 61 lines
//   claude mcp get <name>       "Status: ✓ Connected" (and an env line the app must drop)
//   claude -p ... stream-json   a chat: the init line, then for each message the captured "pong" reply
//
// Every call is appended to FAKE_LOG as one JSON line { pid, event, at, ... }. For a chat message the line holds
// the exact text the CLI received (`text`) and the startup flags and environment that matter (`strict_mcp`,
// `skill_budget`), so the test can check what a skill choice really sent.
import fs from "node:fs";
import path from "node:path";
import readline from "node:readline";

const argv = process.argv.slice(2);
if (argv[0] === "claude") argv.shift();
const args = argv;
const log = (o) => { if (process.env.FAKE_LOG) fs.appendFileSync(process.env.FAKE_LOG, JSON.stringify({ pid: process.pid, at: Date.now(), ...o }) + "\n"); };

if (args[0] === "--version") { process.stdout.write("2.1.334 (Claude Code)\n"); process.exit(0); }
if (args[0] === "auth" && args[1] === "status") {
  process.stdout.write(JSON.stringify({ loggedIn: true, authMethod: "claude.ai" }) + "\n");
  process.exit(0);
}
if (args[0] === "mcp" && args[1] === "list") {
  log({ event: "mcp-list" });
  setTimeout(() => {
    process.stdout.write("Checking MCP server health…\n\n");
    for (let i = 0; i < 40; i++) process.stdout.write(`mcp-${String(i).padStart(2, "0")}: node s${i}.js - ✔ Connected\n`);
    for (let i = 0; i < 20; i++) process.stdout.write(`plugin:plugin-${String(i).padStart(2, "0")}:server-${String(i).padStart(2, "0")}: npx x - ✘ Failed to connect\n`);
    process.stdout.write("claude.ai Vercel: https://mcp.example/?token=SECRET - ! Needs authentication\n");
    log({ event: "mcp-list-done" });
  }, Number(process.env.FAKE_MCP_LIST_MS ?? 8000));
} else if (args[0] === "mcp" && args[1] === "get") {
  log({ event: "mcp-get", name: args[2] });
  process.stdout.write(`${args[2]}:\n  Scope: User config\n  Status: ✓ Connected\n  Environment:\n    TOKEN=ghp_fake_secret_value\n`);
} else if (args.includes("-p")) {
  const flag = (name) => { const i = args.indexOf(name); return i >= 0 ? args[i + 1] : undefined; };
  const sessionId = flag("--session-id") ?? flag("--resume") ?? "00000000-0000-4000-8000-0000000000g2";
  const lines = fs.readFileSync(path.join(process.env.FAKE_FIXTURES, "pong-streamed.jsonl"), "utf8").split("\n").filter((l) => l.trim());
  const fix = (l) => { const o = JSON.parse(l); if ("session_id" in o) o.session_id = sessionId; return o; };
  const out = (o) => process.stdout.write(JSON.stringify(o) + "\n");
  const init = fix(lines[0]);
  init.permissionMode = flag("--permission-mode") ?? "default";
  log({ event: "start", strict_mcp: args.includes("--strict-mcp-config"), skill_budget: process.env.SLASH_COMMAND_TOOL_CHAR_BUDGET ?? null, resume: !!flag("--resume") });
  out(init);
  const rl = readline.createInterface({ input: process.stdin });
  rl.on("line", (line) => {
    let o;
    try { o = JSON.parse(line); } catch { return; }
    if (o.type !== "user") return;
    const c = o.message?.content;
    const text = typeof c === "string" ? c : Array.isArray(c) ? c.filter((b) => b.type === "text").map((b) => b.text).join("\n") : "";
    log({ event: "message", text });
    setTimeout(() => { for (const l of lines.slice(1)) out(fix(l)); log({ event: "reply" }); }, Number(process.env.FAKE_REPLY_MS ?? 800));
  });
  rl.on("close", () => process.exit(0));
} else {
  process.exit(0);
}
