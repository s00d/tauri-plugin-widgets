param([string]$Keys = "Add Task", [string]$Shot = "board-tap", [int]$Card = 0, [int]$WaitMs = 2500, [switch]$AnyType)
# Tap buttons of our pinned card number $Card in order: $Keys = "5,-,2" (labels, comma
# separated; exact match first, then -like; -AnyType: any element, e.g. the text of a tappable
# row "*Buy groceries"). Snap after each tap, print the card text, then
# the queued actions.
. "$PSScriptRoot\lib.ps1"
$cards = @(Board-Cards 15)
if ($cards.Count -le $Card) { "no card $Card (have $($cards.Count))"; return }
Snap "$Shot-before"
$i = 0
foreach ($name in $Keys.Split(",")) {
  # Not $card: PowerShell names are case-insensitive, that is the [int] $Card parameter.
  $el = @(Board-Cards 0)[$Card]
  $btn = $null
  foreach ($b in $el.FindAll($Desc, $Any)) {
    $c = $b.Current
    if ($c.Name -ceq $name -and ($AnyType -or $c.ControlType.ProgrammaticName -in @("ControlType.Button", "ControlType.Hyperlink", "ControlType.CheckBox"))) { $btn = $b; break }
  }
  if (-not $btn) {
    foreach ($b in $el.FindAll($Desc, $Any)) { if ($b.Current.Name -like $name -and ($AnyType -or $b.Current.ControlType.ProgrammaticName -in @("ControlType.Button", "ControlType.Hyperlink", "ControlType.CheckBox"))) { $btn = $b; break } }
  }
  if (-not $btn) { "no button '$name'"; Dump-Names $el 80; return }
  Log "tap '$name' at $($btn.Current.BoundingRectangle)"
  Click-El $btn
  Start-Sleep -Milliseconds $WaitMs
  $i++
  Snap "$Shot-$i"
  "  card: $(Card-Text (@(Board-Cards 0)[$Card]) 40)"
}
"--- pending_actions"
(Store).pending_actions | ConvertTo-Json -Depth 6 -Compress
