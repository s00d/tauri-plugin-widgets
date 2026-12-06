param([string]$Pick = "New note", [int]$X = 0, [int]$Y = 0, [string]$Shot = "jumplist", [switch]$Enter)
# The app's jump list: right-click its taskbar button, list the items, pick $Pick (by name, or
# at -X/-Y when UIA does not list them, or -Enter: the list opens with its first task
# focused, as on 26H2 where its window is not in UIA), then print the example processes' command lines
# (a task starts the exe with --tauri-widgets-action=<id>).
. "$PSScriptRoot\lib.ps1"
Board-Close
$btn = $null
$tray = $UIA::RootElement.FindFirst([System.Windows.Automation.TreeScope]::Children, (New-Object System.Windows.Automation.PropertyCondition($UIA::ClassNameProperty, "Shell_TrayWnd")))
foreach ($e in (Find-Type $tray ([System.Windows.Automation.ControlType]::Button))) {
  $c = $e.Current; if ($c.BoundingRectangle.Y -ge 700 -and $c.Name -match 'Widget Plugin Example|widget-example') { $btn = $e }
}
if (-not $btn) { "no taskbar button"; return }
$r = $btn.Current.BoundingRectangle
Log "taskbar button '$($btn.Current.Name)' at $r"
[In]::Click([int]($r.X + $r.Width / 2), [int]($r.Y + $r.Height / 2), $true)
Start-Sleep 3
Snap "$Shot-open"
# The jump list is a small top-level window of its own (its entries are list items, not
# menu items): named elements of every small top-level window but the app's.
$items = @()
foreach ($w in $UIA::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children, $Any)) {
  $wr = $w.Current.BoundingRectangle
  if ($w.Current.Name -eq $AppTitle -or $wr.Width * $wr.Height -gt 400000 -or $wr.Width -le 0) { continue }
  foreach ($m in $w.FindAll($Desc, $Any)) { if ($m.Current.Name -and $m.Current.BoundingRectangle.Width -gt 0) { $items += $m } }
}
foreach ($m in $items) { "item: '{0}' {1} {2}" -f $m.Current.Name, (Kind $m), $m.Current.BoundingRectangle }
$it = $null; foreach ($m in $items) { if ($Pick -and $m.Current.Name -like "$Pick*" -and -not $it) { $it = $m } }
if ($it) { Click-El $it; Log "picked $Pick" }
elseif ($X) { [In]::Click($X, $Y, $false); Log "clicked $X,$Y" }
elseif ($Enter) { [In]::Key(0x0D); Log "Enter on the focused first task" }
else { "no item $Pick"; [In]::Key(0x1B); return }
Start-Sleep 6
Get-CimInstance Win32_Process -Filter "Name='example.exe'" | ForEach-Object { "process $($_.ProcessId): $($_.CommandLine)" }
Snap "$Shot-after"
$app = Restore-App
if ($app) { "app log:"; App-Log $app 5 }
