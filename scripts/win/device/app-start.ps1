param([string]$Exe = "example.exe", [string]$ArgsLine = "")
# Start the example app (C:\work\app\<Exe>) in this session and wait for its window.
. "$PSScriptRoot\lib.ps1"
# Toast AppUserModelID of the build = the tauri identifier (what an installer registers).
$aumid = "com.s00d.tauri-plugin-widgets-example"
New-Item -Force "HKCU:\Software\Classes\AppUserModelId\$aumid" | Out-Null
Set-ItemProperty "HKCU:\Software\Classes\AppUserModelId\$aumid" -Name DisplayName -Value "widget-example"
# The Board provider reads the card of this logical widget id (the example's widgetId).
[Environment]::SetEnvironmentVariable("TAURI_WIDGET_LOGICAL_ID", "example", "User")
$env:WIDGET_DEBUG = "1"
$a = @{ FilePath = "$AppDir\$Exe"; PassThru = $true; RedirectStandardError = "$Out\app-err.txt"; RedirectStandardOutput = "$Out\app-out.txt" }
if ($ArgsLine) { $a.ArgumentList = $ArgsLine }
$p = Start-Process @a
"pid=$($p.Id)"
$w = Find-Name $AppTitle $UIA::RootElement 20000
"window=$($w -ne $null)"
Start-Sleep 3
Snap "app-start"
