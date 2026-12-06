param([string]$Demo = "Download", [string]$Tap = "Cancel", [int]$Frames = 25, [int]$EveryMs = 400, [string]$Name = "toast-download")
# The notify build (example-notify.exe, activitySurface "notification"): a live activity is a
# toast with a progress bar. Starts that build in place of example.exe, runs the demo, records
# frames of the live toast, taps $Tap on it while it runs, records the rest.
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
$first = [math]::Min(6, $Frames)
Frames "$Name-a" $first 0 0 1024 768 $EveryMs
Snap "$Name-live"
# The toast is its own top-level window: its buttons, not a desktop-wide walk.
$t = $null; $names = @()
foreach ($w in $UIA::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children, $Any)) {
  $wr = $w.Current.BoundingRectangle
  if ($wr.X -lt 600 -or $wr.Y -lt 300 -or $w.Current.Name -eq $AppTitle) { continue }
  foreach ($b in (Find-Type $w ([System.Windows.Automation.ControlType]::Button))) {
    $names += $b.Current.Name
    if ($b.Current.Name -eq $Tap) { $t = $b }
  }
}
"toast buttons: $($names -join ' | ')"
if ($Tap -and $t) { Log "tap $Tap at $($t.Current.BoundingRectangle)"; Click-El $t } elseif ($Tap) { "no toast button $Tap" }
Frames "$Name-b" ($Frames - $first) 0 0 1024 768 $EveryMs
Snap "$Name-end"
"app log:"; App-Log (App-Window) 8
