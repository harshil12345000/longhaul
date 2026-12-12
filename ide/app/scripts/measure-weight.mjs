// Weight oracle for the real window. Launches the Longhaul app executable, waits for it to paint, then measures
//   - time to first paint,
//   - idle CPU of the WHOLE process tree (the app plus every msedgewebview2.exe below it), averaged over a window of
//     60 seconds from the sum of TotalProcessorTime deltas (never an instantaneous percent),
//   - private working set and commit (private bytes) of the whole tree, from Win32_PerfRawData_PerfProc_Process,
// writes ide/reports/weight.json and fails (exit 1) when a limit is broken. The tree is always killed at the end.
//
//   node ide/app/scripts/measure-weight.mjs [--debug] [--allow-debug] [--exe <path>] [--seconds 60]
//        [--settle 20] [--interval 5] [--windows 1] [--out <weight.json>] [--window-timeout 30] [--paint-timeout 20]
//   node ide/app/scripts/measure-weight.mjs --selftest
//
// Limits (the bar from plan unit PS.2, DESIGN 19.1 C-13): idle CPU must stay below 1 percent of one core,
// private working set below 600 MB, and the build must be "release". `--debug` measures target/debug and needs
// `--allow-debug`, which labels the result "debug build, not representative" (the limits still apply).
//
// Exit codes: 0 within limits (or selftest ok), 1 a limit broken or a debug build without --allow-debug,
// 2 could not measure (usage error, exe missing, no window titled Longhaul, tree has no WebView2 process).
//
// How the numbers are made:
//   * tree = Win32_Process walked from the app PID by ParentProcessId (a child must not be older than its parent,
//     so a recycled PID cannot join), never matched by image name, because Teams and Widgets also run WebView2;
//   * CPU = sum over every process in the tree of (CPU time at the last sample minus at the first sample; a process
//     that appeared during the window counts from zero), divided by wall time between the first and last sample.
//     `idle_cpu_percent` is "percent of ONE core" (the stricter reading); the machine wide share is also written;
//   * private working set = sum of WorkingSetPrivate (Task Manager's Memory column), commit = sum of PrivateBytes.
//     Plain Working Set is never summed (shared DLL pages would count once per process);
//   * first paint = spawn until the app window titled "Longhaul" has real pixels (PrintWindow with PW_RENDERFULLCONTENT,
//     at least 6 distinct colors in a grid below the title bar). If pixel capture never works (GPU composited content
//     can come back black) the time of the titled window is used and `first_paint_source` says "window-title".
//     Resolution is about 0.15 s.
// No debug port is opened and WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS is removed, so the idle numbers are not skewed.
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawn, spawnSync, execFile } from "node:child_process";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

const here = path.dirname(fileURLToPath(import.meta.url));
const longhaulRoot = path.resolve(here, "..", "..");
const repoRoot = path.resolve(longhaulRoot, "..");
const LIMITS = { idle_cpu_percent: 1, private_working_set_mb: 600 };
const MB = 1024 * 1024;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ------------------------------------------------------------------------------------------------ arguments
const OPTIONS = {
  selftest: { type: "boolean" }, help: { type: "boolean" }, debug: { type: "boolean" }, "allow-debug": { type: "boolean" },
  exe: { type: "string" }, seconds: { type: "string" }, settle: { type: "string" }, interval: { type: "string" },
  windows: { type: "string" }, out: { type: "string" }, "window-timeout": { type: "string" }, "paint-timeout": { type: "string" },
};
const USAGE = "usage: node measure-weight.mjs [--debug] [--allow-debug] [--exe <path>] [--seconds 60] [--settle 20] [--interval 5] [--windows 1] [--out <file>] | --selftest";

function usageError(msg) { console.error(`measure-weight: ${msg}\n${USAGE}`); process.exit(2); }

function readConfig(argv) {
  let values;
  try { values = parseArgs({ args: argv, options: OPTIONS, strict: true, allowPositionals: false }).values; }
  catch (e) { usageError(e.message); }
  const num = (k, d, min, max) => {
    const raw = values[k]; if (raw === undefined) return d;
    const n = Number(raw);
    if (!Number.isFinite(n) || n < min || n > max) usageError(`--${k} must be a number from ${min} to ${max}, got "${raw}"`);
    return n;
  };
  const debug = !!values.debug;
  const cfg = {
    selftest: !!values.selftest, help: !!values.help, allowDebug: !!values["allow-debug"],
    seconds: num("seconds", 60, 5, 3600), settle: num("settle", 20, 0, 600), interval: num("interval", 5, 1, 60),
    windows: Math.round(num("windows", 1, 1, 9)), windowTimeout: num("window-timeout", 30, 5, 300), paintTimeout: num("paint-timeout", 20, 1, 300),
    out: values.out ? path.resolve(values.out) : null,
  };
  const defaultExe = path.join(longhaulRoot, "target", debug ? "debug" : "release", "longhaul-app.exe");
  cfg.exe = path.resolve(values.exe ?? defaultExe);
  const norm = cfg.exe.replace(/\\/g, "/").toLowerCase();
  cfg.build = norm.includes("/target/debug/") ? "debug" : norm.includes("/target/release/") ? "release" : debug ? "debug" : "release";
  if (debug && norm.includes("/target/release/")) usageError("--debug conflicts with an --exe inside target/release");
  cfg.shortWindow = cfg.seconds < 60;
  return cfg;
}

// ------------------------------------------------------------------------------------------------ PowerShell helpers
const SAMPLE_PS1 = String.raw`param([Parameter(Mandatory=$true)][int]$RootPid)
$ErrorActionPreference = 'Stop'
$all = @(Get-CimInstance -ClassName Win32_Process)
$tCpu = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
$byParent = @{}
foreach ($p in $all) {
  $k = [int]$p.ParentProcessId
  if (-not $byParent.ContainsKey($k)) { $byParent[$k] = New-Object System.Collections.ArrayList }
  [void]$byParent[$k].Add($p)
}
$tree = New-Object System.Collections.ArrayList
$seen = New-Object 'System.Collections.Generic.HashSet[int]'
$root = $all | Where-Object { [int]$_.ProcessId -eq $RootPid } | Select-Object -First 1
if ($root) {
  [void]$tree.Add($root); [void]$seen.Add([int]$root.ProcessId)
  $queue = New-Object System.Collections.Queue
  $queue.Enqueue($root)
  while ($queue.Count -gt 0) {
    $cur = $queue.Dequeue()
    $kids = $byParent[[int]$cur.ProcessId]
    if ($kids) {
      foreach ($c in $kids) {
        if ($c.CreationDate -ge $cur.CreationDate -and $seen.Add([int]$c.ProcessId)) { [void]$tree.Add($c); $queue.Enqueue($c) }
      }
    }
  }
}
$perf = @{}
if ($tree.Count -gt 0) {
  $filter = (@($tree | ForEach-Object { 'IDProcess=' + [int]$_.ProcessId }) -join ' OR ')
  foreach ($r in @(Get-CimInstance -ClassName Win32_PerfRawData_PerfProc_Process -Filter $filter)) { $perf[[int]$r.IDProcess] = $r }
}
$tMem = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
$procs = @(foreach ($p in $tree) {
  $pf = $perf[[int]$p.ProcessId]
  $pws = $null; $priv = $null
  if ($pf) { $pws = [uint64]$pf.WorkingSetPrivate; $priv = [uint64]$pf.PrivateBytes }
  [pscustomobject]@{
    pid = [int]$p.ProcessId; ppid = [int]$p.ParentProcessId; name = [string]$p.Name
    created = ([DateTimeOffset]$p.CreationDate).ToUnixTimeMilliseconds()
    cpu100ns = ([uint64]$p.KernelModeTime + [uint64]$p.UserModeTime)
    pws = $pws; priv = $priv; path = [string]$p.ExecutablePath
  }
})
[pscustomobject]@{ t = $tCpu; tMem = $tMem; root = $RootPid; procs = $procs } | ConvertTo-Json -Depth 4 -Compress
`;

const WATCH_PS1 = String.raw`param([string]$Title = 'Longhaul', [int]$WindowTimeoutMs = 30000, [int]$PaintTimeoutMs = 20000)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public struct RWRect { public int L, T, R, B; }
public static class RW {
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc p, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder sb, int n);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RWRect r);
  [DllImport("user32.dll")] public static extern IntPtr SetProcessDpiAwarenessContext(IntPtr v);
  public static IntPtr Find(uint pid, string prefix) {
    IntPtr found = IntPtr.Zero;
    EnumWindows(delegate (IntPtr h, IntPtr l) {
      uint p; GetWindowThreadProcessId(h, out p);
      if (p != pid || !IsWindowVisible(h)) return true;
      StringBuilder sb = new StringBuilder(256); GetWindowText(h, sb, 256);
      if (sb.ToString().StartsWith(prefix, StringComparison.OrdinalIgnoreCase)) { found = h; return false; }
      return true;
    }, IntPtr.Zero);
    return found;
  }
}
'@
function Out-Line([string]$s) { [Console]::Out.WriteLine($s); [Console]::Out.Flush() }
function Now-Ms { [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds() }
function Get-Distinct($h) {
  $r = New-Object RWRect
  if (-not [RW]::GetWindowRect($h, [ref]$r)) { return -1 }
  $w = $r.R - $r.L; $ht = $r.B - $r.T
  if ($w -lt 200 -or $ht -lt 200) { return -1 }
  $bmp = New-Object System.Drawing.Bitmap $w, $ht
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $dc = $g.GetHdc()
  $ok = [RW]::PrintWindow($h, $dc, 2)
  $g.ReleaseHdc($dc); $g.Dispose()
  if (-not $ok) { $bmp.Dispose(); return -1 }
  $set = New-Object 'System.Collections.Generic.HashSet[int]'
  for ($yi = 0; $yi -lt 24; $yi++) {
    for ($xi = 0; $xi -lt 40; $xi++) {
      $x = [int](($xi + 0.5) * $w / 40)
      $y = [int](60 + ($yi + 0.5) * ($ht - 60) / 24)
      $c = $bmp.GetPixel($x, $y)
      [void]$set.Add((($c.R -shr 4) -shl 8) -bor (($c.G -shr 4) -shl 4) -bor ($c.B -shr 4))
    }
  }
  $bmp.Dispose()
  return $set.Count
}
try { [void][RW]::SetProcessDpiAwarenessContext([IntPtr](-4)) } catch { }
Out-Line 'READY'
$line = [Console]::In.ReadLine()
if (-not $line -or -not $line.StartsWith('PID ')) { Out-Line 'ERROR no pid'; exit 2 }
$target = [uint32]$line.Substring(4)
$deadline = (Now-Ms) + $WindowTimeoutMs
$h = [IntPtr]::Zero
while ((Now-Ms) -lt $deadline) {
  $h = [RW]::Find($target, $Title)
  if ($h -ne [IntPtr]::Zero) { break }
  Start-Sleep -Milliseconds 10
}
if ($h -eq [IntPtr]::Zero) { Out-Line 'TIMEOUT window'; exit 3 }
Out-Line ('WINDOW ' + (Now-Ms))
$deadline = (Now-Ms) + $PaintTimeoutMs
while ((Now-Ms) -lt $deadline) {
  $d = Get-Distinct $h
  if ($d -ge 6) { Out-Line ('PAINT ' + (Now-Ms) + ' ' + $d); exit 0 }
  Start-Sleep -Milliseconds 40
}
Out-Line 'TIMEOUT paint'
exit 0
`;

const SWEEP_PS1 = String.raw`param([Parameter(Mandatory=$true)][string]$Needle)
$n = 0
foreach ($p in @(Get-CimInstance -ClassName Win32_Process -Filter "Name='msedgewebview2.exe'")) {
  if ($p.CommandLine -and $p.CommandLine.IndexOf($Needle, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
    Stop-Process -Id ([int]$p.ProcessId) -Force -ErrorAction SilentlyContinue; $n++
  }
}
Write-Output $n
`;

const PS_ARGS = ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"];

function runPs(file, argv = [], timeoutMs = 45000) {
  return new Promise((resolve, reject) => {
    execFile("powershell.exe", [...PS_ARGS, file, ...argv], { windowsHide: true, maxBuffer: 32 * MB, timeout: timeoutMs }, (err, stdout, stderr) => {
      if (err) { err.message += `\n${String(stderr || "").trim()}`; reject(err); } else resolve(stdout);
    });
  });
}

async function sampleTree(samplePs1, rootPid) {
  const out = await runPs(samplePs1, ["-RootPid", String(rootPid)]);
  const j = JSON.parse(out);
  j.procs = [].concat(j.procs ?? []).filter(Boolean);
  return j;
}

function writeHelpers(dir) {
  fs.mkdirSync(dir, { recursive: true });
  const files = { sample: path.join(dir, "sample-tree.ps1"), watch: path.join(dir, "watch-window.ps1"), sweep: path.join(dir, "sweep.ps1") };
  // Windows PowerShell 5.1 reads a script without a byte order mark as ANSI, so write one; the scripts are ASCII anyway.
  fs.writeFileSync(files.sample, "﻿" + SAMPLE_PS1);
  fs.writeFileSync(files.watch, "﻿" + WATCH_PS1);
  fs.writeFileSync(files.sweep, "﻿" + SWEEP_PS1);
  return files;
}

function killTreeSync(pid, helpers, needle) {
  if (pid) spawnSync("taskkill", ["/PID", String(pid), "/T", "/F"], { stdio: "ignore", windowsHide: true });
  if (helpers && needle) spawnSync("powershell.exe", [...PS_ARGS, helpers.sweep, "-Needle", needle], { stdio: "ignore", windowsHide: true, timeout: 30000 });
}

function rmTree(dir) {
  for (let i = 0; i < 6; i++) {
    try { fs.rmSync(dir, { recursive: true, force: true, maxRetries: 3, retryDelay: 200 }); return true; } catch { Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 400); }
  }
  return !fs.existsSync(dir);
}

// ------------------------------------------------------------------------------------------------ pure maths
/** CPU used by every process of the tree between the first and last sample. Samples are in time order. */
export function cpuStats(samples) {
  if (samples.length < 2) throw new Error("need at least two samples");
  const t0 = samples[0].t;
  const first = new Map(); const last = new Map();
  samples.forEach((s, i) => {
    for (const p of s.procs) {
      const k = `${p.pid}:${p.created}`;
      // A process that started after the window opened counts from zero; one that was already running counts from its first sighting.
      if (!first.has(k)) first.set(k, i === 0 || p.created < t0 ? p.cpu100ns : 0);
      last.set(k, p.cpu100ns);
    }
  });
  let cpu100ns = 0;
  for (const [k, v] of last) cpu100ns += Math.max(0, v - first.get(k));
  const wallMs = samples[samples.length - 1].t - t0;
  const cpuMs = cpu100ns / 1e4;
  const cores = os.cpus().length || 1;
  return { cpuMs, wallMs, percentOfCore: (100 * cpuMs) / wallMs, percentOfMachine: (100 * cpuMs) / wallMs / cores };
}

export function memoryStats(sample) {
  let pws = 0, priv = 0, missing = 0; const byName = {};
  for (const p of sample.procs) {
    if (p.pws == null || p.priv == null) { missing++; } else { pws += p.pws; priv += p.priv; }
    byName[p.name.toLowerCase()] = (byName[p.name.toLowerCase()] ?? 0) + 1;
  }
  return { privateWorkingSetMb: pws / MB, commitMb: priv / MB, processCount: sample.procs.length, missing, byName };
}

export function median(xs) { const s = [...xs].sort((a, b) => a - b); const n = s.length; return n % 2 ? s[(n - 1) / 2] : (s[n / 2 - 1] + s[n / 2]) / 2; }

/** Applies the limits. Returns the list of broken rules (empty means pass). */
export function judge({ build, allowDebug, idleCpuPercent, privateWorkingSetMb }, limits = LIMITS) {
  const broken = [];
  if (build === "debug" && !allowDebug) broken.push("the build is debug, which is not representative (use the release build, or pass --allow-debug to label a debug result)");
  if (idleCpuPercent >= limits.idle_cpu_percent) broken.push(`idle CPU ${idleCpuPercent.toFixed(2)} percent of one core is not below ${limits.idle_cpu_percent} percent`);
  if (privateWorkingSetMb >= limits.private_working_set_mb) broken.push(`private working set ${privateWorkingSetMb.toFixed(1)} MB is not below ${limits.private_working_set_mb} MB`);
  return broken;
}

function machineInfo() {
  const cpus = os.cpus();
  return { os: `${os.type()} ${os.release()} (${os.version()})`, arch: os.arch(), cpu_model: cpus[0]?.model?.trim() ?? "unknown", logical_cpus: cpus.length, total_ram_gb: Math.round((os.totalmem() / 1024 ** 3) * 10) / 10, node: process.version, host: os.hostname() };
}

// ------------------------------------------------------------------------------------------------ the measurement
async function measure(cfg) {
  const work = fs.mkdtempSync(path.join(os.tmpdir(), "longhaul-weight-"));
  const dataDir = path.join(work, "data");
  const udf = path.join(work, "webview2");
  fs.mkdirSync(dataDir); fs.mkdirSync(udf);
  const helpers = writeHelpers(path.join(work, "ps"));
  const env = { ...process.env, LONGHAUL_E2E: "1", LONGHAUL_DATA_DIR: dataDir, WEBVIEW2_USER_DATA_FOLDER: udf };
  delete env.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS; // no debug port while measuring idle weight
  delete env.LONGHAUL_ALLOW_SELF;

  let app = null, watcher = null, cleaned = false;
  const cleanup = () => {
    if (cleaned) return; cleaned = true;
    try { watcher?.kill(); } catch { /* already gone */ }
    killTreeSync(app?.pid, helpers, udf);
    const gone = rmTree(work);
    if (!gone) console.error(`measure-weight: could not delete ${work} (files still open); it only holds throwaway data`);
  };
  process.on("exit", cleanup);
  for (const sig of ["SIGINT", "SIGTERM", "SIGBREAK"]) process.on(sig, () => { cleanup(); process.exit(130); });

  try {
    // 1. watcher first (its compile takes a second), so the window is seen the moment it appears
    watcher = spawn("powershell.exe", [...PS_ARGS, helpers.watch, "-WindowTimeoutMs", String(cfg.windowTimeout * 1000), "-PaintTimeoutMs", String(cfg.paintTimeout * 1000)], { stdio: ["pipe", "pipe", "pipe"], windowsHide: true });
    const lines = []; const waiters = [];
    let buf = ""; let watcherErr = "";
    watcher.stdout.on("data", (d) => { buf += d; let i; while ((i = buf.indexOf("\n")) >= 0) { const l = buf.slice(0, i).trim(); buf = buf.slice(i + 1); if (l) { lines.push(l); waiters.splice(0).forEach((w) => w()); } } });
    watcher.stderr.on("data", (d) => { watcherErr += d; });
    const nextLine = async (prefix, timeoutMs) => {
      const end = Date.now() + timeoutMs;
      for (;;) {
        const hit = lines.find((l) => l.startsWith(prefix));
        if (hit) return hit;
        const bad = lines.find((l) => l.startsWith("TIMEOUT") || l.startsWith("ERROR"));
        if (bad && !prefix.startsWith("TIMEOUT")) return bad;
        if (Date.now() > end) return null;
        await Promise.race([new Promise((r) => waiters.push(r)), sleep(100)]);
      }
    };
    if (!(await nextLine("READY", 30000))) throw Object.assign(new Error(`the window watcher did not start: ${watcherErr.trim().slice(0, 400)}`), { exit: 2 });

    // 2. launch
    const startedAt = Date.now();
    app = spawn(cfg.exe, [], { cwd: work, env, stdio: "ignore", windowsHide: false });
    let appExit = null;
    app.once("exit", (code, sig) => { appExit = { code, sig }; });
    app.once("error", (e) => { appExit = { code: -1, sig: String(e.message) }; });
    await sleep(0);
    if (appExit) throw Object.assign(new Error(`could not start ${cfg.exe}: ${appExit.sig}`), { exit: 2 });
    watcher.stdin.write(`PID ${app.pid}\n`);

    // 3. first paint
    const w = await nextLine("WINDOW", cfg.windowTimeout * 1000 + 5000);
    if (!w || !w.startsWith("WINDOW")) throw Object.assign(new Error(appExit ? `the app exited (code ${appExit.code}) before it showed a window titled Longhaul` : `no window titled Longhaul appeared within ${cfg.windowTimeout} s`), { exit: 2 });
    const windowMs = Number(w.split(" ")[1]) - startedAt;
    const p = await nextLine("PAINT", cfg.paintTimeout * 1000 + 5000);
    const painted = p && p.startsWith("PAINT");
    const firstPaintMs = painted ? Number(p.split(" ")[1]) - startedAt : windowMs;
    const firstPaintSource = painted ? "content-pixels" : "window-title";
    console.log(`first paint ${firstPaintMs} ms (${firstPaintSource}; window titled Longhaul after ${windowMs} ms)`);
    try { watcher.kill(); } catch { /* done */ }

    // 4. settle, then sample the tree
    console.log(`settling ${cfg.settle} s, then ${cfg.windows} idle window(s) of ${cfg.seconds} s, one sample every ${cfg.interval} s`);
    const settleEnd = Date.now() + cfg.settle * 1000;
    while (Date.now() < settleEnd) { if (appExit) throw Object.assign(new Error(`the app exited (code ${appExit.code}) while settling`), { exit: 2 }); await sleep(250); }
    const steps = Math.round(cfg.seconds / cfg.interval);
    const samples = [];
    const base = Date.now();
    for (let i = 0; i <= cfg.windows * steps; i++) {
      const wait = base + i * cfg.interval * 1000 - Date.now();
      if (wait > 0) await sleep(wait);
      if (appExit) throw Object.assign(new Error(`the app exited (code ${appExit.code}) during the idle window`), { exit: 2 });
      const s = await sampleTree(helpers.sample, app.pid);
      if (!s.procs.some((q) => q.pid === app.pid)) throw Object.assign(new Error("the app process vanished from the process table"), { exit: 2 });
      samples.push(s);
      process.stdout.write(i === cfg.windows * steps ? ".\n" : ".");
    }

    // 5. numbers
    const windows = [];
    for (let j = 0; j < cfg.windows; j++) {
      const slice = samples.slice(j * steps, (j + 1) * steps + 1);
      const cpu = cpuStats(slice);
      const mem = memoryStats(slice[slice.length - 1]);
      windows.push({ cpu_percent_of_core: round(cpu.percentOfCore, 3), cpu_percent_of_machine: round(cpu.percentOfMachine, 4), cpu_ms: Math.round(cpu.cpuMs), wall_ms: Math.round(cpu.wallMs), private_working_set_mb: round(mem.privateWorkingSetMb, 1), commit_mb: round(mem.commitMb, 1), process_count: mem.processCount, processes_without_counters: mem.missing });
    }
    const lastMem = memoryStats(samples[samples.length - 1]);
    const webview = lastMem.byName["msedgewebview2.exe"] ?? 0;
    if (webview === 0) throw Object.assign(new Error("the process tree has no msedgewebview2.exe: the window never loaded WebView2 or the tree walk is wrong, so the weight would be understated"), { exit: 2 });
    const root = samples[samples.length - 1].procs.find((q) => q.pid === app.pid);
    if (root.pws == null) throw Object.assign(new Error("Win32_PerfRawData_PerfProc_Process returned no row for the app process, so memory cannot be measured"), { exit: 2 });
    const peakPws = Math.max(...samples.map((s) => memoryStats(s).privateWorkingSetMb));
    const wv = samples.flatMap((s) => s.procs).map((q) => /EdgeWebView[\\/]Application[\\/]([\d.]+)[\\/]/i.exec(q.path ?? "")?.[1]).find(Boolean) ?? null;

    const result = {
      build: cfg.build,
      label: cfg.build === "debug" ? "debug build, not representative" : null,
      idle_cpu_percent: median(windows.map((x) => x.cpu_percent_of_core)),
      idle_cpu_percent_of_machine: median(windows.map((x) => x.cpu_percent_of_machine)),
      private_working_set_mb: median(windows.map((x) => x.private_working_set_mb)),
      commit_mb: median(windows.map((x) => x.commit_mb)),
      first_paint_ms: firstPaintMs,
      process_count: windows[windows.length - 1].process_count,
      measured_at: new Date().toISOString(),
      machine: machineInfo(),
      details: {
        exe: cfg.exe, first_paint_source: firstPaintSource, window_title_ms: windowMs, settle_s: cfg.settle, idle_window_s: cfg.seconds, sample_interval_s: cfg.interval,
        webview2_process_count: webview, processes_by_name: lastMem.byName, peak_private_working_set_mb: round(peakPws, 1), webview2_runtime_version: wv,
        windows, cpu_note: "idle_cpu_percent is percent of ONE core, from summed process CPU time over the window; the machine wide share is idle_cpu_percent_of_machine",
        limits: LIMITS, short_window: cfg.shortWindow,
      },
    };
    const broken = judge({ build: cfg.build, allowDebug: cfg.allowDebug, idleCpuPercent: result.idle_cpu_percent, privateWorkingSetMb: result.private_working_set_mb });
    result.pass = broken.length === 0;
    result.failures = broken;
    return result;
  } finally {
    cleanup();
  }
}

const round = (x, d) => Math.round(x * 10 ** d) / 10 ** d;

// ------------------------------------------------------------------------------------------------ selftest
async function selftest(cfg) {
  const problems = []; const notes = [];
  const ok = (m) => console.log(`  ok    ${m}`);
  const bad = (m) => { problems.push(m); console.log(`  FAIL  ${m}`); };
  const pending = (m) => { notes.push(m); console.log(`  later ${m}`); };

  console.log("measure-weight selftest: nothing is launched except a throwaway process tree and an off-screen test window");
  console.log(`  would run: ${cfg.exe}`);
  console.log(`  build: ${cfg.build}${cfg.build === "debug" ? (cfg.allowDebug ? " (labelled: debug build, not representative)" : " (would be refused: pass --allow-debug)") : ""}`);
  console.log(`  would: settle ${cfg.settle} s, measure ${cfg.windows} window(s) of ${cfg.seconds} s (sample every ${cfg.interval} s), LONGHAUL_E2E=1 with its own LONGHAUL_DATA_DIR and WEBVIEW2_USER_DATA_FOLDER in a temp folder`);
  console.log(`  would write: ${cfg.out ?? path.join(longhaulRoot, "reports", "weight.json")}${cfg.shortWindow && !cfg.out ? "  (REFUSED: a window shorter than 60 s needs --out)" : ""}`);
  console.log(`  fails (exit 1) at idle CPU >= ${LIMITS.idle_cpu_percent} percent of one core, private working set >= ${LIMITS.private_working_set_mb} MB, or a debug build`);

  if (process.platform !== "win32") { bad("this script measures the Windows app and needs Windows"); return finish(); }
  if (cfg.shortWindow && !cfg.out) bad("--seconds below 60 needs --out, so a short window can never overwrite ide/reports/weight.json");

  // the app
  if (fs.existsSync(cfg.exe)) ok(`app executable exists (${(fs.statSync(cfg.exe).size / MB).toFixed(1)} MB, built ${fs.statSync(cfg.exe).mtime.toISOString()})`);
  else pending(`app executable is not built yet: ${cfg.exe} (a real run would exit 2)`);
  const reportsDir = path.join(longhaulRoot, "reports");
  if (fs.existsSync(reportsDir)) ok("report folder ide/reports exists"); else pending("ide/reports does not exist (a real run creates it)");

  // powershell
  const ps = spawnSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", "$PSVersionTable.PSVersion.ToString()"], { encoding: "utf8", windowsHide: true });
  if (ps.status === 0) ok(`Windows PowerShell ${ps.stdout.trim()} is available`); else { bad("powershell.exe does not run"); return finish(); }

  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "longhaul-weight-selftest-"));
  const helpers = writeHelpers(path.join(tmp, "ps"));
  let treeRoot = null, formProc = null, watcher = null;
  try {
    // pure maths
    const syn = [
      { t: 0, procs: [{ pid: 1, created: -1000, cpu100ns: 1_000_000 }, { pid: 2, created: -500, cpu100ns: 0 }] },
      { t: 30_000, procs: [{ pid: 1, created: -1000, cpu100ns: 1_000_000 + 60_000_000 }, { pid: 2, created: -500, cpu100ns: 20_000_000 }, { pid: 3, created: 20_000, cpu100ns: 10_000_000 }] },
      { t: 60_000, procs: [{ pid: 1, created: -1000, cpu100ns: 1_000_000 + 120_000_000 }, { pid: 3, created: 20_000, cpu100ns: 20_000_000 }] },
    ];
    const c = cpuStats(syn); // pid1 12.0 s, pid2 last seen 2.0 s, pid3 2.0 s (from zero) => 16 s over 60 s
    if (Math.abs(c.percentOfCore - (16 / 60) * 100) < 1e-6) ok("CPU maths: process that joins counts from zero, one that exits keeps its CPU (26.67 percent of a core)"); else bad(`CPU maths wrong: ${c.percentOfCore}`);
    const j1 = judge({ build: "release", allowDebug: false, idleCpuPercent: 0.99, privateWorkingSetMb: 599.9 });
    const j2 = judge({ build: "release", allowDebug: false, idleCpuPercent: 1.0, privateWorkingSetMb: 100 });
    const j3 = judge({ build: "release", allowDebug: false, idleCpuPercent: 0.1, privateWorkingSetMb: 600 });
    const j4 = judge({ build: "debug", allowDebug: false, idleCpuPercent: 0.1, privateWorkingSetMb: 100 });
    const j5 = judge({ build: "debug", allowDebug: true, idleCpuPercent: 0.1, privateWorkingSetMb: 100 });
    if (!j1.length && j2.length === 1 && j3.length === 1 && j4.length === 1 && !j5.length) ok("limits: 0.99 percent and 599.9 MB pass; 1.0 percent, 600 MB and a debug build fail; --allow-debug lets a debug build through"); else bad(`limit rules wrong: ${JSON.stringify([j1, j2, j3, j4, j5])}`);

    // the sampler on a real three level tree: parent -> child (busy 12 s) -> grandchild. Windows adds a conhost.exe per console child, so count node.exe.
    const grand = "setTimeout(()=>{},60000)";
    const child = `const {spawn}=require('node:child_process');spawn(process.execPath,['-e',${JSON.stringify(grand)}],{stdio:'ignore'});const e=Date.now()+12000;while(Date.now()<e){};setTimeout(()=>{},60000)`;
    const parent = `const {spawn}=require('node:child_process');spawn(process.execPath,['-e',${JSON.stringify(child)}],{stdio:'ignore'});setTimeout(()=>{},60000)`;
    treeRoot = spawn(process.execPath, ["-e", parent], { stdio: "ignore", windowsHide: true });
    let s1 = null; const until = Date.now() + 15000;
    while (Date.now() < until) { await sleep(400); s1 = await sampleTree(helpers.sample, treeRoot.pid); if (s1.procs.filter((q) => q.name === "node.exe").length >= 3) break; }
    if (s1 && s1.procs.filter((q) => q.name === "node.exe").length === 3 && s1.procs[0].pid === treeRoot.pid) ok(`process tree walk finds app, child and grandchild by parent id (${s1.procs.length} processes with console hosts)`);
    else bad(`process tree walk found ${s1?.procs.map((q) => q.name).join(",") ?? "nothing"}, wanted 3 node.exe`);
    if (s1 && s1.procs.every((q) => q.pws > 0 && q.priv > 0 && q.created > 0 && q.cpu100ns >= 0)) ok(`per process counters present (private working set ${(memoryStats(s1).privateWorkingSetMb).toFixed(1)} MB, commit ${(memoryStats(s1).commitMb).toFixed(1)} MB for 3 node processes)`);
    else bad("WorkingSetPrivate or PrivateBytes missing from Win32_PerfRawData_PerfProc_Process");
    await sleep(1200);
    const s2 = await sampleTree(helpers.sample, treeRoot.pid);
    const cs = s1 ? cpuStats([s1, s2]) : null;
    if (cs && cs.percentOfCore > 50 && cs.percentOfCore < 130) ok(`CPU time is read from the tree (a busy child shows ${cs.percentOfCore.toFixed(0)} percent of a core over ${(cs.wallMs / 1000).toFixed(1)} s)`);
    else bad(`CPU time not read correctly: ${cs ? cs.percentOfCore.toFixed(1) : "no sample"} percent for a busy child (wanted 50 to 130)`);
    killTreeSync(treeRoot.pid);
    await sleep(500);
    const s3 = await sampleTree(helpers.sample, treeRoot.pid);
    if (s3.procs.length === 0) ok("taskkill /T /F removes the whole tree"); else bad(`tree not fully killed: ${s3.procs.length} processes left`);

    // the window watcher on an off-screen test window titled "Longhaul selftest"
    const formPs1 = path.join(tmp, "form.ps1");
    fs.writeFileSync(formPs1, "﻿" + String.raw`Add-Type -AssemblyName System.Windows.Forms
$f = New-Object System.Windows.Forms.Form
$f.Text = 'Longhaul selftest window'
$f.StartPosition = 'Manual'
$f.Location = New-Object System.Drawing.Point(-20000, -20000)
$f.Size = New-Object System.Drawing.Size(320, 260)
$f.ShowInTaskbar = $false
[System.Windows.Forms.Application]::Run($f)
`);
    formProc = spawn("powershell.exe", [...PS_ARGS, formPs1], { stdio: "ignore", windowsHide: false });
    watcher = spawn("powershell.exe", [...PS_ARGS, helpers.watch, "-WindowTimeoutMs", "15000", "-PaintTimeoutMs", "1500"], { stdio: ["pipe", "pipe", "pipe"], windowsHide: true });
    let out = ""; let err = "";
    watcher.stdout.on("data", (d) => { out += d; }); watcher.stderr.on("data", (d) => { err += d; });
    const waitFor = async (re, ms) => { const end = Date.now() + ms; while (Date.now() < end) { if (re.test(out)) return true; await sleep(100); } return re.test(out); };
    if (!(await waitFor(/READY/, 30000))) bad(`window watcher did not start: ${err.trim().slice(0, 300)}`);
    else {
      watcher.stdin.write(`PID ${formProc.pid}\n`);
      if (await waitFor(/WINDOW \d+/, 16000)) ok("window watcher finds a visible window of the right process whose title starts with Longhaul"); else bad(`window watcher never saw the test window: ${out.trim()} ${err.trim().slice(0, 300)}`);
      await waitFor(/PAINT|TIMEOUT paint/, 4000);
      if (/TIMEOUT paint|PAINT \d+/.test(out)) ok(`pixel probe runs (${/PAINT/.test(out) ? "reported painted" : "a blank window is not reported as painted"})`); else bad(`pixel probe did not finish: ${out.trim()} ${err.trim().slice(0, 300)}`);
    }
  } catch (e) {
    bad(`selftest crashed: ${e.stack || e.message}`);
  } finally {
    try { watcher?.kill(); } catch { /* done */ }
    if (formProc) spawnSync("taskkill", ["/PID", String(formProc.pid), "/T", "/F"], { stdio: "ignore", windowsHide: true });
    if (treeRoot) killTreeSync(treeRoot.pid);
    rmTree(tmp);
  }
  return finish();

  function finish() {
    if (problems.length) { console.error(`measure-weight selftest FAILED:\n  ${problems.join("\n  ")}`); return 1; }
    console.log(`measure-weight selftest OK${notes.length ? ` (${notes.length} prerequisite(s) not available yet, listed as "later")` : ""}`);
    return 0;
  }
}

// ------------------------------------------------------------------------------------------------ main
const isMain = process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) {
  const cfg = readConfig(process.argv.slice(2));
  if (cfg.help) { console.log(USAGE); process.exit(0); }
  if (cfg.selftest) process.exit(await selftest(cfg));

  if (process.platform !== "win32") usageError("this script measures the Windows app and needs Windows");
  if (cfg.build === "debug" && !cfg.allowDebug) { console.error("measure-weight FAILED: the build is debug, which is not representative. Measure the release build (target/release/longhaul-app.exe), or pass --allow-debug to label the result \"debug build, not representative\"."); process.exit(1); }
  if (cfg.shortWindow && !cfg.out) usageError("--seconds below 60 may not overwrite ide/reports/weight.json; pass --out <file> for a short trial");
  if (!fs.existsSync(cfg.exe)) { console.error(`measure-weight: the app is not built: ${cfg.exe}\n  build it with: pnpm --dir ide/app tauri build --no-bundle${cfg.build === "debug" ? " --debug" : ""}`); process.exit(2); }

  let result;
  try { result = await measure(cfg); }
  catch (e) { console.error(`measure-weight: could not measure: ${e.message}`); process.exit(e.exit ?? 2); }

  const outFile = cfg.out ?? path.join(longhaulRoot, "reports", "weight.json");
  fs.mkdirSync(path.dirname(outFile), { recursive: true });
  fs.writeFileSync(outFile, JSON.stringify(result, null, 2) + "\n");
  console.log(`build ${result.build}${result.label ? ` (${result.label})` : ""}: idle CPU ${result.idle_cpu_percent} percent of one core (${result.idle_cpu_percent_of_machine} percent of the machine), private working set ${result.private_working_set_mb} MB, commit ${result.commit_mb} MB, ${result.process_count} processes, first paint ${result.first_paint_ms} ms`);
  console.log(`written ${outFile}`);
  if (!result.pass) { console.error(`measure-weight FAILED:\n  ${result.failures.join("\n  ")}`); process.exit(1); }
  console.log("measure-weight OK: within limits");
}
