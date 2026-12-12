// A fake generic agent CLI for longhaul-provider tests. It never calls a model.
// Behaviour comes from argv (a generic provider may clear the environment):
//   --reply <text>         print text
//   --echo-prompt          print "prompt: <prompt>" (stdin, or --prompt / --prompt-file)
//   --prompt <text>        the prompt as an argument
//   --prompt-file <path>   the prompt in a file
//   --print-cwd            print "cwd: <process cwd>"
//   --print-env <NAME>     print "env:NAME=<value or (unset)>" (repeatable)
//   --big <n>              print one line of n "y" characters
//   --stderr <text>        write text to stderr
//   --exit <n>             exit code
//   --sleep <ms>           stay alive this long after printing
//   --spawn-child          start a detached grandchild that sleeps ten minutes
//   --pid-out <path>       write "<pid> [<grandchild pid>]"
//   --args-out <path>      write argv as JSON
//   --version              print "fakegen 1.2.3"
"use strict";
const fs = require("fs");
const { spawn } = require("child_process");

const argv = process.argv.slice(2);
const opt = (name) => {
  const i = argv.indexOf(name);
  return i >= 0 ? argv[i + 1] : undefined;
};
const all = (name) => argv.flatMap((a, i) => (a === name ? [argv[i + 1]] : []));

function main(stdin) {
  if (opt("--args-out")) fs.writeFileSync(opt("--args-out"), JSON.stringify(argv));
  if (argv.includes("--version")) {
    process.stdout.write("fakegen 1.2.3\n");
    return;
  }
  const pids = [process.pid];
  if (argv.includes("--spawn-child")) {
    const c = spawn(process.execPath, ["-e", "setTimeout(() => {}, 600000)"], { stdio: "ignore", detached: true });
    c.unref();
    pids.push(c.pid);
  }
  if (opt("--pid-out")) fs.writeFileSync(opt("--pid-out"), pids.join(" "));
  let out = "";
  if (argv.includes("--echo-prompt")) {
    let p = stdin;
    if (opt("--prompt") !== undefined) p = opt("--prompt");
    if (opt("--prompt-file") !== undefined) p = fs.readFileSync(opt("--prompt-file"), "utf8");
    out += "prompt: " + p + "\n";
  }
  if (argv.includes("--print-cwd")) out += "cwd: " + process.cwd() + "\n";
  for (const n of all("--print-env")) out += "env:" + n + "=" + (process.env[n] === undefined ? "(unset)" : process.env[n]) + "\n";
  if (opt("--big")) out += "y".repeat(Number(opt("--big"))) + "\n";
  if (opt("--reply") !== undefined) out += opt("--reply") + "\n";
  if (opt("--stderr") !== undefined) process.stderr.write(opt("--stderr") + "\n");
  process.stdout.write(out, () => {
    const done = () => (process.exitCode = Number(opt("--exit") || 0));
    if (opt("--sleep")) setTimeout(done, Number(opt("--sleep")));
    else done();
  });
}

let input = "";
process.stdin.setEncoding("utf8");
process.stdin.on("data", (d) => (input += d));
process.stdin.on("end", () => main(input));
process.stdin.on("error", () => main(input));
