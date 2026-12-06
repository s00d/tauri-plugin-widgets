param([string]$Name = "snap", [switch]$Board, [int]$Scroll = 15)
# A screenshot; -Board: of the Widgets Board scrolled to our cards, with their text.
. "$PSScriptRoot\lib.ps1"
if ($Board) {
  foreach ($c in (Board-Cards $Scroll)) { "card {0}: {1}" -f $c.Current.BoundingRectangle, (Card-Text $c 30) }
}
Snap $Name
