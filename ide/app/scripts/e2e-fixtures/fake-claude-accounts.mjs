// A fake `claude` (and `codex`) for scripts/e2e-accounts.mjs. Never a real CLI, never a real login, never a model.
// Put its folder first on PATH (claude.cmd / codex.cmd call this file). It behaves like the real CLIs where accounts
// matter: the config folder is CLAUDE_CONFIG_DIR (or CODEX_HOME), else the default folder in LONGHAUL_CLAUDE_HOME.
//
//   claude auth status --json   {"loggedIn": <.credentials.json exists>} and exit 1 when signed out
//   claude auth login           creates an EMPTY marker `.credentials.json` ({}), only when the control file
//                               FAKE_LOGIN_CONTROL says "yes" (so a test can keep one account signed out)
//   claude -p ... stream-json   a chat: the init line, then for each message, after FAKE_REPLY_MS, the captured
//                               reply with its text replaced by `ACCT=<config folder name or default>`
//   codex login status          "Not logged in" (exit 1) unless auth.json exists
// Every chat start and reply is appended to FAKE_LOG as one JSON line {pid, event, account, at}.
import fs from "node:fs";
import path from "node:path";
import readline from "node:readline";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
// `node fake.mjs claude|codex <args>` from the .cmd shims; `node fake.mjs <args>` through LONGHAUL_CLAUDE_BIN.
const argv = process.argv.slice(2);
const which = argv[0] === "codex" || argv[0] === "claude" ? argv.shift() : "claude";
const args = argv;
const envName = which === "codex" ? "CODEX_HOME" : "CLAUDE_CONFIG_DIR";
const explicit = process.env[envName] || null;
const configDir = explicit ?? process.env.LONGHAUL_CLAUDE_HOME ?? path.join(here, "default-home");
const account = explicit ? path.basename(explicit) : "default";
const log = (o) => { if (process.env.FAKE_LOG) fs.appendFileSync(process.env.FAKE_LOG, JSON.stringify({ pid: process.pid, account, at: Date.now(), ...o }) + "\n"); };
const credentials = path.join(configDir, which === "codex" ? "auth.json" : ".credentials.json");
const signedIn = () => fs.existsSync(credentials);

if (args[0] === "--version") { process.stdout.write(which === "codex" ? "codex-cli 0.167.0\n" : "2.1.334 (Claude Code)\n"); process.exit(0); }

if (which === "codex") {
  if (args[0] === "login" && args[1] === "status") { process.stdout.write(signedIn() ? "Logged in using ChatGPT\n" : "Not logged in\n"); process.exit(signedIn() ? 0 : 1); }
  process.exit(0);
}

if (args[0] === "auth" && args[1] === "status") {
  log({ event: "status", signed_in: signedIn() });
  process.stdout.write(JSON.stringify({ loggedIn: signedIn(), authMethod: signedIn() ? "claude.ai" : "none", configDirectory: configDir }, null, 2) + "\n");
  process.exit(signedIn() ? 0 : 1);
}

if (args[0] === "auth" && args[1] === "login") {
  const control = process.env.FAKE_LOGIN_CONTROL;
  const allow = control && fs.existsSync(control) && fs.readFileSync(control, "utf8").trim() === "yes";
  if (allow) {
    fs.mkdirSync(configDir, { recursive: true });
    fs.writeFileSync(credentials, "{}\n");
    log({ event: "login" });
    process.stdout.write(`Fake login done for ${account}\r\n`);
    process.exit(0);
  }
  log({ event: "login-refused" });
  process.stdout.write("Fake login: not completed\r\n");
  process.exit(1);
}

if (!args.includes("-p")) process.exit(0);

const flag = (name) => { const i = args.indexOf(name); return i >= 0 ? args[i + 1] : undefined; };
const sessionId = flag("--session-id") ?? flag("--resume") ?? "00000000-0000-4000-8000-00000000ffff";
const fixtures = process.env.FAKE_FIXTURES;
const lines = fs.readFileSync(path.join(fixtures, "pong-streamed.jsonl"), "utf8").split("\n").filter((l) => l.trim());
const tag = `ACCT=${account}`;
const fix = (l) => {
  const o = JSON.parse(l.replaceAll('"pong"', JSON.stringify(tag)));
  if ("session_id" in o) o.session_id = sessionId;
  return o;
};
const out = (o) => process.stdout.write(JSON.stringify(o) + "\n");
const init = fix(lines[0]);
init.permissionMode = flag("--permission-mode") ?? "default";
log({ event: "start", signed_in: signedIn() });
out(init);

const delay = Number(process.env.FAKE_REPLY_MS ?? 3000);
const rl = readline.createInterface({ input: process.stdin });
rl.on("line", (line) => {
  let o;
  try { o = JSON.parse(line); } catch { return; }
  if (o.type !== "user") return;
  log({ event: "message" });
  setTimeout(() => {
    for (const l of lines.slice(1)) out(fix(l));
    log({ event: "reply" });
  }, delay);
});
rl.on("close", () => process.exit(0));
