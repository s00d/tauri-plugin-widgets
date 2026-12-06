# End of a pass (over ssh): stop what it started, remove the provider package and the app,
# clear the logical id it set. The VM keeps running; C:\work\out (shots, logs) stays.
foreach ($p in (Get-Process example, example-notify -ErrorAction SilentlyContinue)) {
  if ($p.Path -like "C:\work\*") { "stop $($p.Name) $($p.Id)"; Stop-Process -Id $p.Id -Force }
}
foreach ($p in (Get-Process | Where-Object { $_.Path -like "C:\work\pkg\*" })) { "stop $($p.Name) $($p.Id)"; Stop-Process -Id $p.Id -Force }
foreach ($k in (Get-AppxPackage | Where-Object { $_.InstallLocation -like "C:\work\pkg*" })) { "remove $($k.PackageFullName)"; Remove-AppxPackage $k.PackageFullName }
Start-Sleep 2
foreach ($d in "C:\work\pkg", "C:\work\prov", "C:\work\app") { if (Test-Path $d) { Remove-Item -Recurse -Force $d; "removed $d" } }
[Environment]::SetEnvironmentVariable("TAURI_WIDGET_LOGICAL_ID", $null, "User")
"TAURI_WIDGET_LOGICAL_ID=$([Environment]::GetEnvironmentVariable('TAURI_WIDGET_LOGICAL_ID', 'User'))"
Remove-Item "HKCU:\Software\Classes\AppUserModelId\com.s00d.tauri-plugin-widgets-example" -Recurse -ErrorAction SilentlyContinue
"free C: $([math]::Round((Get-PSDrive C).Free / 1GB, 1)) GB"
