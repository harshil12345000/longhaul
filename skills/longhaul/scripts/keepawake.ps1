<#
.SYNOPSIS
  Keeps Windows from idle sleeping while a Longhaul run is live. Windows PowerShell 5.1.

.DESCRIPTION
  Calls SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) and re-asserts it every poll.
  The request belongs to this process. When the script exits for any reason the request is
  cleared (ES_CONTINUOUS alone), and Windows clears it anyway if the process dies.
  It stops by itself when state.json status is no longer running or wrapping_up, or after -MaxHours.

  What it does NOT do: it cannot stop a lid close, the power button, or a sleep the user asks for
  (Microsoft documents this). It does not stop the display from turning off. It changes no setting.

.PARAMETER RunDir
  The run directory to watch. Without it, the script holds the request until -MaxHours or Ctrl+C.
.PARAMETER PollSeconds
  Seconds between checks. Default 30.
.PARAMETER MaxHours
  Safety limit. Default 24.
.PARAMETER DryRun
  Compile the helper type and print what would happen. Never calls SetThreadExecutionState.
.EXAMPLE
  powershell -NoProfile -File keepawake.ps1 -RunDir C:\runs\repo\night1
#>
[CmdletBinding()]
param(
  [string]$RunDir = '',
  [int]$PollSeconds = 30,
  [double]$MaxHours = 24,
  [switch]$DryRun
)

Set-StrictMode -Version 2
$ErrorActionPreference = 'Stop'

if (-not ('Longhaul.PowerState' -as [type])) {
  Add-Type -Namespace Longhaul -Name PowerState -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("kernel32.dll", SetLastError = true)]
public static extern uint SetThreadExecutionState(uint esFlags);
'@
}
$ES_CONTINUOUS = [uint32]2147483648
$ES_SYSTEM_REQUIRED = [uint32]1

function Test-RunLive([string]$dir) {
  if (-not $dir) { return $true }
  $f = Join-Path $dir 'state.json'
  if (-not (Test-Path -LiteralPath $f)) { return $false }
  try {
    $s = Get-Content -LiteralPath $f -Raw -Encoding UTF8 | ConvertFrom-Json
    return ($s.status -eq 'running' -or $s.status -eq 'wrapping_up')
  } catch { return $true }  # a half written file is not a reason to let the machine sleep
}

if ($PollSeconds -lt 5) { $PollSeconds = 5 }
$deadline = [datetime]::UtcNow.AddHours($MaxHours)

if ($DryRun) {
  Write-Host 'dry run: would hold ES_CONTINUOUS | ES_SYSTEM_REQUIRED'
  Write-Host ('dry run: watching {0}; live now: {1}; poll {2} s; limit {3} h' -f $(if ($RunDir) { $RunDir } else { '(nothing, runs until the limit)' }), (Test-RunLive $RunDir), $PollSeconds, $MaxHours)
  exit 0
}

try {
  Write-Host ('keepawake: holding a system required request. Stop with Ctrl+C. Started {0:u}' -f [datetime]::UtcNow)
  while ([datetime]::UtcNow -lt $deadline) {
    if (-not (Test-RunLive $RunDir)) { Write-Host 'keepawake: run is no longer live, releasing'; break }
    $r = [Longhaul.PowerState]::SetThreadExecutionState($ES_CONTINUOUS -bor $ES_SYSTEM_REQUIRED)
    if ($r -eq 0) { Write-Host 'keepawake: SetThreadExecutionState returned 0 (request not accepted)' }
    Start-Sleep -Seconds $PollSeconds
  }
} finally {
  [void][Longhaul.PowerState]::SetThreadExecutionState($ES_CONTINUOUS)
  Write-Host 'keepawake: released'
}
exit 0
