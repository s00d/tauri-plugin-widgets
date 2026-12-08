param([int]$Count = 3, [int]$EveryS = 65, [string]$Shot = "watch", [switch]$AppClosed)
# Background updates: Board open, every $EveryS s snap it and print our cards' text and the
# card's next redraw (ac:next). -AppClosed: stop the app first, so only the provider and the
# app exe's helper mode (--tauri-widgets-board) can move the card.
. "$PSScriptRoot\lib.ps1"
if ($AppClosed) { & "$PSScriptRoot\app-stop.ps1"; Start-Sleep 2 }
$prev = $null
for ($i = 0; $i -lt $Count; $i++) {
  $cards = @(Board-Cards 15)
  $s = Store
  $now = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
  $next = $s.'ac:next:example'
  $tpl = [string]$s.'ac:template:example'
  Log "[$i] next-in=$(if ($next) { [int64]$next - $now } else { 'none' }) ms, app=$(@(Get-Process example -ErrorAction SilentlyContinue).Count), card changed=$($null -ne $prev -and $tpl -ne $prev)"
  $prev = $tpl
  Snap "$Shot-$i"
  foreach ($c in $cards) { "  card {0}: {1}" -f $c.Current.BoundingRectangle, (Card-Text $c 30) }
  if ($i -lt $Count - 1) { Start-Sleep -Seconds $EveryS }
}
