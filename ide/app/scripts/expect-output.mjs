// Runs a command and fails unless its output contains the expected text and the command exits 0.
//   node expect-output.mjs "<expected text>" -- <command and args...>
// Used for checks like "1 passed" so a test that did not run (0 tests) cannot pass.
import { spawnSync } from "node:child_process";
const args = process.argv.slice(2);
const sep = args.indexOf("--");
const expected = args.slice(0, sep).join(" ");
const cmd = args.slice(sep + 1).join(" ");
const r = spawnSync(cmd, { shell: true, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
const out = (r.stdout || "") + (r.stderr || "");
process.stdout.write(out);
if (r.status !== 0) { console.error(`expect-output: command exited ${r.status}`); process.exit(1); }
if (!out.includes(expected)) { console.error(`expect-output: output does not contain "${expected}"`); process.exit(1); }
