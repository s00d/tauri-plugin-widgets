param([string]$Presets = "Weather", [string]$Prefix = "preset", [int]$BoardScroll = 15, [switch]$NoBoard)
# Apply each preset of $Presets ("Weather,Analog Clock": comma separated) on the example's
# Presets tab, wait for its "Applied" log line, then snap the Board with our cards and print
# their text. Shots: <Prefix>-<Name>-app / -board.
. "$PSScriptRoot\lib.ps1"
foreach ($Preset in $Presets.Split(",")) {
  $Preset = $Preset.Trim()
  $shot = "$Prefix-" + ($Preset -replace '\W', '')
  "######## $Preset"
  Board-Close
  $app = Restore-App
  if (-not $app) { "app window not found"; return }
  [void](App-Tab $app "Presets")
  # The last match in page order: the header's badge names the current preset too.
  function Find-Preset {
    $hit = $null
    foreach ($c in $app.FindAll($Desc, $Any)) {
      $n = $c.Current.Name; $r = $c.Current.BoundingRectangle
      if (($n -eq $Preset -or $n -like "$Preset*") -and $r.Y -gt 30 -and $r.Height -gt 0) { $hit = $c }
    }
    $hit
  }
  $el = Find-Preset
  for ($i = 0; -not $el -and $i -lt 4; $i++) { Wheel 340 400 6; Start-Sleep 1; $el = Find-Preset }
  for ($i = 0; -not $el -and $i -lt 8; $i++) { Wheel 340 400 -6; Start-Sleep 1; $el = Find-Preset }
  if (-not $el) { "preset $Preset not found"; continue }
  $r = $el.Current.BoundingRectangle
  if ($r.Y + $r.Height -gt 700) { Wheel 340 400 5; Start-Sleep 1 }
  if ($r.Y -lt 60) { Wheel 340 400 -5; Start-Sleep 1 }
  $seen = @(App-Log $app 40)
  $plog = "$env:LOCALAPPDATA\tauri-plugin-widgets\provider.log"
  $plines = @(Get-Content $plog -ErrorAction SilentlyContinue).Count
  Log "click $Preset at $($el.Current.BoundingRectangle)"
  Click-El $el
  $ok = $null; $t0 = Get-Date
  while (-not $ok -and ((Get-Date) - $t0).TotalSeconds -lt 15) {
    foreach ($n in @(App-Log $app 5)) { if ($seen -notcontains $n -and ($n -like "*$Preset*" -or $n -like "*ERR*")) { $ok = $n; break } }
    if (-not $ok) { Start-Sleep -Milliseconds 500 }
  }
  Log "app log: $ok"
  Snap "$shot-app"
  if ($NoBoard) { continue }
  $cards = @(Board-Cards $BoardScroll)
  Start-Sleep 2
  Snap "$shot-board"
  foreach ($c in $cards) { "card {0}: {1}" -f $c.Current.BoundingRectangle, (Card-Text $c 40) }
  # What the Board said about the card since the click (validation warnings, render errors).
  Get-Content $plog -ErrorAction SilentlyContinue | Select-Object -Skip $plines | Where-Object { $_ -match '"kind":"error"' } | ForEach-Object { "board error: $_" }
}
