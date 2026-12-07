using System.Linq;
using System.Collections.Concurrent;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text.Json;
using Microsoft.Win32.SafeHandles;

namespace TauriWidgets.WidgetProvider;

/// <summary>
/// Reads the same widget_data.json map the Rust host writes on desktop Windows.
/// Keys: config:{id}, ac:template:{id}, ac:data:{id}, pending_actions, __meta_nonce__.
/// Every value is stored as a <see cref="WidgetCodec"/> envelope (ADR 0015): the map holds the
/// stored forms, <see cref="Get"/> decodes the one value asked for, writers envelope.
/// </summary>
public sealed class WidgetStore : IDisposable
{
    /// <summary>The provider template's version: <c>tauri-widgets doctor</c> compares an app's copy
    /// with the plugin's and asks for <c>init-windows --force</c> when it is older (2: the codec, ADR 0015).</summary>
    public const int TemplateVersion = 2;

    public const string PendingActionsKey = "pending_actions";
    public const string MetaNonceKey = "__meta_nonce__";

    private readonly string _path;
    private readonly FileSystemWatcher _watcher;
    private readonly object _gate = new();
    private Dictionary<string, string> _map = new(StringComparer.Ordinal);
    private readonly ConcurrentDictionary<string, byte> _knownWidgets = new(StringComparer.Ordinal);

    public event Action? Changed;

    /// <summary>Cards bundled by <c>init-windows --initial</c> (ADR 0008 §1), next to the exe.</summary>
    public const string BundledCardsFile = "initial-cards.json";
    private readonly Dictionary<string, string> _bundled;

    public WidgetStore(string? path = null, string? bundledCardsPath = null)
    {
        _bundled = LoadBundled(bundledCardsPath ?? Path.Combine(AppContext.BaseDirectory, BundledCardsFile));
        _path = path ?? DefaultPath();
        Directory.CreateDirectory(Path.GetDirectoryName(_path)!);
        Reload();

        _watcher = new FileSystemWatcher(Path.GetDirectoryName(_path)!)
        {
            Filter = Path.GetFileName(_path),
            NotifyFilter = NotifyFilters.LastWrite | NotifyFilters.Size | NotifyFilters.CreationTime,
            EnableRaisingEvents = true,
        };
        _watcher.Changed += (_, _) => OnDiskChanged();
        _watcher.Created += (_, _) => OnDiskChanged();
        _watcher.Renamed += (_, e) =>
        {
            if (string.Equals(e.FullPath, _path, StringComparison.OrdinalIgnoreCase)
                || string.Equals(e.OldFullPath, _path, StringComparison.OrdinalIgnoreCase)
                || string.Equals(Path.GetFileName(e.FullPath), Path.GetFileName(_path), StringComparison.OrdinalIgnoreCase))
            {
                OnDiskChanged();
            }
        };
        // Atomic host writes replace via rename — watch the directory for .tmp → final.
        _watcher.NotifyFilter |= NotifyFilters.FileName;
    }

    public static string DefaultPath()
    {
        var local = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
        // Same order as the Rust host (desktop.rs `storage_path`), so both open one map.
        foreach (var key in new[] { "TAURI_WIDGETS_DATA", "WIDGET_DATA_DIR" })
        {
            var env = Environment.GetEnvironmentVariable(key);
            if (!string.IsNullOrWhiteSpace(env))
            {
                // A directory or a full .json path.
                var p = env.Trim();
                if (p.EndsWith(".json", StringComparison.OrdinalIgnoreCase))
                {
                    return p;
                }
                return Path.Combine(p, "widget_data.json");
            }
        }
        // Must match Rust desktop.rs Windows storage_path default.
        return Path.Combine(local, "tauri-plugin-widgets", "widget_data.json");
    }

    /// <summary><c>{"cards": {"&lt;widgetId&gt;": card}}</c>; empty when missing or unreadable.</summary>
    private static Dictionary<string, string> LoadBundled(string path)
    {
        var out_ = new Dictionary<string, string>(StringComparer.Ordinal);
        try
        {
            using var doc = JsonDocument.Parse(File.ReadAllText(path));
            if (doc.RootElement.TryGetProperty("cards", out var cards) && cards.ValueKind == JsonValueKind.Object)
            {
                foreach (var c in cards.EnumerateObject())
                {
                    if (c.Value.ValueKind == JsonValueKind.Object) out_[c.Name] = c.Value.GetRawText();
                }
            }
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or JsonException)
        {
            // No bundled default: "Waiting for host…" until the app writes a card.
        }
        return out_;
    }

    public static string TemplateKey(string widgetId) => $"ac:template:{widgetId}";
    public static string DataKey(string widgetId) => $"ac:data:{widgetId}";
    public static string ConfigKey(string widgetId) => $"config:{widgetId}";
    /// <summary>Group the host wrote the card under (Rust <c>adaptive_card::ac_group_key</c>).</summary>
    public static string GroupKey(string widgetId) => $"ac:group:{widgetId}";

    /// <summary>Placed Widgets Board instances, read by the host's <c>getActiveWidgets</c>.</summary>
    public const string BoardWidgetsKey = "board_widgets";

    /// <summary>Logical widget id the host writes configs under (<c>setWidgetConfig(…, widgetId)</c>).</summary>
    public static string LogicalId() =>
        Environment.GetEnvironmentVariable("TAURI_WIDGET_LOGICAL_ID") is { Length: > 0 } id ? id : "default";

    public void TrackWidget(string widgetId)
    {
        if (_knownWidgets.TryAdd(widgetId, 0)) PublishBoardWidgets();
    }

    public void UntrackWidget(string widgetId)
    {
        if (_knownWidgets.TryRemove(widgetId, out _)) PublishBoardWidgets();
    }

    /// <summary><c>[{widgetId, instance}]</c> of every tracked board widget.</summary>
    private void PublishBoardWidgets()
    {
        lock (_gate)
        {
            WithFileLock(() =>
            {
                ReloadUnlocked();
                var logical = LogicalId();
                var list = _knownWidgets.Keys.OrderBy(k => k, StringComparer.Ordinal)
                    .Select(k => new Dictionary<string, string> { ["widgetId"] = logical, ["instance"] = k })
                    .ToList();
                _map[BoardWidgetsKey] = WidgetCodec.Envelope(JsonSerializer.Serialize(list));
                BumpMetaUnlocked();
                WriteUnlocked();
            });
        }
    }

    public IReadOnlyCollection<string> KnownWidgets => _knownWidgets.Keys.ToArray();

    public string? Get(string key)
    {
        lock (_gate)
        {
            return _map.TryGetValue(key, out var v) ? WidgetCodec.Readable(v) : null;
        }
    }

    /// <summary>Ids a board instance's card is looked up under, most specific first.</summary>
    private static string[] InstanceKeys(string boardId)
    {
        var logical = LogicalId();
        return new[] { $"{logical}#{boardId}", boardId, logical, "default" };
    }

    /// <summary><c>ac:next:{key}</c>: wall ms the card of <c>key</c> must be drawn again (Rust <c>board::ac_next_key</c>).</summary>
    public static string NextKey(string key) => $"ac:next:{key}";

    /// <summary><c>{"exe", "images"}</c> the host writes at start: the app exe is the provider's helper.</summary>
    public const string BoardHostKey = "board_host";

    /// <summary>The app exe that runs the helper (<see cref="BoardHelper"/>), or null before the app's first run.</summary>
    public string? HelperExe()
    {
        try
        {
            using var doc = JsonDocument.Parse(Get(BoardHostKey) ?? "{}");
            return doc.RootElement.TryGetProperty("exe", out var exe) && exe.ValueKind == JsonValueKind.String
                ? exe.GetString()
                : null;
        }
        catch (JsonException)
        {
            return null;
        }
    }

    /// <summary>Store key the card of a board instance is under (see <see cref="GetInstanceCard"/>): the logical id before any card.</summary>
    public string CardKey(string boardId) =>
        InstanceKeys(boardId).FirstOrDefault(k => Get(TemplateKey(k)) is not null) ?? LogicalId();

    /// <summary>Card of one board instance: its own (<c>setWidgetConfig(…, instance)</c>), then the logical widget's, then the bundled one.</summary>
    public (string Template, string Data) GetInstanceCard(string boardId)
    {
        var logical = LogicalId();
        foreach (var key in InstanceKeys(boardId))
        {
            if (Get(TemplateKey(key)) is not null) return GetAdaptiveCard(key);
        }
        // Read order store → bundled default → "Waiting for host…" (ADR 0008 §1).
        foreach (var key in new[] { logical, "default" })
        {
            if (_bundled.TryGetValue(key, out var card)) return (card, "{}");
        }
        return GetAdaptiveCard(logical);
    }

    public (string Template, string Data) GetAdaptiveCard(string widgetId)
    {
        var template = Get(TemplateKey(widgetId))
            ?? """{"type":"AdaptiveCard","version":"1.5","body":[{"type":"TextBlock","text":"Waiting for host…","wrap":true}]}""";
        var data = Get(DataKey(widgetId)) ?? "{}";
        return (template, data);
    }

    /// <summary>Queues a tap on board instance <paramref name="boardId"/> for the host: the
    /// logical <c>widgetId</c> the app configured, the board id as <c>instance</c>, and the group
    /// the host wrote that instance's card under (<c>default</c> before any card).</summary>
    public void EnqueueAction(string verb, string boardId, JsonElement? data)
    {
        lock (_gate)
        {
            WithFileLock(() =>
            {
                ReloadUnlocked();
                var list = new List<JsonElement>();
                var raw = WidgetCodec.Readable(_map.GetValueOrDefault(PendingActionsKey));
                if (!string.IsNullOrWhiteSpace(raw))
                {
                    try
                    {
                        using var doc = JsonDocument.Parse(raw);
                        if (doc.RootElement.ValueKind == JsonValueKind.Array)
                        {
                            foreach (var el in doc.RootElement.EnumerateArray())
                            {
                                list.Add(el.Clone());
                            }
                        }
                    }
                    catch
                    {
                        // reset corrupt queue
                    }
                }

                using var envelope = JsonDocument.Parse(JsonSerializer.Serialize(new Dictionary<string, object?>
                {
                    ["action"] = verb,
                    ["payload"] = data.HasValue ? data.Value.GetRawText() : null,
                    ["ts"] = DateTimeOffset.UtcNow.ToUnixTimeMilliseconds(),
                    ["widgetId"] = LogicalId(),
                    ["instance"] = boardId,
                    ["group"] = InstanceKeys(boardId)
                        .Select(k => WidgetCodec.Readable(_map.GetValueOrDefault(GroupKey(k))))
                        .FirstOrDefault(g => !string.IsNullOrEmpty(g)) ?? "default",
                }));
                list.Add(envelope.RootElement.Clone());

                _map[PendingActionsKey] = WidgetCodec.Envelope(JsonSerializer.Serialize(list));
                BumpMetaUnlocked();
                WriteUnlocked();
            });
        }
    }

    /// <summary>Appends a board report (analytics / error JSON) to <c>provider.log</c> next to the map.</summary>
    public void Log(string kind, string widgetId, string? json)
    {
        try
        {
            var line = JsonSerializer.Serialize(new Dictionary<string, object?>
            {
                ["ts"] = DateTimeOffset.UtcNow.ToUnixTimeMilliseconds(),
                ["kind"] = kind,
                ["widgetId"] = widgetId,
                ["json"] = json,
            });
            lock (_gate)
            {
                File.AppendAllText(Path.Combine(Path.GetDirectoryName(_path)!, "provider.log"), line + "\n");
            }
        }
        catch
        {
            // diagnostics only
        }
    }

    public void Dispose()
    {
        _watcher.Dispose();
    }

    private void OnDiskChanged()
    {
        try
        {
            // Brief settle — writers may replace atomically.
            Thread.Sleep(40);
            Reload();
            Changed?.Invoke();
        }
        catch
        {
            // ignore transient IO
        }
    }

    private void Reload()
    {
        lock (_gate)
        {
            ReloadUnlocked();
        }
    }

    private void ReloadUnlocked()
    {
        if (!File.Exists(_path))
        {
            _map = new Dictionary<string, string>(StringComparer.Ordinal);
            return;
        }

        try
        {
            var json = ReadShared(_path);
            var parsed = JsonSerializer.Deserialize<Dictionary<string, string>>(json);
            _map = parsed ?? new Dictionary<string, string>(StringComparer.Ordinal);
        }
        catch
        {
            // keep previous map on parse failure
        }
    }

    private void BumpMetaUnlocked()
    {
        var nonce = 0UL;
        if (WidgetCodec.Readable(_map.GetValueOrDefault(MetaNonceKey)) is { } s)
        {
            _ = ulong.TryParse(s, out nonce);
        }
        _map[MetaNonceKey] = WidgetCodec.Envelope((nonce + 1).ToString());
        _map["__meta_updated_at__"] = WidgetCodec.Envelope(DateTimeOffset.UtcNow.ToUnixTimeMilliseconds().ToString());
    }

    /// <summary>
    /// Runs reload → modify → write under the cross-process <c>{path}.lock</c> (FileShare.None), the same
    /// lock the Rust host takes in <c>persist_windows_shared_map</c>. The disk copy read under the lock is the
    /// base, so a host write (or a host-drained <c>pending_actions</c>) is never overwritten by stale memory.
    /// </summary>
    private void WithFileLock(Action body)
    {
        var lockPath = _path + ".lock";
        FileStream? lockStream = null;
        for (var attempt = 0; lockStream is null; attempt++)
        {
            try
            {
                lockStream = new FileStream(lockPath, FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.None);
            }
            catch (IOException) when (attempt < 100)
            {
                // Held by the host (sharing violation): retry like the Rust side, 100 × 20 ms.
                Thread.Sleep(20);
            }
        }
        using (lockStream)
        {
            body();
        }
    }

    /// <summary>
    /// Reads the map without blocking writers: share Read | Write | Delete, as Rust <c>std::fs</c> opens
    /// it, so the host's rename over the file never fails while the provider reads.
    /// </summary>
    internal static string ReadShared(string path)
    {
        using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
        using var reader = new StreamReader(stream);
        return reader.ReadToEnd();
    }

    /// <summary>
    /// Writes <c>_map</c>; call only inside <see cref="WithFileLock"/> after <see cref="ReloadUnlocked"/>.
    /// Temp file in the same directory, then one rename over the map: a reader sees the old map or the
    /// new one, never a truncated or missing file (ADR 0011 I4).
    /// </summary>
    private void WriteUnlocked()
    {
        var tmp = _path + ".tmp";
        File.WriteAllText(tmp, JsonSerializer.Serialize(_map));
        RenameOver(tmp, _path);
    }

    /// <summary>
    /// Rust <c>std::fs::rename</c> on Windows: <c>MoveFileEx(REPLACE_EXISTING)</c>, and when a reader has
    /// the target open (access denied) a POSIX-semantics rename, which replaces it under the open handle.
    /// Not <c>File.Replace</c>: <c>ReplaceFile</c> lets a concurrent reader see the map missing or locked.
    /// </summary>
    internal static void RenameOver(string tmp, string path)
    {
        try
        {
            File.Move(tmp, path, overwrite: true);
        }
        catch (UnauthorizedAccessException) when (OperatingSystem.IsWindows())
        {
            PosixRename(tmp, Path.GetFullPath(path));
        }
    }

    private static void PosixRename(string from, string to)
    {
        const uint Delete = 0x00010000;
        const int FileRenameInfoEx = 22;
        const uint ReplaceIfExists = 0x1, PosixSemantics = 0x2;

        using var handle = CreateFileW(from, Delete, FileShare.ReadWrite | FileShare.Delete, IntPtr.Zero, FileMode.Open, 0, IntPtr.Zero);
        if (handle.IsInvalid) throw new Win32Exception(Marshal.GetLastWin32Error(), $"open {from}");

        // FILE_RENAME_INFO { union { BOOLEAN; DWORD Flags }; HANDLE RootDirectory; DWORD FileNameLength; WCHAR FileName[] }
        var nameOffset = IntPtr.Size * 2 + 4;
        var name = to.ToCharArray();
        var size = nameOffset + (name.Length + 1) * 2;
        var info = Marshal.AllocHGlobal(size);
        try
        {
            Marshal.Copy(new byte[size], 0, info, size);
            Marshal.WriteInt32(info, 0, (int)(ReplaceIfExists | PosixSemantics));
            Marshal.WriteInt32(info, IntPtr.Size * 2, name.Length * 2);
            Marshal.Copy(name, 0, info + nameOffset, name.Length);
            if (!SetFileInformationByHandle(handle, FileRenameInfoEx, info, size))
            {
                throw new Win32Exception(Marshal.GetLastWin32Error(), $"rename {from} -> {to}");
            }
        }
        finally
        {
            Marshal.FreeHGlobal(info);
        }
    }

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern SafeFileHandle CreateFileW(string name, uint access, FileShare share, IntPtr security, FileMode mode, uint flags, IntPtr template);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool SetFileInformationByHandle(SafeFileHandle handle, int infoClass, IntPtr info, int size);
}
