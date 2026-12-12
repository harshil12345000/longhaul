// A fake `claude` and `codex` for the provider account tests (never a real CLI, never a real login).
// Usage: node fake_accounts_cli.mjs <claude|codex> <fixtures dir> <log file> <default home> -- <CLI args...>
//
// It behaves like the real CLIs where accounts matter (verified on Claude Code 2.1.334 and codex-cli 0.167.0):
// - the config folder comes from CLAUDE_CONFIG_DIR / CODEX_HOME, else <default home>;
// - `claude auth status --json` prints {"loggedIn": ...} and exits 1 when signed out;
//   `codex login status` prints "Not logged in" and exits 1 when signed out. "Signed in" here means the
//   credentials file exists (the fake writes nothing into it and never reads it);
// - `claude -p ... --resume <id>` fails like the real CLI when <config>/projects/*/<id>.jsonl is missing;
//   otherwise it speaks enough stream-json for a chat (init, then the pong capture for each message).
// Every start appends {argv, config_dir, overrides} to <log file>; `overrides` lists which of the login
// overriding variables were present (names only, never values).
import fs from "node:fs";
import path from "node:path";
import readline from "node:readline";

const [which, fixturesDir, logFile, defaultHome, ...rest] = process.argv.slice(2);
const args = rest[0] === "--" ? rest.slice(1) : rest;
const envName = which === "codex" ? "CODEX_HOME" : "CLAUDE_CONFIG_DIR";
const configDir = process.env[envName] || defaultHome;
const overrides = ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "CLAUDE_CODE_OAUTH_TOKEN"].filter((k) => k in process.env);
fs.appendFileSync(logFile, JSON.stringify({ which, argv: args, config_dir: process.env[envName] ?? null, overrides }) + "\n");

const credentials = path.join(configDir, which === "codex" ? "auth.json" : ".credentials.json");
const signedIn = fs.existsSync(credentials);

if (which === "codex") {
  if (args[0] === "login" && args[1] === "status") {
    process.stdout.write(signedIn ? "Logged in using ChatGPT\n" : "Not logged in\n");
    process.exit(signedIn ? 0 : 1);
  }
  process.stderr.write("fake codex: only `login status` is supported\n");
  process.exit(2);
}

if (args[0] === "auth" && args[1] === "status") {
  // Like the real CLI (2.1.334) a signed in answer also carries `email`, the org and the plan; the fake uses a
  // fictional address built from the folder name (never a real one).
  const who = signedIn ? { email: `${path.basename(configDir).toLowerCase()}@example.com`, orgName: "Fake Org", subscriptionType: "max" } : {};
  process.stdout.write(JSON.stringify({ loggedIn: signedIn, authMethod: signedIn ? "claude.ai" : "none", configDirectory: configDir, ...who }, null, 2) + "\n");
  process.exit(signedIn ? 0 : 1);
}

const flag = (name) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : undefined;
};
const resume = flag("--resume");
const sessionId = flag("--session-id") ?? resume ?? "00000000-0000-4000-8000-00000000ffff";
if (resume) {
  const projects = path.join(configDir, "projects");
  const found = fs.existsSync(projects) && fs.readdirSync(projects).some((d) => fs.existsSync(path.join(projects, d, `${resume}.jsonl`)));
  if (!found) {
    process.stderr.write(`No conversation found with session ID: ${resume}\n`);
    process.exit(1);
  }
}

const out = (o) => process.stdout.write(JSON.stringify(o) + "\n");
const fixture = (name) =>
  fs.readFileSync(path.join(fixturesDir, name), "utf8").split("\n").filter((l) => l.trim()).map((l) => JSON.parse(l));
const withSession = (o) => ("session_id" in o ? { ...o, session_id: sessionId } : o);
out(withSession(fixture("pong-streamed.jsonl")[0]));

const rl = readline.createInterface({ input: process.stdin });
rl.on("line", (line) => {
  const o = JSON.parse(line);
  if (o.type !== "user") return;
  for (const e of fixture("pong-streamed.jsonl").slice(1)) out(withSession(e));
});
rl.on("close", () => process.exit(0));
