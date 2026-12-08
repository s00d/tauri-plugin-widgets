param([string]$Size = "small", [string]$Layer = "desktop", [string]$Keys = "", [string]$Name = "desk", [switch]$Fresh)
# A desktop widget window (Controls > Size / Layer > Open desktop widget) showing the applied
# preset; then tap $Keys ("7,8": button labels, comma separated) in it. With -Layer desktop
# the window sits behind the desktop icons (WorkerW / 24H2 Progman child): Win+D shows the
# desktop, and the widget must stay on it.
. "$PSScriptRoot\lib.ps1"
Board-Close
$app = Restore-App
if (-not $app) { "app window not found"; return }
[void](App-Tab $app "Controls")
# Size / Layer: the page's two <select>s (UIA combo boxes).
$combos = @(Find-Type $app ([System.Windows.Automation.ControlType]::ComboBox) | Sort-Object { $_.Current.BoundingRectangle.X })
"combos: $($combos.Count)"
foreach ($pick in @(@(0, $Size), @(1, $Layer))) {
  $cb = $combos[$pick[0]]
  if (-not $cb) { continue }
  # Open the <select>, select its option by name, close it (focus + a letter key did not
  # reach the WebView's select).
  $ec = $cb.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern)
  $ec.Expand()
  # The options appear a moment after Expand (bounded: 10 x 300 ms).
  $opt = $null; $names = @()
  for ($t = 0; -not $opt -and $t -lt 10; $t++) {
    Start-Sleep -Milliseconds 300
    # The popup closes at once when the page is not focused: focus the select, expand again.
    if ($ec.Current.ExpandCollapseState -ne [System.Windows.Automation.ExpandCollapseState]::Expanded) {
      Log "select $($pick[0]) collapsed ($($ec.Current.ExpandCollapseState)): focus + expand"
      try { $cb.SetFocus() } catch { }
      $ec.Expand(); continue
    }
    $names = @(); foreach ($o in (Find-Type $cb ([System.Windows.Automation.ControlType]::ListItem))) { $names += $o.Current.Name; if ($o.Current.Name -eq $pick[1]) { $opt = $o } }
  }
  if ($opt) { $opt.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select() }
  else { "no option '$($pick[1])' in [$($names -join ', ')]" }
  try { $ec.Collapse() } catch { }
  Start-Sleep -Milliseconds 500
  "select $($pick[0]): $($cb.Current.Name) = $(try { $cb.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).Current.Value } catch { '?' })"
}
$open = $null; $close = $null
foreach ($b in (Find-Type $app ([System.Windows.Automation.ControlType]::Button))) {
  if ($b.Current.Name -like "*pen desktop widget") { $open = $b }
  if ($b.Current.Name -eq "Close" -and $b.Current.IsEnabled) { $close = $b }
}
# -Fresh: close the open widget window first (a new window instead of the reused one).
if ($Fresh -and $close) { Log "close the open widget window"; Invoke-El $close; Start-Sleep 3 }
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
# The widget window: a top-level "Tauri Window" other than the app (normal layer), or a
# child of Progman / WorkerW (desktop layer). Searched there only, never the whole desktop.
function Widget-Roots {
  foreach ($w in $UIA::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children, $Any)) {
    $c = $w.Current
    if ($Layer -eq "desktop") { if ($c.ClassName -in @("Progman", "WorkerW")) { $w } }
    elseif ($c.ClassName -eq "Tauri Window" -and $c.Name -ne $AppTitle) { $w }
  }
}
function Widget-Button([string]$label) {
  foreach ($root in @(Widget-Roots)) {
    foreach ($b in (Find-Type $root ([System.Windows.Automation.ControlType]::Button))) {
      if ($b.Current.Name -ceq $label -and $b.Current.BoundingRectangle.Width -gt 0) { return $b }
    }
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
foreach ($w in @(Widget-Roots)) { "{0} '{1}' {2}" -f $w.Current.ClassName, $w.Current.Name, $w.Current.BoundingRectangle }
$app = Restore-App
if ($app) { "app log:"; App-Log $app 6 }
