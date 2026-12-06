param([string]$Size = "small", [string]$Layer = "desktop", [string]$Keys = "", [string]$Name = "desk")
# A desktop widget window (Controls > Size / Layer > Open desktop widget) showing the applied
# preset; then tap $Keys ("7,8": button labels, comma separated) in it. With -Layer desktop
# the window sits behind the desktop icons (WorkerW / 24H2 Progman child): every other
# window is minimized first so the desktop is visible.
. "$PSScriptRoot\lib.ps1"
Board-Close
$app = Restore-App
if (-not $app) { "app window not found"; return }
$ar = $app.Current.BoundingRectangle
[void](App-Tab $app "Controls")
# Size / Layer: the page's two <select>s (UIA combo boxes), picked by keyboard.
$combos = @(Find-Type $app ([System.Windows.Automation.ControlType]::ComboBox) | Sort-Object { $_.Current.BoundingRectangle.X })
"combos: $($combos.Count)"
foreach ($pick in @(@(0, $Size), @(1, $Layer))) {
  $cb = $combos[$pick[0]]
  if (-not $cb) { continue }
  $cb.SetFocus(); Start-Sleep -Milliseconds 300
  foreach ($ch in $pick[1].ToUpper().Substring(0, 1).ToCharArray()) { [In]::Key([byte][char]$ch) }
  Start-Sleep -Milliseconds 500
  "select $($pick[0]): $($cb.Current.Name) = $(try { $cb.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).Current.Value } catch { '?' })"
}
$open = $null
foreach ($b in (Find-Type $app ([System.Windows.Automation.ControlType]::Button))) { if ($b.Current.Name -like "*pen desktop widget") { $open = $b } }
if (-not $open) { "no Open desktop widget button"; return }
Log "open desktop widget ($Size, $Layer)"
Invoke-El $open; Start-Sleep 4
"app log: $((App-Log $app 2) -join ' | ')"
Snap "$Name-open"
if ($Layer -eq "desktop") {
  # Win+D shows the desktop; a desktop-layer widget stays (it is part of the wallpaper layer).
  [In]::Key(0x5B, 0x44); Start-Sleep 2
  Snap "$Name-desktop"
}
# The widget window: buttons outside the app window's rect.
function Widget-Button([string]$label) {
  foreach ($b in (Find-Type $UIA::RootElement ([System.Windows.Automation.ControlType]::Button))) {
    $c = $b.Current; $r = $c.BoundingRectangle
    if ($c.Name -ceq $label -and $r.Width -gt 0 -and ($r.X -ge ($ar.X + $ar.Width) -or $r.X + $r.Width -le $ar.X -or $r.Y -ge ($ar.Y + $ar.Height) -or $Layer -eq "desktop")) { return $b }
  }
  $null
}
$i = 0
if ($Keys) {
  foreach ($k in $Keys.Split(",")) {
    $btn = Widget-Button $k
    if (-not $btn) { "no widget button '$k'"; continue }
    Log "tap '$k' at $($btn.Current.BoundingRectangle)"
    Click-El $btn; Start-Sleep 2
    $i++; Snap "$Name-tap$i"
  }
}
"--- widget windows"
foreach ($p in (Get-Process example, example-notify -ErrorAction SilentlyContinue)) { "$($p.Name) $($p.Id) main='$($p.MainWindowTitle)'" }
$app = Restore-App
if ($app) { "app log:"; App-Log $app 6 }
