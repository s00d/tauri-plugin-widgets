# Helpers dot-sourced by the device scripts. They run in the interactive desktop session
# (ui.ps1 starts them there): UIA, synthetic input and screenshots need that session.
Add-Type -AssemblyName System.Drawing, System.Windows.Forms, UIAutomationClient, UIAutomationTypes
if (-not ("In" -as [type])) {
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class In {
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int dx, int dy, uint d, UIntPtr e);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern IntPtr GetDC(IntPtr h);
  [DllImport("user32.dll")] public static extern int ReleaseDC(IntPtr h, IntPtr dc);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetClassName(IntPtr h, System.Text.StringBuilder s, int n);
  public static string ForegroundClass() { var s = new System.Text.StringBuilder(256); GetClassName(GetForegroundWindow(), s, 256); return s.ToString(); }
  [DllImport("gdi32.dll")] public static extern bool BitBlt(IntPtr d, int x, int y, int w, int h, IntPtr s, int sx, int sy, uint op);
  public static void Key(params byte[] vks) { foreach (var k in vks) keybd_event(k,0,0,UIntPtr.Zero); Array.Reverse(vks); foreach (var k in vks) keybd_event(k,0,2,UIntPtr.Zero); }
  public static void Click(int x, int y, bool right) { SetCursorPos(x,y); System.Threading.Thread.Sleep(80); if (right) { mouse_event(8,0,0,0,UIntPtr.Zero); mouse_event(16,0,0,0,UIntPtr.Zero);} else { mouse_event(2,0,0,0,UIntPtr.Zero); mouse_event(4,0,0,0,UIntPtr.Zero);} }
}
"@
}
[In]::SetProcessDPIAware() | Out-Null

$Work = "C:\work"
$Out = "$Work\out"
$AppDir = "$Work\app"
$AppTitle = "Widget Plugin Example"
$CardName = "TauriWidgets"
$StoreFile = "$env:LOCALAPPDATA\tauri-plugin-widgets\widget_data.json"
New-Item -ItemType Directory -Force "$Out\shots" | Out-Null
$UIA = [System.Windows.Automation.AutomationElement]
$Desc = [System.Windows.Automation.TreeScope]::Descendants
$Any = [System.Windows.Automation.Condition]::TrueCondition

function Log([string]$m) { "$(Get-Date -Format HH:mm:ss.fff) $m" }

function Snap([string]$name) {
  $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $hdc = $g.GetHdc(); $src = [In]::GetDC([IntPtr]::Zero)
  [In]::BitBlt($hdc, 0, 0, $b.Width, $b.Height, $src, $b.Left, $b.Top, 0x40CC0020) | Out-Null
  [In]::ReleaseDC([IntPtr]::Zero, $src) | Out-Null; $g.ReleaseHdc($hdc)
  $bmp.Save("$Out\shots\$name.png", [System.Drawing.Imaging.ImageFormat]::Png)
  $g.Dispose(); $bmp.Dispose()
  "snap $name"
}

# $count screen frames of a region every $everyMs ms (animations: island, toast progress).
function Frames([string]$name, [int]$count, [int]$x = 0, [int]$y = 0, [int]$w = 1024, [int]$h = 768, [int]$everyMs = 100) {
  New-Item -ItemType Directory -Force "$Out\frames\$name" | Out-Null
  $bmp = New-Object System.Drawing.Bitmap $w, $h
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $sw = [Diagnostics.Stopwatch]::StartNew()
  for ($i = 0; $i -lt $count; $i++) {
    $hdc = $g.GetHdc(); $src = [In]::GetDC([IntPtr]::Zero)
    [In]::BitBlt($hdc, 0, 0, $w, $h, $src, $x, $y, 0x40CC0020) | Out-Null
    [In]::ReleaseDC([IntPtr]::Zero, $src) | Out-Null; $g.ReleaseHdc($hdc)
    $bmp.Save(("$Out\frames\$name\f{0:D4}.png" -f $i), [System.Drawing.Imaging.ImageFormat]::Png)
    $left = ($i + 1) * $everyMs - $sw.ElapsedMilliseconds; if ($left -gt 0) { Start-Sleep -Milliseconds $left }
  }
  $g.Dispose(); $bmp.Dispose()
  "frames $name $count in $($sw.ElapsedMilliseconds) ms"
}

function Find-Name([string]$name, $root = $UIA::RootElement, [int]$timeoutMs = 8000) {
  if (-not $root) { return $null }
  $cond = New-Object System.Windows.Automation.PropertyCondition($UIA::NameProperty, $name)
  $t0 = Get-Date
  do {
    $e = $root.FindFirst($Desc, $cond)
    if ($e) { return $e }
    Start-Sleep -Milliseconds 300
  } while (((Get-Date) - $t0).TotalMilliseconds -lt $timeoutMs)
  $null
}
function Find-All([string]$name, $root = $UIA::RootElement) { if (-not $root) { return @() }; $root.FindAll($Desc, (New-Object System.Windows.Automation.PropertyCondition($UIA::NameProperty, $name))) }
function Find-Type($root, $type) { if (-not $root) { return @() }; $root.FindAll($Desc, (New-Object System.Windows.Automation.PropertyCondition($UIA::ControlTypeProperty, $type))) }
function Kind($e) { $e.Current.ControlType.ProgrammaticName }

function Click-El($e) {
  $r = $e.Current.BoundingRectangle
  [In]::Click([int]($r.X + $r.Width / 2), [int]($r.Y + $r.Height / 2), $false)
}
function Invoke-El($e) {
  try { $e.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke() } catch { Click-El $e }
}
function Wheel([int]$x, [int]$y, [int]$clicks) {
  [In]::SetCursorPos($x, $y) | Out-Null
  for ($i = 0; $i -lt [Math]::Abs($clicks); $i++) {
    [In]::mouse_event(0x800, 0, 0, $(if ($clicks -gt 0) { [uint32]4294967176 } else { [uint32]120 }), [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 120
  }
}
function Dump-Names($root, [int]$max = 300) {
  $i = 0
  foreach ($e in $root.FindAll($Desc, $Any)) { if ($i++ -ge $max) { break }; $c = $e.Current; if ($c.Name) { "{0} | {1} | {2}" -f $c.ControlType.ProgrammaticName, $c.Name, $c.BoundingRectangle } }
}

# --- Widgets Board ---
# Open = the Board (class WindowsDashboard) is the foreground window. A Descendants search
# of the desktop for its "Add Widgets" button walks the Board's whole UIA tree: seconds per
# call, a minute once the Board is busy.
function Board-IsOpen { [In]::ForegroundClass() -eq "WindowsDashboard" }
function Board-Open { if (-not (Board-IsOpen)) { [In]::Key(0x5B, 0x57); Start-Sleep -Seconds 4 } }
function Board-Close {
  if (Board-IsOpen) { [In]::Key(0x5B, 0x57); Start-Sleep -Milliseconds 1500 }
  # Win+W sometimes leaves the Board open (seen with a Large card focused; Esc never closes
  # it): a click outside the Board (it spans x < 772 on 1024 wide) always does.
  if (Board-IsOpen) { [In]::Click(1010, 4, $false); Start-Sleep -Milliseconds 1500 }
  if (Board-IsOpen) { throw "Board did not close (foreground still WindowsDashboard)" }
}
function Board-Window { $UIA::RootElement.FindFirst([System.Windows.Automation.TreeScope]::Children, (New-Object System.Windows.Automation.PropertyCondition($UIA::ClassNameProperty, "WindowsDashboard"))) }
# Our pinned cards (UIA groups named after the widget), Board open and scrolled to them.
function Board-Cards([int]$scroll = 15) {
  $cards = @()
  for ($try = 0; $cards.Count -eq 0 -and $try -lt 3; $try++) {
    if ($try -gt 0) { Start-Sleep 2 }
    Board-Open
    if ($scroll) { Wheel 420 400 $scroll; Start-Sleep 2 }
    # The card's group shows up twice in UIA (same rect): one per rect, top to bottom.
    $seen = @{}
    $cards = @(Find-All $CardName (Board-Window) | Where-Object { (Kind $_) -eq "ControlType.Group" } |
      Where-Object { $k = [string]$_.Current.BoundingRectangle; if ($seen[$k]) { $false } else { $seen[$k] = 1; $true } } |
      Sort-Object { $_.Current.BoundingRectangle.Y }, { $_.Current.BoundingRectangle.X })
  }
  $cards
}
function Card-Text($card, [int]$max = 60) { (Dump-Names $card $max | Select-Object -Unique) -join " / " }

# --- the example app ---
function App-Window([int]$timeoutMs = 5000) {
  $t0 = Get-Date
  # Top-level windows only (Children of the root): a Descendants walk of the whole desktop
  # came back without it now and then while the Board was closing.
  $cond = New-Object System.Windows.Automation.PropertyCondition($UIA::NameProperty, $AppTitle)
  do {
    foreach ($w in $UIA::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children, $cond)) { if ((Kind $w) -eq "ControlType.Window") { return $w } }
    Start-Sleep -Milliseconds 300
  } while (((Get-Date) - $t0).TotalMilliseconds -lt $timeoutMs)
  $null
}
# Bring the app window up (restore if minimized) and focus it by its title bar.
function Restore-App {
  # By the app window's own handle: the process's MainWindowHandle can be a desktop widget
  # window, and a minimized app window (Win+D) has an infinite rect.
  $a = App-Window
  if (-not $a) { return $null }
  $h = [IntPtr]$a.Current.NativeWindowHandle
  [In]::ShowWindow($h, 9) | Out-Null; [In]::SetForegroundWindow($h) | Out-Null
  Start-Sleep 1
  $a = App-Window
  $r = $a.Current.BoundingRectangle
  if ([double]::IsInfinity($r.X)) { Log "app window still minimized"; return $null }
  [In]::Click([int]($r.X + 120), [int]($r.Y + 12), $false); Start-Sleep -Milliseconds 500
  # A wheel tick makes the WebView refresh its UIA bounds (stale -32000 after a restore).
  Wheel ([int]($r.X + 200)) ([int]($r.Y + 300)) 1; Wheel ([int]($r.X + 200)) ([int]($r.Y + 300)) -1; Start-Sleep 2
  App-Window
}
# A tab of the example page ("Presets", "Controls", ...).
function App-Tab($app, [string]$name) {
  # The tab strip is at the top of the page: scroll there first (a preset click below
  # leaves the page scrolled, and the tab's UIA rect stale).
  $r = $app.Current.BoundingRectangle
  Wheel ([int]($r.X + $r.Width / 2)) ([int]($r.Y + 300)) -20; Start-Sleep 1
  $tab = Find-Name $name $app 3000
  if (-not $tab) { return $false }
  Click-El $tab; Start-Sleep 1
  $true
}
# The page's log lines ("hh:mm:ss AM [OK] ..."), newest first.
function App-Log($app, [int]$max = 10) {
  $n = 0
  foreach ($t in $app.FindAll($Desc, $Any)) { $s = $t.Current.Name; if ($s -match '(AM|PM) \[') { $s; if (++$n -ge $max) { break } } }
}
function Store { if (Test-Path $StoreFile) { Get-Content $StoreFile -Raw | ConvertFrom-Json } }
function Widget-Processes { Get-Process | Where-Object { $_.Name -like "*WidgetProvider*" -or $_.Name -eq "example" -or $_.Name -eq "example-notify" } | ForEach-Object { "$($_.Name) pid=$($_.Id) start=$($_.StartTime.ToString('HH:mm:ss')) path=$($_.Path)" } }
