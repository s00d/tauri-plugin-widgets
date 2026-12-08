param([string]$Item = "Medium", [int]$Card = 0, [string]$Shot = "board-menu")
# Our card's "More options" menu, then the item $Item (-like): "Small" / "Medium" / "Large"
# resize the card, "Unpin*" / "Remove*" unpin it.
. "$PSScriptRoot\lib.ps1"
[In]::Key(0x1B); Start-Sleep 1
$cards = @(Board-Cards 15)
if ($cards.Count -le $Card) { "no card $Card (have $($cards.Count))"; return }
$more = $null
foreach ($b in $cards[$Card].FindAll($Desc, $Any)) { if ($b.Current.Name -like "More options*") { $more = $b } }
if (-not $more) { "no More options"; Dump-Names $cards[$Card] 80; return }
Click-El $more; Start-Sleep 2
$hit = $null; $names = @(); $at = -1
foreach ($e in (Find-Type (Board-Window) ([System.Windows.Automation.ControlType]::MenuItem))) {
  # Menus opened before linger in UIA off screen: only this one's items.
  if ($e.Current.IsOffscreen -or $e.Current.BoundingRectangle.Width -le 0) { continue }
  $n = $e.Current.Name; $names += $n
  if (-not $hit -and $n -like $Item) { $hit = $e; $at = $names.Count - 1 }
}
"menu: $($names -join ' | ')"
if (-not $hit) { "no menu item $Item"; Snap "$Shot-menu"; [In]::Key(0x1B); return }
# By keyboard: a synthetic click only highlights the item (the Board's analytics then log the
# checked item, not the clicked one). The menu opens with the focus on its first item.
Log "pick $($hit.Current.Name) (item $at)"
for ($i = 0; $i -lt $at; $i++) { [In]::Key(0x28); Start-Sleep -Milliseconds 250 }
[In]::Key(0x0D)
Start-Sleep 5
$cards = @(Board-Cards 0)
foreach ($c in $cards) { "card {0}: {1}" -f $c.Current.BoundingRectangle, (Card-Text $c 20) }
Snap $Shot
"--- board_widgets"
(Store).board_widgets | ConvertTo-Json -Depth 4 -Compress
