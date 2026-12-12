// A fake `claude -p --input-format stream-json --output-format stream-json` for the chat tests.
// Usage: node fake_claude.mjs <mode> <fixtures dir> <log file> -- <the real CLI flags...>
// It prints the real captured fixtures with realistic pacing and speaks the control protocol
// (can_use_tool permission requests, interrupt) the way Claude Code 2.1.334 does.
// Every line received on stdin and the argv are appended to <log file> as JSON lines.
import fs from "node:fs";
import path from "node:path";
import readline from "node:readline";

const [mode, fixturesDir, logFile, ...rest] = process.argv.slice(2);
const cliArgs = rest[0] === "--" ? rest.slice(1) : rest;
const log = (o) => fs.appendFileSync(logFile, JSON.stringify(o) + "\n");
log({ argv: cliArgs });

const flag = (name) => {
  const i = cliArgs.indexOf(name);
  return i >= 0 ? cliArgs[i + 1] : undefined;
};
const sessionId = flag("--session-id") ?? flag("--resume") ?? "00000000-0000-4000-8000-00000000ffff";
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const out = (o) => process.stdout.write(JSON.stringify(o) + "\n");
const fixture = (name) =>
  fs.readFileSync(path.join(fixturesDir, name), "utf8").split("\n").filter((l) => l.trim()).map((l) => JSON.parse(l));
const withSession = (o) => ("session_id" in o ? { ...o, session_id: sessionId } : o);

const init = withSession(fixture("pong-streamed.jsonl")[0]);
init.permissionMode = flag("--permission-mode") ?? "default";
out(init);

if (mode === "crash") {
  process.stderr.write(`fatal: could not read ${process.env.USERPROFILE ?? "C:\\Users\\someone"}\\.claude\\settings.json\n`);
  setTimeout(() => process.exit(3), 50);
}

let interrupted = false;
let pendingPermission = null;
const result = (text, ok = true, extra = {}) =>
  out({
    type: "result", subtype: ok ? "success" : "error_during_execution", is_error: !ok, result: text,
    session_id: sessionId, total_cost_usd: 0.001, duration_ms: 12, num_turns: 1, stop_reason: ok ? "end_turn" : null,
    usage: { input_tokens: 3, output_tokens: 5, cache_read_input_tokens: 7, cache_creation_input_tokens: 11 },
    permission_denials: [], errors: ok ? undefined : ["aborted"], ...extra,
  });
const textMessage = (id) => [
  { type: "stream_event", event: { type: "message_start", message: { id, model: "claude-haiku-5-5", usage: {} } }, session_id: sessionId },
  { type: "stream_event", event: { type: "content_block_start", index: 0, content_block: { type: "text", text: "" } }, session_id: sessionId },
];
const delta = (text) => ({ type: "stream_event", event: { type: "content_block_delta", index: 0, delta: { type: "text_delta", text } }, session_id: sessionId });

async function replay(name) {
  for (const o of fixture(name).slice(1)) {
    out(withSession(o));
    await sleep(2);
  }
}

async function burst() {
  textMessage("msg_burst").forEach(out);
  let all = "";
  let chunk = "";
  for (let i = 0; i < 1000; i++) {
    const t = `w${i} `;
    all += t;
    chunk += JSON.stringify(delta(t)) + "\n";
  }
  process.stdout.write(chunk);
  out({ type: "assistant", message: { id: "msg_burst", model: "claude-haiku-5-5", content: [{ type: "text", text: all }], usage: { input_tokens: 1, output_tokens: 1000 } }, session_id: sessionId });
  out({ type: "stream_event", event: { type: "content_block_stop", index: 0 }, session_id: sessionId });
  result(all);
}

async function slow() {
  interrupted = false;
  textMessage("msg_slow").forEach(out);
  for (let i = 0; i < 400 && !interrupted; i++) {
    out(delta(`${i} `));
    await sleep(25);
  }
  if (interrupted) {
    out({ type: "user", message: { role: "user", content: [{ type: "text", text: "[Request interrupted by user]" }] }, session_id: sessionId });
    result("", false, { terminal_reason: "aborted_streaming" });
  } else {
    result("counted");
  }
}

function askPermission(toolId) {
  out({ type: "stream_event", event: { type: "message_start", message: { id: "msg_perm", model: "claude-haiku-5-5", usage: {} } }, session_id: sessionId });
  out({ type: "stream_event", event: { type: "content_block_start", index: 0, content_block: { type: "tool_use", id: toolId, name: "Bash", input: {} } }, session_id: sessionId });
  out({ type: "assistant", message: { id: "msg_perm", model: "claude-haiku-5-5", content: [{ type: "tool_use", id: toolId, name: "Bash", input: { command: "mkdir probe" } }], usage: {} }, session_id: sessionId });
  out({ type: "stream_event", event: { type: "content_block_stop", index: 0 }, session_id: sessionId });
  pendingPermission = { id: "perm-1", toolId };
  out({
    type: "control_request", request_id: "perm-1",
    request: {
      subtype: "can_use_tool", tool_name: "Bash", display_name: "Bash", input: { command: "mkdir probe" },
      permission_suggestions: [{ type: "addRules", rules: [{ toolName: "Bash", ruleContent: "mkdir probe *" }], behavior: "allow", destination: "localSettings" }],
      tool_use_id: toolId,
    },
  });
}

function onControlResponse(o) {
  if (!pendingPermission || o.response?.request_id !== pendingPermission.id) return;
  const r = o.response.response;
  const toolId = pendingPermission.toolId;
  pendingPermission = null;
  if (r.behavior === "allow") {
    out({ type: "user", message: { role: "user", content: [{ type: "tool_result", tool_use_id: toolId, content: "(Bash completed with no output)", is_error: false }] }, session_id: sessionId });
  } else {
    out({ type: "user", message: { role: "user", content: [{ type: "tool_result", tool_use_id: toolId, content: r.message, is_error: true }] }, session_id: sessionId });
  }
  result(JSON.stringify(r), !r.interrupt);
}

const rl = readline.createInterface({ input: process.stdin });
rl.on("line", async (line) => {
  log({ stdin: JSON.parse(line) });
  const o = JSON.parse(line);
  if (o.type === "control_response") return onControlResponse(o);
  if (o.type === "control_request" && o.request?.subtype === "interrupt") {
    interrupted = true;
    out({ type: "control_response", response: { subtype: "success", request_id: o.request_id, response: { still_queued: [] } } });
    return;
  }
  if (o.type !== "user") return;
  if (mode === "pong") await replay("pong-streamed.jsonl");
  else if (mode === "tool") await replay("tool-read-streamed.jsonl");
  else if (mode === "burst") await burst();
  else if (mode === "slow") await slow();
  else if (mode === "permission") askPermission("toolu_perm_1");
  else if (mode === "echo") result(JSON.stringify(o.message.content));
});
rl.on("close", () => process.exit(0));
