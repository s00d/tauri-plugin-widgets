param([string]$Demo = "Download", [int]$Frames = 30, [int]$EveryMs = 200, [string]$Tap = "", [string]$Name = "island-download", [int]$EndWaitS = 0)
# A live activity on the desktop island: start the demo on the Controls tab, record frames of
# the compact pill (updates), hover it to expand, tap $Tap in the expanded island, and with
# -EndWaitS snap again after that many seconds (the demo ended: the island is gone).
. "$PSScriptRoot\lib.ps1"
Board-Close
$app = Restore-App
if (-not $app) { "app window not found"; return }
[void](App-Tab $app "Controls")
$btn = $null
for ($i = 0; -not $btn -and $i -lt 10; $i++) {
  foreach ($b in (Find-Type $app ([System.Windows.Automation.ControlType]::Button))) {
    if ($b.Current.Name -like "*$Demo*" -and $b.Current.BoundingRectangle.X -ge 0) { $btn = $b }
  }
  if (-not $btn) { Start-Sleep -Milliseconds 500 }
}
if (-not $btn) { "no demo button $Demo"; return }
Log "start $Demo"
Invoke-El $btn
# Move the pointer off the island: the compact pill first.
[In]::SetCursorPos(900, 600) | Out-Null
Frames $Name $Frames 0 0 1024 240 $EveryMs
Snap "$Name-compact"
[In]::SetCursorPos(512, 18) | Out-Null
Frames "$Name-hover" 10 0 0 1024 240 100
Snap "$Name-expanded"
$names = @()
$hit = $null
# The rect at discovery: a live activity redraws its DOM on every update, so the element
# found here is stale (an Empty rect) a moment later, while the button stays put.
# A walk that lands mid-redraw misses the buttons: try again (bounded: 5 walks).
for ($try = 0; $try -lt 5 -and -not ($hit -or (-not $Tap -and $names)); $try++) {
  if ($try) { Start-Sleep -Milliseconds 300 }
  $names = @()
  foreach ($b in (Find-Type $UIA::RootElement ([System.Windows.Automation.ControlType]::Button))) {
    $r = $b.Current.BoundingRectangle
    if ($r.Y -ge 0 -and $r.Y -lt 260 -and $r.Width -gt 0) { $names += $b.Current.Name; if ($Tap -and $b.Current.Name -eq $Tap) { $hit = $r } }
  }
}
"island buttons: $($names -join ' | ')"
if ($Tap) {
  if ($hit) { Log "tap $Tap at $hit"; [In]::Click([int]($hit.X + $hit.Width / 2), [int]($hit.Y + $hit.Height / 2), $false); Start-Sleep 2; Snap "$Name-after-tap" } else { "no island button $Tap" }
}
[In]::SetCursorPos(900, 600) | Out-Null
if ($EndWaitS) { Start-Sleep $EndWaitS; Snap "$Name-ended" }
$app = App-Window
if ($app) { "app log:"; App-Log $app 8 }
