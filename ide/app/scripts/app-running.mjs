// Liveness check for the desktop app. Exit 0 only if a process named longhaul-app.exe is alive AND its main
// (top level) window is titled "Longhaul". Reads the window title through PowerShell, so it needs no browser.
//
//   node ide/app/scripts/app-running.mjs              -> exit 0 running, 1 not running, 2 query failed
//   node ide/app/scripts/app-running.mjs --selftest   -> checks the PowerShell queries work, exit 0
//
// Also imported by e2e-app.mjs (windowsOf, processTree), so the main block runs only when invoked directly.
import { execFileSync } from "node:child_process";
import { pathToFileURL } from "node:url";

export const PROCESS_NAME = "longhaul-app";
export const WINDOW_TITLE = "Longhaul";

/** Runs a PowerShell script and returns its stdout. Throws on a non zero exit or a timeout. */
export function ps(script, timeout = 30000) {
  return execFileSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script], {
    encoding: "utf8", windowsHide: true, timeout, maxBuffer: 64 * 1024 * 1024,
  });
}

const asArray = (out) => {
  const t = out.trim();
  if (!t) return [];
  const v = JSON.parse(t);
  return Array.isArray(v) ? v : [v];
};

/** Every live process with this name and its main window: [{ pid, title, handle }]. */
export function windowsOf(name = PROCESS_NAME) {
  if (!/^[\w.-]+$/.test(name)) throw new Error(`bad process name: ${name}`);
  return asArray(ps(
    `ConvertTo-Json -Compress -InputObject @(Get-Process -Name '${name}' -ErrorAction SilentlyContinue | ` +
    `ForEach-Object { [pscustomobject]@{ pid = $_.Id; title = $_.MainWindowTitle; handle = [int64]$_.MainWindowHandle } })`,
  )).map((w) => ({ pid: Number(w.pid), title: String(w.title ?? ""), handle: Number(w.handle) }));
}

/** Every process on the machine: [{ pid, ppid, name, created }]. `created` tells a reused PID apart. */
export function processTable() {
  return asArray(ps(
    "ConvertTo-Json -Compress -InputObject @(Get-CimInstance Win32_Process | ForEach-Object { " +
    "[pscustomobject]@{ pid = $_.ProcessId; ppid = $_.ParentProcessId; name = $_.Name; created = [string]$_.CreationDate.ToFileTimeUtc() } })",
    60000,
  )).map((p) => ({ pid: Number(p.pid), ppid: Number(p.ppid), name: String(p.name ?? ""), created: String(p.created ?? "") }));
}

/** All descendants of `rootPid` (not the root itself), from one process table snapshot. */
export function descendants(rootPid, table = processTable()) {
  const out = [];
  const seen = new Set([rootPid]);
  const queue = [rootPid];
  while (queue.length) {
    const parent = queue.shift();
    for (const p of table) {
      if (p.ppid === parent && !seen.has(p.pid)) {
        seen.add(p.pid); out.push(p); queue.push(p.pid);
      }
    }
  }
  return out;
}

export function isRunning() {
  const wins = windowsOf();
  return { ok: wins.some((w) => w.title === WINDOW_TITLE && w.handle !== 0), processes: wins };
}

const invokedDirectly = process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href;
if (invokedDirectly) {
  const args = process.argv.slice(2);
  const unknown = args.filter((a) => a !== "--selftest");
  if (unknown.length) { console.error(`app-running: unknown argument(s): ${unknown.join(" ")}`); process.exit(2); }
  if (args.includes("--selftest")) {
    try {
      // The PowerShell that runs the query is itself alive, so the same query must find it.
      const self = windowsOf("powershell");
      if (!self.length || !self.every((w) => Number.isInteger(w.pid) && w.pid > 0)) throw new Error("process query returned nothing for powershell");
      const app = windowsOf(PROCESS_NAME);
      const table = processTable();
      if (!table.some((p) => p.pid === process.pid)) throw new Error("process table does not contain this node process");
      console.log(`app-running selftest OK: window title query works (${self.length} powershell process(es) seen), ` +
        `${app.length} ${PROCESS_NAME}.exe process(es) now, process table has ${table.length} entries`);
      process.exit(0);
    } catch (e) {
      console.error(`app-running selftest FAILED: ${e.message}`);
      process.exit(1);
    }
  }
  let res;
  try { res = isRunning(); } catch (e) { console.error(`app-running: query failed: ${e.message}`); process.exit(2); }
  console.log(JSON.stringify(res));
  if (!res.ok) {
    console.error(res.processes.length
      ? `${PROCESS_NAME}.exe is alive but no main window is titled "${WINDOW_TITLE}" (titles: ${res.processes.map((w) => JSON.stringify(w.title)).join(", ")})`
      : `no ${PROCESS_NAME}.exe process is alive`);
    process.exit(1);
  }
  process.exit(0);
}
