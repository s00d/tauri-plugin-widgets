param([string]$Shot = "life", [int]$QuitUps = 0)
# App lifecycle: quit from the tray menu, check that no example process is left (the helper
# mode exits after each request) and the Board card stays; start the app again and check the
# widget state, the pinned instances and the card survived, with one app process.
. "$PSScriptRoot\lib.ps1"
function State {
  $s = Store
  if (-not $s) { return "" }
  ($s.PSObject.Properties | Where-Object { $_.Name -like "state:*" -or $_.Name -eq "board_widgets" } | ForEach-Object { "$($_.Name)=$($_.Value | ConvertTo-Json -Depth 5 -Compress)" }) -join "`n"
}
$before = State
"--- state before`n$before"
"--- processes before"; Widget-Processes
& "$PSScriptRoot\tray.ps1" -Pick Quit -Ups $QuitUps -Shot "$Shot-quit"
Start-Sleep 5
$left = @(Get-Process example -ErrorAction SilentlyContinue)
"--- after quit: example processes left = $($left.Count)"
Widget-Processes
$cards = @(Board-Cards 15)
Snap "$Shot-closed-board"
foreach ($c in $cards) { "  card {0}: {1}" -f $c.Current.BoundingRectangle, (Card-Text $c 20) }
Board-Close
& "$PSScriptRoot\app-start.ps1"
Start-Sleep 5
$after = State
"--- state after relaunch`n$after"
"state survived: $($before -eq $after)"
"--- processes after relaunch"; Widget-Processes
"example processes: $(@(Get-Process example -ErrorAction SilentlyContinue).Count)"
$cards = @(Board-Cards 15)
Snap "$Shot-relaunched-board"
foreach ($c in $cards) { "  card {0}: {1}" -f $c.Current.BoundingRectangle, (Card-Text $c 20) }
Board-Close
$app = App-Window
if ($app) { "app log:"; App-Log $app 6 }
