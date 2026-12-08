param([switch]$SkipBuild, [switch]$NoRegister)
# Build the Widgets Board provider from templates/windows-widget (synced repo) and register it
# as a loose package (Developer Mode): the provider alone, AppData write virtualization off, as
# the template fragment documents for an unpackaged host. The build runs over ssh; the
# registration needs the desktop session (over ssh: 0x80070005 access denied), so ui.ps1.
$ErrorActionPreference = "Stop"
$repo = "C:\work\tauri-plugin-widgets"
$prov = "C:\work\prov"
$pkg = "C:\work\pkg"
$arch = if ($env:PROCESSOR_ARCHITECTURE -eq "ARM64") { "arm64" } else { "x64" }

# Stop the old provider first: its files are about to be replaced.
Get-Process | Where-Object { $_.Name -like "*WidgetProvider*" } | ForEach-Object { "stop provider $($_.Id)"; Stop-Process -Id $_.Id -Force }

if (-not $SkipBuild) {
  if (Test-Path $prov) { Remove-Item -Recurse -Force $prov }
  Copy-Item -Recurse "$repo\templates\windows-widget" $prov
  $rep = @{
    "{{WIDGET_PROVIDER_CLSID}}" = "5c6e52b4-6fbd-4756-bf7a-7519325349f6"
    "{{WIDGET_DISPLAY_NAME}}" = "TauriWidgets"
    "{{PACKAGE_NAME}}" = "TauriWidgets"
    "{{WIDGET_EXTENSION_ID}}" = "TauriWidgets.Widgets"
    "{{WIDGET_DEFINITION_ID}}" = "TauriWidgets.Widget"
  }
  Get-ChildItem -Path $prov -Recurse -File | Where-Object { $_.Extension -in @(".xml", ".cs", ".csproj", ".json") } | ForEach-Object {
    $t = Get-Content $_.FullName -Raw
    foreach ($k in $rep.Keys) { $t = $t.Replace($k, $rep[$k]) }
    Set-Content -Path $_.FullName -Value $t -NoNewline
  }
  if (Test-Path $pkg) { Get-AppxPackage TauriWidgets | Remove-AppxPackage; Remove-Item -Recurse -Force $pkg }
  & cmd /c "dotnet publish `"$prov\WidgetProvider\WidgetProvider.csproj`" -c Release -p:Platform=$($arch.ToUpper()) -p:RuntimeIdentifier=win-$arch -p:Smoke=false --self-contained false -o $pkg 2>&1"
  if ($LASTEXITCODE -ne 0) { throw "dotnet publish failed: $LASTEXITCODE" }
}

if ($NoRegister) { return }

# Windows App Runtime 1.6 (framework + main + singleton + DDLM) from the restored NuGet package.
$sdk = Get-ChildItem "$env:USERPROFILE\.nuget\packages\microsoft.windowsappsdk" -Directory | Sort-Object Name | Select-Object -Last 1
foreach ($m in Get-ChildItem "$($sdk.FullName)\tools\MSIX\win10-$arch\*.msix") {
  try { Add-AppxPackage -Path $m.FullName -ErrorAction Stop; "runtime: $($m.Name)" } catch { "runtime: $($m.Name) already there" }
}

Copy-Item -Recurse -Force "$prov\Assets" "$pkg\"
$frag = Get-Content "$prov\Package.appxmanifest.fragment.xml" -Raw
$frag = [regex]::Replace($frag, '(?s)<!--.*?-->', '')
$manifest = @"
<?xml version="1.0" encoding="utf-8"?>
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
  xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10"
  xmlns:uap3="http://schemas.microsoft.com/appx/manifest/uap/windows10/3"
  xmlns:com="http://schemas.microsoft.com/appx/manifest/com/windows10"
  xmlns:desktop6="http://schemas.microsoft.com/appx/manifest/desktop/windows10/6"
  xmlns:rescap="http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities"
  IgnorableNamespaces="uap uap3 com desktop6 rescap">
  <Identity Name="TauriWidgets" Publisher="CN=TauriWidgetsDev" Version="1.0.0.0" ProcessorArchitecture="$arch" />
  <Properties>
    <DisplayName>TauriWidgets</DisplayName>
    <PublisherDisplayName>TauriWidgetsDev</PublisherDisplayName>
    <Logo>Assets\StoreLogo.png</Logo>
    <desktop6:FileSystemWriteVirtualization>disabled</desktop6:FileSystemWriteVirtualization>
  </Properties>
  <Dependencies>
    <TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.19041.0" MaxVersionTested="10.0.26100.0" />
    <PackageDependency Name="Microsoft.WindowsAppRuntime.1.6" MinVersion="6000.373.1641.0" Publisher="CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US" />
  </Dependencies>
  <Resources><Resource Language="en-us" /></Resources>
  <Capabilities>
    <rescap:Capability Name="runFullTrust" />
    <rescap:Capability Name="unvirtualizedResources" />
  </Capabilities>
  <Applications>
    <Application Id="App" Executable="TauriWidgets.WidgetProvider.exe" EntryPoint="Windows.FullTrustApplication">
      <uap:VisualElements DisplayName="TauriWidgets" Description="TauriWidgets provider" BackgroundColor="transparent"
        Square150x150Logo="Assets\StoreLogo.png" Square44x44Logo="Assets\StoreLogo.png" AppListEntry="none" />
$frag
    </Application>
  </Applications>
</Package>
"@
Set-Content -Path "$pkg\AppxManifest.xml" -Value $manifest -Encoding UTF8
Get-AppxPackage TauriWidgets | Remove-AppxPackage
Add-AppxPackage -Register "$pkg\AppxManifest.xml" -ForceApplicationShutdown
Get-AppxPackage TauriWidgets | Select-Object Name, PackageFullName, InstallLocation, Status | Format-List
