<#
.SYNOPSIS
  Longhaul outside watchdog. Resumes a dead run with "claude -p --resume". Windows PowerShell 5.1.

.DESCRIPTION
  Run it from Task Scheduler every 5 minutes (see install-watchdog.ps1). For each active run
  directory it checks heartbeat.json. A run is resumed only when ALL of these hold:
    1. state.json status is running or wrapping_up, and there is no STOP file.
    2. The heartbeat is older than (2 x heartbeat_minutes + GraceMinutes).
    3. No live claude process holds the session (command line holds the session id, or the pid in
       heartbeat.json is alive).
    4. No fresh lock: RUN_DIR\.lock is older than LockStaleMinutes, or its pid is dead.
    5. The back off window from watchdog-state.json has passed and the watchdog is not halted.
  Settings come from RUN_DIR\resume.json (never from the command line of a person):
    { "session_id": "", "cwd": "<repo folder>", "claude_path": "claude",
      "permission_mode": "auto", "model": "", "settings": "<settings.json path>",
      "max_budget_usd": null, "prompt": "", "extra_args": [], "env": { } }
  bypassPermissions and --dangerously-skip-permissions are declined.

.PARAMETER RunDir
  One run directory. If omitted, every run under -Root is checked.
.PARAMETER Root
  Folder that holds <repo>\<session> run directories. Default: $env:LONGHAUL_HOME or ~\.longhaul
.PARAMETER GraceMinutes
  Extra minutes on top of 2 x heartbeat before a run counts as dead. Default 10.
.PARAMETER LockStaleMinutes
  Age after which a run lock with a dead pid is reclaimed. Default 20.
.PARAMETER DryRun
  Print every decision and the exact command. Launch nothing, write nothing, remove nothing.
.PARAMETER MaxFailures
  After this many failed resumes in a row, write NEEDS_HUMAN.md and halt. Default 5.
.EXAMPLE
  powershell -NoProfile -File watchdog.ps1 -RunDir C:\runs\repo\night1 -DryRun
#>
[CmdletBinding()]
param(
  [string]$RunDir = '',
  [string]$Root = '',
  [int]$GraceMinutes = 10,
  [int]$LockStaleMinutes = 20,
  [int]$MaxFailures = 5,
  [switch]$DryRun
)

Set-StrictMode -Version 2
$ErrorActionPreference = 'Stop'

function Get-Utc([object]$v) {
  # Windows PowerShell 5.1 turns ISO strings in JSON into local DateTime values. Handle both.
  if ($null -eq $v -or "$v" -eq '') { return $null }
  if ($v -is [datetime]) { return $v.ToUniversalTime() }
  $out = [datetime]::MinValue
  $ok = [datetime]::TryParse([string]$v, [Globalization.CultureInfo]::InvariantCulture, ([Globalization.DateTimeStyles]::AdjustToUniversal -bor [Globalization.DateTimeStyles]::AssumeUniversal), [ref]$out)
  if ($ok) { return $out }
  return $null
}

function Read-JsonFile([string]$path) {
  if (-not (Test-Path -LiteralPath $path)) { return $null }
  try { return (Get-Content -LiteralPath $path -Raw -Encoding UTF8 | ConvertFrom-Json) } catch { return $null }
}

function Get-Prop([object]$obj, [string]$name, [object]$default) {
  if ($null -eq $obj) { return $default }
  $p = $obj.PSObject.Properties[$name]
  if ($null -eq $p -or $null -eq $p.Value) { return $default }
  return $p.Value
}

function Write-Log([string]$runDir, [string]$msg) {
  $line = ('{0} {1}' -f ([datetime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ')), $msg)
  Write-Host $line
  if (-not $script:DryRun) {
    try { Add-Content -LiteralPath (Join-Path $runDir 'watchdog.log') -Value $line -Encoding UTF8 } catch { }
  }
}

function Test-PidAlive([object]$procId) {
  if ($null -eq $procId) { return $false }
  $n = 0
  if (-not [int]::TryParse([string]$procId, [ref]$n)) { return $false }
  if ($n -le 0) { return $false }
  return [bool](Get-Process -Id $n -ErrorAction SilentlyContinue)
}

function Test-SessionHeld([string]$sessionId, [object]$hbPid) {
  # Unverified: whether an interactive claude process shows the session id on its command line.
  # The heartbeat pid is the second signal.
  if ($sessionId) {
    try {
      $procs = Get-CimInstance Win32_Process -ErrorAction Stop | Where-Object { $_.Name -match '^(claude|node|bun)(\.exe)?$' -and $_.CommandLine -and $_.CommandLine.Contains($sessionId) -and $_.ProcessId -ne $PID }
      if ($procs) { return $true }
    } catch { }
  }
  if (Test-PidAlive $hbPid) {
    try {
      $p = Get-Process -Id ([int]$hbPid) -ErrorAction Stop
      if ($p.ProcessName -match 'claude|node|bun') { return $true }
    } catch { }
  }
  return $false
}

function Quote-Arg([string]$a) {
  if ($a -match '[\s"]') { return '"' + ($a -replace '"', '\"') + '"' }
  return $a
}

function Add-JournalStart([string]$runDir, [string]$why, [string]$result) {
  $row = @([datetime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ'), 'start', 'watchdog resume', $why, 'watchdog.log', $result) -join "`t"
  Add-Content -LiteralPath (Join-Path $runDir 'journal.tsv') -Value $row -Encoding UTF8
}

function Invoke-Run([string]$dir) {
  $state = Read-JsonFile (Join-Path $dir 'state.json')
  if ($null -eq $state) { return }
  $status = [string](Get-Prop $state 'status' '')
  if ($status -ne 'running' -and $status -ne 'wrapping_up') { return }
  if (Test-Path -LiteralPath (Join-Path $dir 'STOP')) { Write-Log $dir 'skip: STOP file present'; return }

  $hb = Read-JsonFile (Join-Path $dir 'heartbeat.json')
  $hbMinutes = [int](Get-Prop $state 'heartbeat_minutes' 15)
  if ($hbMinutes -lt 1) { $hbMinutes = 15 }
  $threshold = 2 * $hbMinutes + $GraceMinutes
  $last = $null
  if ($null -ne $hb) { $last = Get-Utc (Get-Prop $hb 'last_tool_ts' $null) }
  if ($null -eq $last) { $last = Get-Utc (Get-Prop $state 'created' $null) }
  if ($null -eq $last) { Write-Log $dir 'skip: no heartbeat and no created time'; return }
  $age = ([datetime]::UtcNow - $last).TotalMinutes
  if ($age -lt $threshold) { Write-Log $dir ('ok: heartbeat age {0:N0} min is under {1} min' -f $age, $threshold); return }

  $wdFile = Join-Path $dir 'watchdog-state.json'
  $wd = Read-JsonFile $wdFile
  $fails = [int](Get-Prop $wd 'fail_count' 0)
  if ([bool](Get-Prop $wd 'halted' $false)) { Write-Log $dir 'skip: watchdog halted after repeated failures. Delete watchdog-state.json to retry.'; return }
  $next = Get-Utc (Get-Prop $wd 'next_try_utc' $null)
  if ($null -ne $next -and [datetime]::UtcNow -lt $next) { Write-Log $dir ('skip: back off until {0:u}' -f $next); return }

  $resume = Read-JsonFile (Join-Path $dir 'resume.json')
  if ($null -eq $resume) { Write-Log $dir 'skip: resume.json is missing or not valid JSON'; return }
  $sid = [string](Get-Prop $resume 'session_id' (Get-Prop $state 'session_id' ''))
  if (-not $sid) { Write-Log $dir 'skip: no session_id in resume.json or state.json'; return }
  if ($sid -notmatch '^[A-Za-z0-9._-]+$') { Write-Log $dir 'skip: session_id has unexpected characters'; return }

  if (Test-SessionHeld $sid (Get-Prop $hb 'pid' $null)) { Write-Log $dir 'skip: a live claude process holds this session (alive but stale heartbeat is a stall, not a crash)'; return }

  $lockFile = Join-Path $dir '.lock'
  if (Test-Path -LiteralPath $lockFile) {
    $lock = Read-JsonFile $lockFile
    $lockTs = $null
    if ($null -ne $lock) { $lockTs = Get-Utc (Get-Prop $lock 'ts' $null) }
    if ($null -eq $lockTs) { $lockTs = (Get-Item -LiteralPath $lockFile).LastWriteTimeUtc }
    $lockAge = ([datetime]::UtcNow - $lockTs).TotalMinutes
    $lockPid = Get-Prop $lock 'pid' $null
    if ($lockAge -lt $LockStaleMinutes -or (Test-PidAlive $lockPid)) { Write-Log $dir ('skip: run lock is fresh ({0:N0} min old)' -f $lockAge); return }
    Write-Log $dir ('lock is stale ({0:N0} min old, owner dead): reclaiming' -f $lockAge)
    if (-not $DryRun) { Remove-Item -LiteralPath $lockFile -Force }
  }

  $mode = [string](Get-Prop $resume 'permission_mode' 'auto')
  $extra = @(@(Get-Prop $resume 'extra_args' @()) | Where-Object { $null -ne $_ })
  if ($mode -eq 'bypassPermissions' -or ($extra -contains '--dangerously-skip-permissions') -or ($extra -contains 'bypassPermissions')) {
    Write-Log $dir 'declined: resume.json asks for bypass mode. Longhaul never resumes in bypass mode.'; return
  }
  $cwd = [string](Get-Prop $resume 'cwd' '')
  if (-not $cwd -or -not (Test-Path -LiteralPath $cwd -PathType Container)) { Write-Log $dir 'skip: resume.json cwd is missing or not a folder'; return }
  $claude = [string](Get-Prop $resume 'claude_path' 'claude')
  $prompt = [string](Get-Prop $resume 'prompt' '')
  if (-not $prompt) {
    $prompt = 'Resume the Longhaul run. Read {0}\state.json and the last 20 rows of {0}\journal.tsv, then continue with the next unit. Never ask questions. Park anything only a person can answer.' -f $dir
  }
  $cliArgs = New-Object System.Collections.Generic.List[string]
  $cliArgs.Add('-p'); $cliArgs.Add('--resume'); $cliArgs.Add($sid)
  $cliArgs.Add('--permission-mode'); $cliArgs.Add($mode)
  $cliArgs.Add('--output-format'); $cliArgs.Add('json')
  $model = [string](Get-Prop $resume 'model' '');            if ($model) { $cliArgs.Add('--model'); $cliArgs.Add($model) }
  $settings = [string](Get-Prop $resume 'settings' '');      if ($settings) { $cliArgs.Add('--settings'); $cliArgs.Add($settings) }
  $budget = Get-Prop $resume 'max_budget_usd' $null;         if ($null -ne $budget) { $cliArgs.Add('--max-budget-usd'); $cliArgs.Add([string]$budget) }
  foreach ($e in $extra) { $cliArgs.Add([string]$e) }
  $cliArgs.Add($prompt)
  $argString = ($cliArgs | ForEach-Object { Quote-Arg $_ }) -join ' '

  Write-Log $dir ('DEAD: heartbeat age {0:N0} min, threshold {1} min, failures so far {2}' -f $age, $threshold, $fails)
  if ($DryRun) {
    Write-Log $dir ('dry run: would write a start row, then run in {0}: {1} {2}' -f $cwd, $claude, $argString)
    return
  }

  # double writer guard: one watchdog resume at a time per run (exclusive create)
  $wlock = Join-Path $dir '.watchdog.lock'
  $fs = $null
  try {
    $fs = [System.IO.File]::Open($wlock, [System.IO.FileMode]::CreateNew, [System.IO.FileAccess]::Write, [System.IO.FileShare]::None)
  } catch {
    $age2 = 0
    if (Test-Path -LiteralPath $wlock) { $age2 = ([datetime]::UtcNow - (Get-Item -LiteralPath $wlock).LastWriteTimeUtc).TotalMinutes }
    if ($age2 -gt 720) { Remove-Item -LiteralPath $wlock -Force -ErrorAction SilentlyContinue }
    Write-Log $dir 'skip: another watchdog resume holds .watchdog.lock'
    return
  }
  try {
    $bytes = [System.Text.Encoding]::UTF8.GetBytes((@{ pid = $PID; ts = [datetime]::UtcNow.ToString('o') } | ConvertTo-Json -Compress))
    $fs.Write($bytes, 0, $bytes.Length); $fs.Flush()

    $stamp = [datetime]::UtcNow.ToString('yyyyMMddTHHmmssZ')
    $outDir = Join-Path $dir 'watchdog'
    New-Item -ItemType Directory -Force -Path $outDir | Out-Null
    $outFile = Join-Path $outDir ("resume-$stamp.out.json")
    $errFile = Join-Path $outDir ("resume-$stamp.err.txt")
    Add-JournalStart $dir ('heartbeat stale {0:N0} min, resuming session' -f $age) 'launching'
    $env:CLAUDE_CODE_RESUME_INTERRUPTED_TURN = '1'
    $envMap = Get-Prop $resume 'env' $null
    if ($null -ne $envMap) { foreach ($p in $envMap.PSObject.Properties) { Set-Item -Path ('Env:' + $p.Name) -Value ([string]$p.Value) } }

    $proc = Start-Process -FilePath $claude -ArgumentList $argString -WorkingDirectory $cwd -NoNewWindow -PassThru -Wait -RedirectStandardOutput $outFile -RedirectStandardError $errFile
    $code = $proc.ExitCode
    $text = ''
    foreach ($f in @($outFile, $errFile)) { if (Test-Path -LiteralPath $f) { $text += (Get-Content -LiteralPath $f -Raw -ErrorAction SilentlyContinue) } }
    if ($null -eq $text) { $text = '' }

    if ($code -eq 0) {
      Write-Log $dir 'resume run ended with exit 0'
      @{ fail_count = 0; halted = $false; last_reason = 'ok'; next_try_utc = $null; updated = [datetime]::UtcNow.ToString('o') } | ConvertTo-Json | Set-Content -LiteralPath $wdFile -Encoding UTF8
    } else {
      $fails++
      $limit = $text -match '(?i)usage limit|rate[_ ]limit|limit reached|quota|too many requests|429'
      if ($limit) { $mins = [math]::Min(240, 15 * [math]::Pow(2, [math]::Min($fails, 5) - 1)); $reason = 'usage_limit' }
      else { $mins = [math]::Min(60, 5 * [math]::Pow(2, [math]::Min($fails, 5) - 1)); $reason = 'error_exit_' + $code }
      $halt = ($fails -ge $MaxFailures)
      Write-Log $dir ('resume run failed: exit {0}, reason {1}, failures {2}, next try in {3} min{4}' -f $code, $reason, $fails, $mins, $(if ($halt) { ', HALTED' } else { '' }))
      Add-JournalStart $dir ('resume failed: ' + $reason) ('fail ' + $fails)
      @{ fail_count = $fails; halted = $halt; last_reason = $reason; next_try_utc = [datetime]::UtcNow.AddMinutes($mins).ToString('o'); updated = [datetime]::UtcNow.ToString('o') } | ConvertTo-Json | Set-Content -LiteralPath $wdFile -Encoding UTF8
      if ($halt -and -not (Test-Path -LiteralPath (Join-Path $dir 'NEEDS_HUMAN.md'))) {
        $note = "In short: the watchdog could not resume this run after $fails tries (last reason: $reason).`r`n`r`nWhat you need to do:`r`n- Read watchdog.log and the files in the watchdog folder.`r`n- Fix the cause, then delete watchdog-state.json so the watchdog tries again.`r`n"
        Set-Content -LiteralPath (Join-Path $dir 'NEEDS_HUMAN.md') -Value $note -Encoding UTF8
      }
    }
  } finally {
    if ($null -ne $fs) { $fs.Dispose() }
    Remove-Item -LiteralPath $wlock -Force -ErrorAction SilentlyContinue
  }
}

# ---- main ----
$dirs = @()
if ($RunDir) {
  $dirs += (Resolve-Path -LiteralPath $RunDir).Path
} else {
  if (-not $Root) { $Root = $env:LONGHAUL_HOME }
  if (-not $Root) { $Root = Join-Path $HOME '.longhaul' }
  if (-not (Test-Path -LiteralPath $Root)) { Write-Host "No run root at $Root"; exit 0 }
  foreach ($repo in Get-ChildItem -LiteralPath $Root -Directory -ErrorAction SilentlyContinue) {
    foreach ($sess in Get-ChildItem -LiteralPath $repo.FullName -Directory -ErrorAction SilentlyContinue) {
      if (Test-Path -LiteralPath (Join-Path $sess.FullName 'state.json')) { $dirs += $sess.FullName }
    }
  }
}
foreach ($d in $dirs) {
  try { Invoke-Run $d } catch { Write-Host ("error in {0}: {1}" -f $d, $_.Exception.Message) }
}
exit 0
