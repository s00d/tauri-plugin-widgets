param([string]$Shot = "board-pinned")
# Pin one card of our widget: open the Board, Add Widgets, pick it in the picker, Add widget.
. "$PSScriptRoot\lib.ps1"
$before = @(Board-Cards 15).Count
# The Board keeps a pinned card across reinstalls and reboots: one is enough for the pass.
if ($before -gt 0) { "already pinned: $before card(s)"; Snap $Shot; return }
$add = Find-Name "Add Widgets" (Board-Window) 1500
if (-not $add) { "no Add Widgets button"; return }
Invoke-El $add; Start-Sleep -Seconds 3
$item = $null
foreach ($e in (Find-All $CardName)) { if ((Kind $e) -eq "ControlType.ListItem") { $item = $e } }
if (-not $item) { "no $CardName in the picker"; Snap "$Shot-picker"; return }
Click-El $item; Start-Sleep -Seconds 2
Snap "$Shot-picker"
$btn = $null
foreach ($e in (Find-All "Add widget")) { if ((Kind $e) -eq "ControlType.Button") { $btn = $e } }
if (-not $btn) { "no Add widget button"; return }
Invoke-El $btn; Start-Sleep -Seconds 6
$cards = @(Board-Cards 15)
"cards: $before -> $($cards.Count)"
foreach ($c in $cards) { "card {0}: {1}" -f $c.Current.BoundingRectangle, (Card-Text $c 20) }
Snap $Shot
"--- board_widgets"
(Store).board_widgets
