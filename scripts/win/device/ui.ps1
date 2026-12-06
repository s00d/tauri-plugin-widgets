param([Parameter(Mandatory)][string]$Script, [string]$ArgLine = "", [string]$ArgB64 = "", [int]$TimeoutSec = 300)
# Run <this dir>\<Script> in the logged-on user's interactive desktop session (an ssh session
# has no desktop: no UIA, no input, black screenshots) via a one-shot scheduled task.
# stdout+stderr go to C:\work\out\<Script>.log and are printed when it ends.
# ArgLine: plain PowerShell arguments, e.g. "-Preset Weather -Shot w"; ArgB64: the same as
# base64 UTF-8 (scripts/sh/win-device.sh: survives ssh + powershell quoting and non-ASCII).
$ErrorActionPreference = "Stop"
if ($ArgB64) { $ArgLine = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($ArgB64)) }
$dir = $PSScriptRoot
New-Item -ItemType Directory -Force C:\work\out | Out-Null
$base = [IO.Path]::GetFileNameWithoutExtension($Script)
$name = "tpw-$base"
$log = "C:\work\out\$base.log"
$done = "$log.done"
Remove-Item $log, $done -ErrorAction SilentlyContinue
$cmd = "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -Command `"& { & '$dir\$Script' $ArgLine *>&1 | Out-File -Encoding utf8 '$log'; 'x' | Out-File '$done' }`""
$action = New-ScheduledTaskAction -Execute "powershell.exe" -Argument $cmd
$principal = New-ScheduledTaskPrincipal -UserId $env:USERNAME -LogonType Interactive -RunLevel Highest
$settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit (New-TimeSpan -Hours 2)
Register-ScheduledTask -TaskName $name -Action $action -Principal $principal -Settings $settings -Force | Out-Null
Start-ScheduledTask -TaskName $name
$t0 = Get-Date
# Hang detector, not a pacing knob: a check that has not ended by then fails loudly (the
# task is stopped, its partial log printed) instead of the caller waiting on silence.
$hung = $false
while (-not (Test-Path $done)) {
  if (((Get-Date) - $t0).TotalSeconds -gt $TimeoutSec) { $hung = $true; break }
  Start-Sleep -Milliseconds 500
}
if ($hung) { Stop-ScheduledTask -TaskName $name -ErrorAction SilentlyContinue }
Unregister-ScheduledTask -TaskName $name -Confirm:$false
if (Test-Path $log) { Get-Content $log }
if ($hung) { "HUNG: $Script $ArgLine did not end within $TimeoutSec s (log above is what it printed)"; exit 1 }
