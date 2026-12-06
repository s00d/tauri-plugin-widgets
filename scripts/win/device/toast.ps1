param([string]$Demo = "Download", [string]$Tap = "Cancel", [int]$Frames = 25, [int]$EveryMs = 400, [string]$Name = "toast-download")
# The notify build (example-notify.exe, activitySurface "notification"): a live activity is a
# toast with a progress bar. Starts that build in place of example.exe, runs the demo, records
# frames, taps $Tap on the toast.
. "$PSScriptRoot\lib.ps1"
foreach ($p in (Get-Process example -ErrorAction SilentlyContinue)) { if ($p.Path -like "$AppDir\*") { Log "stop example $($p.Id)"; Stop-Process -Id $p.Id; Start-Sleep 2 } }
if (-not (Get-Process example-notify -ErrorAction SilentlyContinue)) { & "$PSScriptRoot\app-start.ps1" -Exe example-notify.exe }
$app = App-Window 10000
if (-not $app) { "no app window"; return }
$r = $app.Current.BoundingRectangle; [In]::Click([int]($r.X + 120), [int]($r.Y + 12), $false)
Wheel ([int]($r.X + 200)) ([int]($r.Y + 300)) 1; Wheel ([int]($r.X + 200)) ([int]($r.Y + 300)) -1; Start-Sleep 2
[void](App-Tab $app "Controls")
$btn = $null
foreach ($b in (Find-Type $app ([System.Windows.Automation.ControlType]::Button))) { if ($b.Current.Name -like "*$Demo*") { $btn = $b } }
if (-not $btn) { "no demo button $Demo"; return }
Log "start $Demo"
Invoke-El $btn
Frames $Name $Frames 0 0 1024 768 $EveryMs
Snap "$Name-end"
$t = $null; $names = @()
foreach ($b in (Find-Type $UIA::RootElement ([System.Windows.Automation.ControlType]::Button))) {
  $r = $b.Current.BoundingRectangle
  if ($r.X -gt 600 -and $r.Y -gt 300) { $names += $b.Current.Name }
  if ($b.Current.Name -eq $Tap) { $t = $b }
}
"toast-area buttons: $($names -join ' | ')"
if ($Tap -and $t) { Log "tap $Tap at $($t.Current.BoundingRectangle)"; Click-El $t; Start-Sleep 3; Snap "$Name-after-tap" } elseif ($Tap) { "no toast button $Tap" }
"app log:"; App-Log (App-Window) 8
