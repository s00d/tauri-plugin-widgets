param([int]$Max = 25)
# The example page's log lines ("[OK] ..." / "[ERR] ..."), newest first, of every app window.
. "$PSScriptRoot\lib.ps1"
foreach ($w in (Find-All $AppTitle)) {
  if ((Kind $w) -ne "ControlType.Window") { continue }
  "== window pid=$($w.Current.ProcessId)"
  App-Log $w $Max
}
