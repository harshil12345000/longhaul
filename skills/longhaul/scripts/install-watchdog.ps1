<#
.SYNOPSIS
  Registers (or removes) the Longhaul watchdog as a Windows Task Scheduler task. Windows PowerShell 5.1.

.DESCRIPTION
  By default this script only PRINTS what it would change and changes nothing.
  Add -Apply to really register the task. -WhatIf also forces a preview.
  Use -Uninstall to preview removal, and -Uninstall -Apply to remove the task.

  What gets registered (shown in full before anything happens):
    - one task named by -TaskName, for the current user only, no elevation
    - action: powershell.exe -NoProfile -ExecutionPolicy Bypass -File <watchdog.ps1> -Root <Root> ...
    - trigger: once, now, repeating every -IntervalMinutes for about 10 years
    - settings: do not start a second copy, no time limit, run on battery, start when available after a missed run
  It does not change power settings, sleep settings, or any other system setting.

  UNVERIFIED on a real machine: the exact behaviour of "run only when logged on", WakeToRun, StartWhenAvailable
  and a missed run after sleep. Test them (see references/watchdog.md) before you trust the night to them.

.PARAMETER Root
  Run root passed to the watchdog. Default: $env:LONGHAUL_HOME or ~\.longhaul
.PARAMETER TaskName
  Default: Longhaul Watchdog
.PARAMETER IntervalMinutes
  Default 5.
.PARAMETER WakeToRun
  Also ask Windows to wake the computer for the task. Off by default. Unverified.
.PARAMETER Apply
  Really register (or unregister with -Uninstall).
.PARAMETER Uninstall
  Remove the task instead of adding it.
.EXAMPLE
  powershell -NoProfile -File install-watchdog.ps1
  powershell -NoProfile -File install-watchdog.ps1 -Apply
  powershell -NoProfile -File install-watchdog.ps1 -Uninstall -Apply
#>
[CmdletBinding(SupportsShouldProcess = $true)]
param(
  [string]$Root = '',
  [string]$TaskName = 'Longhaul Watchdog',
  [int]$IntervalMinutes = 5,
  [switch]$WakeToRun,
  [switch]$Apply,
  [switch]$Uninstall
)

Set-StrictMode -Version 2
$ErrorActionPreference = 'Stop'

if ($IntervalMinutes -lt 1) { Write-Host 'IntervalMinutes must be at least 1'; exit 2 }
if (-not $Root) { $Root = $env:LONGHAUL_HOME }
if (-not $Root) { $Root = Join-Path $HOME '.longhaul' }
$watchdog = Join-Path $PSScriptRoot 'watchdog.ps1'
if (-not (Test-Path -LiteralPath $watchdog)) { Write-Host "watchdog.ps1 not found next to this script: $watchdog"; exit 2 }

$psExe = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
$argLine = '-NoProfile -ExecutionPolicy Bypass -File "{0}" -Root "{1}"' -f $watchdog, $Root
$user = [System.Security.Principal.WindowsIdentity]::GetCurrent().Name

$existing = $null
try { $existing = Get-ScheduledTask -TaskName $TaskName -ErrorAction Stop } catch { $existing = $null }

Write-Host ''
if ($Uninstall) {
  Write-Host '=== PLAN: remove the scheduled task ==='
  Write-Host ("Task name        : {0}" -f $TaskName)
  Write-Host ("Currently exists : {0}" -f $(if ($null -ne $existing) { 'yes' } else { 'no' }))
  Write-Host 'Change           : Unregister-ScheduledTask for that one task. Nothing else is touched.'
} else {
  Write-Host '=== PLAN: register the scheduled task ==='
  Write-Host ("Task name        : {0}" -f $TaskName)
  Write-Host ("Already exists   : {0}{1}" -f $(if ($null -ne $existing) { 'yes' } else { 'no' }), $(if ($null -ne $existing) { ' (it will be replaced)' } else { '' }))
  Write-Host ("Runs as          : {0}, only when logged on, no elevation (Limited)" -f $user)
  Write-Host ("Program          : {0}" -f $psExe)
  Write-Host ("Arguments        : {0}" -f $argLine)
  Write-Host ("Trigger          : once from now, repeat every {0} minutes for 3650 days" -f $IntervalMinutes)
  Write-Host 'Settings         : MultipleInstances IgnoreNew, no execution time limit, allowed on battery, StartWhenAvailable'
  Write-Host ("Wake to run      : {0}" -f $(if ($WakeToRun) { 'yes (unverified)' } else { 'no' }))
  Write-Host ("Run root         : {0}" -f $Root)
  Write-Host 'Not changed      : power plans, sleep timers, lid action, execution policy of the machine, any other task'
}
Write-Host ''

if (-not $Apply -or $WhatIfPreference) {
  Write-Host 'Preview only. Nothing was changed. Add -Apply to do it.'
  exit 0
}

if ($Uninstall) {
  if ($null -eq $existing) { Write-Host 'Task does not exist. Nothing to remove.'; exit 0 }
  if ($PSCmdlet.ShouldProcess($TaskName, 'Unregister scheduled task')) {
    Unregister-ScheduledTask -TaskName $TaskName -Confirm:$false
    Write-Host 'Removed.'
  }
  exit 0
}

if ($PSCmdlet.ShouldProcess($TaskName, 'Register scheduled task')) {
  $action = New-ScheduledTaskAction -Execute $psExe -Argument $argLine
  $trigger = New-ScheduledTaskTrigger -Once -At (Get-Date) -RepetitionInterval (New-TimeSpan -Minutes $IntervalMinutes) -RepetitionDuration (New-TimeSpan -Days 3650)
  $settings = New-ScheduledTaskSettingsSet -MultipleInstances IgnoreNew -ExecutionTimeLimit (New-TimeSpan -Seconds 0) -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -StartWhenAvailable
  if ($WakeToRun) { $settings.WakeToRun = $true }
  $principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Limited
  Register-ScheduledTask -TaskName $TaskName -Action $action -Trigger $trigger -Settings $settings -Principal $principal -Force | Out-Null
  Write-Host 'Registered. Check it with: Get-ScheduledTask -TaskName "Longhaul Watchdog" | Get-ScheduledTaskInfo'
}
exit 0
