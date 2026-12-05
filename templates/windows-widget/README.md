# Windows Widgets Board provider (Adaptive Cards)

Scaffold produced by `npx tauri-plugin-widgets-api init-windows`.

## What this is

- C# `IWidgetProvider` that reads `widget_data.json` written by the Tauri Rust host.
- Keys: `ac:template:{widgetId}`, `ac:data:{widgetId}`, `pending_actions`.
- Adaptive Card JSON is **transpiled in Rust** (`to_adaptive_card`, with chart/canvas/gauge rasterized to PNG data URIs).
- With the app closed the provider starts the app exe in its helper mode (`app.exe --tauri-widgets-board`,
  path in the store's `board_host`, written at each app start): it applies a `set` tap and redraws the
  card at its `ac:next:{widgetId}` (next timeline entry, timer tick) with the plugin's Rust core, then exits
  before any Tauri code runs. Register the plugin in `tauri::Builder` (`.plugin(tauri_plugin_widgets::init())`)
  so that check comes before your windows.
- Timers and `startAt`/`endAt` progress are static text on the Board (Adaptive Cards have no clock):
  the card is redrawn once a minute, app open or closed, so a countdown moves in one-minute steps.
  Not faster: each card update costs the Widgets Board seconds of CPU (measured on a Windows 11
  ARM VM: about 4 s for a 70 kB card with 30 inline images, 1.3 s for 23 kB); Microsoft documents
  no update interval.
- A tap queues `{action, widgetId: <TAURI_WIDGET_LOGICAL_ID>, instance: <board widget id>, group}`;
  `group` is the one the host wrote that card under (`ac:group:{widgetId}`). A `set` tap goes through
  the helper, which queues `$state` and the action itself.
- The provider keeps running while any widget is pinned (a hidden, deactivated one included).
- `PreviewHost/` — headless AC → PNG for goldens (`tests/golden/windows/`, record on Windows VM).

See also: plugin docs [Windows surfaces](https://s00d.github.io/tauri-plugin-widgets/contributing/windows-surfaces) (Widgets Board vs WorkerW wallpaper).

## Before packaging

1. Generate your own COM CLSID:

```powershell
[guid]::NewGuid().ToString()
```

2. Replace `{{WIDGET_PROVIDER_CLSID}}` in Provider.cs + Package.appxmanifest.fragment.xml

3. Merge the fragment into your MSIX `Package.appxmanifest` (`com` + `uap3`). Include `Assets/StoreLogo.png`.
   Sparse package (unpackaged host, this package only for the provider): also the commented opt-out at the
   top of the fragment, or the host never sees a `widget_data.json` the provider created first (MSIX AppData
   write virtualization). Host in the same package: nothing more.

4. Store path: both sides default to `%LOCALAPPDATA%\tauri-plugin-widgets\widget_data.json`. Widgets Board
   starts the provider, not your app, so `TAURI_WIDGETS_DATA` / `TAURI_WIDGET_LOGICAL_ID` set only in the
   host process never reach it; set them as user environment variables if you need them:

```powershell
setx TAURI_WIDGETS_DATA "<dir containing widget_data.json>"
setx TAURI_WIDGET_LOGICAL_ID default
```

## Build

```powershell
# Minimal UTM (no Appx/PRI tooling):
dotnet build WidgetProvider/WidgetProvider.csproj -c Release -p:Smoke=true -p:Platform=ARM64 -p:RuntimeIdentifier=win-arm64

# Full WinAppSDK (after just win-bootstrap / VS Build Tools):
dotnet build WidgetProvider/WidgetProvider.csproj -c Release -p:Smoke=false

# PreviewHost PNG:
dotnet build PreviewHost/PreviewHost.csproj -c Release -p:Smoke=true
# Full Adaptive Cards renderer (Widgets Board parity goldens):
dotnet build PreviewHost/PreviewHost.csproj -c Release -p:Smoke=false
# Capture: just test-windows-visual / scripts/win/shot.ps1 -Mode visual

# Store tests (plugin repo, on Windows: NTFS replace / sharing semantics):
dotnet test WidgetProvider.Tests/WidgetProvider.Tests.csproj
```

Pack / sideload helpers live in the plugin repo: `scripts/win/pack.ps1`, `scripts/win/sideload.ps1` (`just win-pack` / `pnpm win-pack`, same for sideload).

## Dev certificate

`Identity/@Publisher` in your MSIX manifest **must** match the cert Subject. Scaffold includes `DevCert.ps1`; regenerate after setting Publisher:

```bash
npx tauri-widgets signing --dev-cert
# → prints script + writes src-tauri/windows-widget/DevCert.ps1
```

```powershell
# elevated
powershell -ExecutionPolicy Bypass -File src-tauri/windows-widget/DevCert.ps1 -MsixPath path\to\app.msix
```
