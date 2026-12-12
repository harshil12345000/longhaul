// Browser-only mock of the PTY backend: a believable PowerShell in the made up Tideline folder. It echoes what you
// type, keeps a line buffer with history, and answers a few commands (ls, git status, git log, pnpm test,
// echo, pwd, clear, help, exit). Scenarios from `?mock=`: `error` (term_open fails), anything else works.
// Registration is deferred to a microtask (see shell.ts for why).
import { MockChannel, registerMock } from "../index";
import type { TermExit, TermInfo, TermOpts } from "../gen";
import { MOCK_REPO } from "./shell";

const WIN_REPO = MOCK_REPO.replace(/\//g, "\\");

const scenario = new URLSearchParams(location.search).get("mock") ?? "";

const ESC = "\x1b[";
const c = {
  reset: `${ESC}0m`, dim: `${ESC}2m`, bold: `${ESC}1m`, red: `${ESC}31m`, green: `${ESC}32m`, yellow: `${ESC}33m`,
  blue: `${ESC}34m`, magenta: `${ESC}35m`, cyan: `${ESC}36m`, gray: `${ESC}90m`, brightGreen: `${ESC}92m`,
};

interface Session {
  id: string;
  cwd: string;
  data: MockChannel<Uint8Array>;
  exit: MockChannel<TermExit>;
  line: string;
  cursor: number;
  history: string[];
  historyAt: number;
  busy: boolean;
  closed: boolean;
}

const sessions = new Map<string, Session>();
const enc = new TextEncoder();
let nextId = 0;
let scrollbackShown = false;

function out(s: Session, text: string) {
  if (s.closed) return;
  s.data.send(enc.encode(text.replace(/\r?\n/g, "\r\n")));
}

function prompt(s: Session) {
  out(s, `${c.green}PS${c.reset} ${c.blue}${s.cwd.replace(/\//g, "\\")}${c.reset}${c.gray}>${c.reset} `);
}

/** Prints lines one by one with a small delay, like a real command streaming its output. */
function stream(s: Session, lines: string[], gap: number, done: () => void) {
  s.busy = true;
  let i = 0;
  const step = () => {
    if (s.closed) return;
    if (i >= lines.length) {
      s.busy = false;
      done();
      return;
    }
    out(s, lines[i++] + "\n");
    setTimeout(step, gap);
  };
  step();
}

const LS = [
  "",
  `    Directory: ${WIN_REPO}`,
  "",
  `${c.bold}Mode                 LastWriteTime         Length Name${c.reset}`,
  `${c.bold}----                 -------------         ------ ----${c.reset}`,
  ...[".github", "docs", "node_modules", "src", "tests", "web"].map(
    (d) => `d----          11/12/2026    09:14                ${c.blue}${d}${c.reset}`,
  ),
  `-a---          11/12/2026    08:40            262 AGENTS.md`,
  `-a---          11/12/2026    08:40             11 CLAUDE.md`,
  `-a---          11/12/2026    08:40            412 package.json`,
  `-a---          11/12/2026    08:40            356 README.md`,
  `-a---          11/12/2026    08:40            298 tsconfig.json`,
  `-a---          11/12/2026    08:40            187 vitest.config.ts`,
  "",
];

const GIT_STATUS = [
  `On branch ${c.cyan}longhaul/night-run-12${c.reset}`,
  "Your branch is ahead of 'origin/main' by 3 commits.",
  "",
  "Changes to be committed:",
  `        ${c.green}modified:   src/streaks/localDay.ts${c.reset}`,
  "",
  "Changes not staged for commit:",
  `        ${c.red}modified:   src/streaks/count.ts${c.reset}`,
  "",
  "Untracked files:",
  `        ${c.red}tests/streaks/timezone.test.ts${c.reset}`,
  "",
];

const GIT_LOG = [
  `${c.yellow}77c02ab${c.reset} ${c.cyan}(HEAD -> longhaul/night-run-12)${c.reset} Count each check-in in the user's local day`,
  `${c.yellow}5a1e0c2${c.reset} Keep streaks across a change of time zone`,
  `${c.yellow}9d03b7e${c.reset} Send the first day's reminder only once`,
  `${c.yellow}3f9c2a1${c.reset} Add tests for quiet hours`,
  `${c.yellow}4be1c09${c.reset} ${c.cyan}(origin/main, main)${c.reset} Habits, check-ins and streaks: first version`,
];

const TEST_FILES: [string, number, number][] = [
  ["tests/streaks/count.test.ts", 6, 9], ["tests/streaks/local-day.test.ts", 8, 5], ["tests/streaks/timezone.test.ts", 2, 7],
  ["tests/reminders/scheduler.test.ts", 3, 6], ["tests/reminders/quiet-hours.test.ts", 2, 4], ["tests/reminders/dedupe.test.ts", 2, 3],
  ["tests/api/checkins.test.ts", 1, 38],
];
const TEST_RUN = [
  "",
  `${c.gray}> tideline@0.1.0 test${c.reset}`,
  `${c.gray}> vitest run${c.reset}`,
  "",
  `${c.bold}${c.cyan} RUN ${c.reset} ${c.cyan}v3.2.4${c.reset} ${c.gray}${MOCK_REPO}${c.reset}`,
  "",
  ...TEST_FILES.map(([f, n, ms]) => ` ${c.green}✓${c.reset} ${f} ${c.gray}(${n} test${n === 1 ? "" : "s"})${c.reset} ${c.yellow}${ms}ms${c.reset}`),
  "",
  `${c.dim} Test Files ${c.reset} ${c.bold}${c.brightGreen}7 passed${c.reset}${c.gray} (7)${c.reset}`,
  `${c.dim}      Tests ${c.reset} ${c.bold}${c.brightGreen}24 passed${c.reset}${c.gray} (24)${c.reset}`,
  `${c.dim}   Start at ${c.reset} 09:14:02`,
  `${c.dim}   Duration ${c.reset} 1.21s`,
  "",
];

const HELP = [
  `${c.bold}This is a pretend terminal${c.reset} for the browser preview. In the app it is your real shell.`,
  `Try: ${c.yellow}ls${c.reset}, ${c.yellow}git status${c.reset}, ${c.yellow}git log${c.reset}, ${c.yellow}npm test${c.reset}, ${c.yellow}echo hi${c.reset}, ${c.yellow}clear${c.reset}, ${c.yellow}exit${c.reset}`,
];

function run(s: Session, raw: string) {
  const cmd = raw.trim();
  if (cmd) {
    s.history.push(cmd);
  }
  s.historyAt = s.history.length;
  const done = () => prompt(s);
  const [name, ...rest] = cmd.split(/\s+/);
  const lower = (name ?? "").toLowerCase();
  if (!cmd) return done();
  if (lower === "clear" || lower === "cls") {
    out(s, `${ESC}2J${ESC}3J${ESC}H`);
    return done();
  }
  if (lower === "exit") {
    s.closed = true;
    s.exit.send({ code: 0 });
    return;
  }
  if (lower === "ls" || lower === "dir" || lower === "get-childitem") return stream(s, LS, 8, done);
  if (lower === "pwd") return stream(s, ["", "Path", "----", s.cwd.replace(/\//g, "\\"), ""], 0, done);
  if (lower === "echo" || lower === "write-output") return stream(s, [rest.join(" ").replace(/^["']|["']$/g, "")], 0, done);
  if (lower === "help") return stream(s, HELP, 0, done);
  if (lower === "git" && rest[0] === "status") return stream(s, GIT_STATUS, 6, done);
  if (lower === "git" && rest[0] === "log") return stream(s, GIT_LOG, 6, done);
  if ((lower === "pnpm" || lower === "npm") && rest[0] === "test") return stream(s, TEST_RUN, 70, done);
  stream(
    s,
    [
      `${c.red}${name}: The term '${name}' is not recognized as a name of a cmdlet, function, script file, or executable program.${c.reset}`,
      `${c.red}Check the spelling of the name, or if a path was included, verify that the path is correct and try again.${c.reset}`,
    ],
    0,
    done,
  );
}

function redrawLine(s: Session) {
  // Carriage return, reprint the prompt and the line, clear to the end, then move the cursor back.
  out(s, "\r");
  prompt(s);
  out(s, s.line + `${ESC}K`);
  const back = s.line.length - s.cursor;
  if (back > 0) out(s, `${ESC}${back}D`);
}

function input(s: Session, data: string) {
  if (s.closed || s.busy) {
    if (data === "\x03" && s.busy) out(s, "^C");
    return;
  }
  // Escape sequences for arrows arrive whole.
  if (data === `${ESC}A` || data === `${ESC}B`) {
    if (!s.history.length) return;
    s.historyAt = Math.max(0, Math.min(s.history.length, s.historyAt + (data === `${ESC}A` ? -1 : 1)));
    s.line = s.history[s.historyAt] ?? "";
    s.cursor = s.line.length;
    return redrawLine(s);
  }
  if (data === `${ESC}D`) {
    if (s.cursor > 0) {
      s.cursor--;
      out(s, data);
    }
    return;
  }
  if (data === `${ESC}C`) {
    if (s.cursor < s.line.length) {
      s.cursor++;
      out(s, data);
    }
    return;
  }
  if (data.startsWith("\x1b")) return;
  for (const ch of data) {
    if (ch === "\r") {
      out(s, "\r\n");
      const line = s.line;
      s.line = "";
      s.cursor = 0;
      run(s, line);
    } else if (ch === "\x7f" || ch === "\b") {
      if (s.cursor > 0) {
        s.line = s.line.slice(0, s.cursor - 1) + s.line.slice(s.cursor);
        s.cursor--;
        redrawLine(s);
      }
    } else if (ch === "\x03") {
      out(s, "^C\r\n");
      s.line = "";
      s.cursor = 0;
      prompt(s);
    } else if (ch === "\x0c") {
      out(s, `${ESC}2J${ESC}H`);
      redrawLine(s);
    } else if (ch >= " ") {
      s.line = s.line.slice(0, s.cursor) + ch + s.line.slice(s.cursor);
      s.cursor++;
      if (s.cursor === s.line.length) out(s, ch);
      else redrawLine(s);
    }
  }
}

function register() {
  registerMock("term_open", (a): TermInfo => {
    if (scenario === "error") throw new Error("Could not start pwsh: the shell was not found on PATH.");
    const opts = a.opts as TermOpts;
    const id = `term-${++nextId}`;
    const s: Session = {
      id, cwd: opts.cwd || "C:/Users/you", data: a.onData as MockChannel<Uint8Array>, exit: a.onExit as MockChannel<TermExit>,
      line: "", cursor: 0, history: [], historyAt: 0, busy: false, closed: false,
    };
    sessions.set(id, s);
    // The backend answers before the first bytes arrive.
    setTimeout(() => {
      out(s, `PowerShell 7.5.0\n${c.gray}Type ${c.reset}help${c.gray} to see what this preview terminal can do.${c.reset}\n\n`);
      // The first terminal in the demo project opens with an earlier test run as scrollback.
      if (scenario !== "empty" && !scrollbackShown && s.cwd.replace(/\\/g, "/").toLowerCase() === MOCK_REPO.toLowerCase()) {
        scrollbackShown = true;
        prompt(s);
        out(s, "npm test\n" + TEST_RUN.join("\n") + "\n");
      }
      prompt(s);
    }, 30);
    return { term_id: id, shell: opts.shell || "pwsh", pid: 4100 + nextId * 12 };
  });
  registerMock("term_write", (a) => {
    const s = sessions.get(String(a.termId));
    if (s) input(s, String(a.data));
  });
  registerMock("term_resize", () => undefined);
  registerMock("term_ack", () => undefined);
  registerMock("term_close", (a) => {
    const s = sessions.get(String(a.termId));
    if (s) s.closed = true;
    sessions.delete(String(a.termId));
  });
}

queueMicrotask(register);
