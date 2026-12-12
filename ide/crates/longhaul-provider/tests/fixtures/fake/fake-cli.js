// A fake `claude` / `codex` for longhaul-provider tests. It never calls a model.
// Behaviour comes from FAKE_* environment variables (the provider passes EpisodeRequest.env through):
//   FAKE_ARGS_OUT    write the received argv (JSON array, without node and this script) to this file
//   FAKE_STDIN_OUT   write the received stdin to this file
//   FAKE_FIXTURE     print this JSONL file to stdout
//   FAKE_LONG_LINE   print one line of this many bytes before the fixture
//   FAKE_STDERR      write this text to stderr
//   FAKE_EXIT        exit code (default 0)
//   FAKE_SLEEP_MS    stay alive this long after printing
//   FAKE_SPAWN_CHILD "1": start a grandchild that sleeps for ten minutes (to test tree kill)
//   FAKE_PID_OUT     write "<own pid> [<grandchild pid>]" to this file
//   FAKE_O_CONTENT   when argv has `-o <file>`, write this text to that file (codex last message)
"use strict";
const fs = require("fs");
const { spawn } = require("child_process");

const env = process.env;
const argv = process.argv.slice(2);

function finish() {
  process.exitCode = Number(env.FAKE_EXIT || 0);
}

function main(stdin) {
  if (env.FAKE_ARGS_OUT) fs.writeFileSync(env.FAKE_ARGS_OUT, JSON.stringify(argv));
  if (env.FAKE_STDIN_OUT) fs.writeFileSync(env.FAKE_STDIN_OUT, stdin);
  if (argv.includes("--version")) {
    process.stdout.write("9.9.9 (Fake CLI)\n");
    return;
  }
  const pids = [process.pid];
  if (env.FAKE_SPAWN_CHILD === "1") {
    // detached: libuv would otherwise kill a plain child when this process dies, hiding whether the
    // provider's Job Object kills the tree.
    const c = spawn(process.execPath, ["-e", "setTimeout(() => {}, 600000)"], { stdio: "ignore", detached: true });
    c.unref();
    pids.push(c.pid);
  }
  if (env.FAKE_PID_OUT) fs.writeFileSync(env.FAKE_PID_OUT, pids.join(" "));
  const o = argv.indexOf("-o");
  if (o >= 0 && env.FAKE_O_CONTENT !== undefined) fs.writeFileSync(argv[o + 1], env.FAKE_O_CONTENT);
  let out = "";
  if (env.FAKE_LONG_LINE) out += "x".repeat(Number(env.FAKE_LONG_LINE)) + "\n";
  if (env.FAKE_FIXTURE) out += fs.readFileSync(env.FAKE_FIXTURE, "utf8");
  if (env.FAKE_STDERR) process.stderr.write(env.FAKE_STDERR);
  process.stdout.write(out, () => {
    if (env.FAKE_SLEEP_MS) setTimeout(finish, Number(env.FAKE_SLEEP_MS));
    else finish();
  });
}

let input = "";
process.stdin.setEncoding("utf8");
process.stdin.on("data", (d) => (input += d));
process.stdin.on("end", () => main(input));
process.stdin.on("error", () => main(input));
