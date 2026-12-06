param([string]$Pick = "New note", [int]$X = 0, [int]$Y = 0, [string]$Shot = "jumplist")
# The app's jump list: right-click its taskbar button, list the items, pick $Pick (by name, or
# at -X/-Y when UIA does not list them), then print the example processes' command lines
# (a task starts the exe with --tauri-widgets-action=<id>).
. "$PSScriptRoot\lib.ps1"
Board-Close
$btn = $null
foreach ($e in (Find-Type $UIA::RootElement ([System.Windows.Automation.ControlType]::Button))) {
  $c = $e.Current; if ($c.BoundingRectangle.Y -ge 700 -and $c.Name -match 'Widget Plugin Example|widget-example') { $btn = $e }
}
if (-not $btn) { "no taskbar button"; return }
$r = $btn.Current.BoundingRectangle
Log "taskbar button '$($btn.Current.Name)' at $r"
[In]::Click([int]($r.X + $r.Width / 2), [int]($r.Y + $r.Height / 2), $true)
Start-Sleep 3
Snap "$Shot-open"
$items = Find-Type $UIA::RootElement ([System.Windows.Automation.ControlType]::MenuItem)
foreach ($m in $items) { "item: '{0}' {1}" -f $m.Current.Name, $m.Current.BoundingRectangle }
$it = $null; foreach ($m in $items) { if ($Pick -and $m.Current.Name -like "$Pick*") { $it = $m } }
if ($it) { Click-El $it; Log "picked $Pick" }
elseif ($X) { [In]::Click($X, $Y, $false); Log "clicked $X,$Y" }
else { "no item $Pick"; [In]::Key(0x1B); return }
Start-Sleep 6
Get-CimInstance Win32_Process -Filter "Name='example.exe'" | ForEach-Object { "process $($_.ProcessId): $($_.CommandLine)" }
Snap "$Shot-after"
$app = Restore-App
if ($app) { "app log:"; App-Log $app 5 }
