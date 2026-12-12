// A fake `claude` for the bench self tests. It never calls a model. Behaviour from the JSON file named by
// FAKE_SCENARIO:
//   { "cost": 0.01 | null,          what to report as total_cost_usd (null: report nothing)
//     "solutionDir": "<dir>",       copied into the working folder when it acts as a builder or plain arm
//     "report": "text",             the final result text (end it with STATUS: DONE to claim done)
//     "plan": [drafts],             returned in a longhaul-result block when the prompt is a planner's
//     "sleepMs": 0, "exit": 0 }
// Every call is appended to FAKE_LOG (JSON lines: argv, cwd, role) when set.
import fs from "node:fs";
import path from "node:path";

const argv = process.argv.slice(2);
const sc = process.env.FAKE_SCENARIO ? JSON.parse(fs.readFileSync(process.env.FAKE_SCENARIO, "utf8")) : {};
if (argv.includes("--version")) {
  process.stdout.write("9.9.9 (Fake Claude)\n");
  process.exit(0);
}
let input = "";
process.stdin.setEncoding("utf8");
process.stdin.on("data", (d) => (input += d));
process.stdin.on("end", main);

function copyInto(src, dst) {
  for (const e of fs.readdirSync(src, { withFileTypes: true })) {
    const s = path.join(src, e.name);
    const d = path.join(dst, e.name);
    if (e.isDirectory()) {
      fs.mkdirSync(d, { recursive: true });
      copyInto(s, d);
    } else fs.writeFileSync(d, fs.readFileSync(s));
  }
}

function main() {
  const planner = /You are the planner/i.test(input);
  const reviewer = /You are the reviewer/i.test(input);
  const role = planner ? "planner" : reviewer ? "reviewer" : "builder";
  if (process.env.FAKE_LOG) fs.appendFileSync(process.env.FAKE_LOG, JSON.stringify({ argv, cwd: process.cwd(), role }) + "\n");
  let text;
  if (planner) text = "Here is the plan.\n```longhaul-result\n" + JSON.stringify({ summary: "planned", plan: sc.plan || [] }) + "\n```";
  else {
    if (sc.solutionDir && !reviewer) copyInto(sc.solutionDir, process.cwd());
    text = (sc.report || "Did the work.\nSTATUS: DONE") + (/longhaul-result/.test(input) ? '\n```longhaul-result\n{"summary": "done"}\n```' : "");
  }
  const usage = { input_tokens: 100, output_tokens: 50, cache_read_input_tokens: 0, cache_creation_input_tokens: 0 };
  const cost = sc.cost === undefined ? 0.01 : sc.cost;
  const result = { type: "result", subtype: sc.subtype || "success", is_error: false, num_turns: 3, result: text, session_id: "00000000-0000-4000-8000-000000000001", usage, ...(cost === null ? {} : { total_cost_usd: cost }) };
  const done = () => process.exit(Number(sc.exit || 0));
  const write = () => {
    if (argv.includes("stream-json")) {
      const lines = [
        { type: "system", subtype: "init", session_id: result.session_id, model: "fake" },
        { type: "assistant", message: { role: "assistant", content: [{ type: "text", text }], usage }, session_id: result.session_id },
        result,
      ];
      process.stdout.write(lines.map((l) => JSON.stringify(l)).join("\n") + "\n", done);
    } else process.stdout.write(JSON.stringify(result) + "\n", done);
  };
  if (sc.sleepMs) setTimeout(write, sc.sleepMs);
  else write();
}
