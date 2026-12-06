param([string]$Pick = "", [int]$Ups = 0, [string]$Shot = "tray")
# The app's tray icon menu: open it (right click), list it, then pick an item: by name when
# UIA lists the items, else -Ups N (Up from the bottom, Enter: Win32 popups are often not in UIA).
. "$PSScriptRoot\lib.ps1"
Board-Close
$chev = Find-Name "Show Hidden Icons" $UIA::RootElement 3000
if ($chev) { Click-El $chev; Start-Sleep 2 }
Snap "$Shot-overflow"
# Our icon has no tooltip: the unnamed NotifyItemIcon (overflow flyout or the taskbar).
$icon = $null
foreach ($e in (Find-Type $UIA::RootElement ([System.Windows.Automation.ControlType]::Button))) {
  $c = $e.Current
  if ($c.AutomationId -eq 'NotifyItemIcon') { "tray icon: '$($c.Name)' $($c.BoundingRectangle)"; if (-not $c.Name -and -not $icon) { $icon = $e } }
}
if (-not $icon) { "no tray icon matched"; [In]::Key(0x1B); return }
$r = $icon.Current.BoundingRectangle
Log "right-click tray icon at $r"
[In]::Click([int]($r.X + $r.Width / 2), [int]($r.Y + $r.Height / 2), $true)
Start-Sleep 2
Snap "$Shot-menu"
$items = Find-Type $UIA::RootElement ([System.Windows.Automation.ControlType]::MenuItem)
foreach ($m in $items) { "menuitem: '{0}' {1}" -f $m.Current.Name, $m.Current.BoundingRectangle }
if ($Pick) {
  $it = $null; foreach ($m in $items) { if ($m.Current.Name -eq $Pick) { $it = $m } }
  if ($it) { Click-El $it; Log "picked $Pick"; Start-Sleep 3; Snap "$Shot-after" } elseif (-not $Ups) { "no item $Pick"; [In]::Key(0x1B) }
}
if ($Ups -gt 0) {
  for ($i = 0; $i -lt $Ups; $i++) { [In]::Key(0x26); Start-Sleep -Milliseconds 300 }
  Snap "$Shot-selected"
  [In]::Key(0x0D); Log "picked by keyboard ($Ups up)"; Start-Sleep 3
  Snap "$Shot-after"
}
$app = App-Window 2000
if ($app) { "app log:"; App-Log $app 5 }
