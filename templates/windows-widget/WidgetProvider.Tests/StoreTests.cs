using System.Text.Json;
using TauriWidgets.WidgetProvider;
using Xunit;

namespace TauriWidgets.WidgetProvider.Tests;

/// <summary>
/// widget_data.json is shared by the provider and the Rust host, each reading while the other
/// writes (ADR 0011 I4, finding S10). The host reads like Rust <c>std::fs</c>: share Read | Write |
/// Delete, and writes like <c>atomic_write</c>: temp file + <c>std::fs::rename</c> over the target
/// (<see cref="WidgetStore.RenameOver"/> is that algorithm).
/// </summary>
public sealed class StoreTests : IDisposable
{
    private const int Writes = 300;
    private readonly DirectoryInfo _dir = Directory.CreateTempSubdirectory("tpw-store-");
    private string MapPath => Path.Combine(_dir.FullName, "widget_data.json");

    public void Dispose() => _dir.Delete(recursive: true);

    /// <summary>
    /// Given a provider store with one queued tap,
    /// when the provider queues 300 more taps while the host reads the file in a loop,
    /// then every host read is a whole map whose nonce never goes back,
    /// and the final map holds all 301 taps.
    /// </summary>
    [Fact]
    public void HostReaderNeverSeesAPartialMap()
    {
        using var store = new WidgetStore(MapPath);
        store.EnqueueAction("tap", "w", null);

        var bad = new List<string>();
        var reads = 0;
        var done = false;
        using var firstRead = new ManualResetEventSlim();
        var reader = new Thread(() =>
        {
            var last = 0UL;
            while (!Volatile.Read(ref done))
            {
                try
                {
                    var nonce = ulong.Parse(HostRead()[WidgetStore.MetaNonceKey]);
                    if (nonce < last) bad.Add($"nonce went back {last} -> {nonce}");
                    last = nonce;
                }
                catch (Exception e)
                {
                    bad.Add($"{e.GetType().Name}: {e.Message}");
                }
                reads++;
                firstRead.Set();
            }
        });
        reader.Start();
        firstRead.Wait();

        for (var i = 0; i < Writes; i++) store.EnqueueAction("tap", "w", null);
        Volatile.Write(ref done, true);
        reader.Join();

        Assert.True(reads > 0);
        Assert.Empty(bad.Distinct());
        var queue = JsonSerializer.Deserialize<JsonElement[]>(HostRead()[WidgetStore.PendingActionsKey])!;
        Assert.Equal(Writes + 1, queue.Length);
    }

    /// <summary>
    /// Given a map file,
    /// when the host renames a new map over it 300 times while the provider reads it in a loop,
    /// then no host rename fails (the provider's read never holds the file against delete).
    /// </summary>
    [Fact]
    public void ProviderReadsNeverBlockHostRename()
    {
        File.WriteAllText(MapPath, """{"__meta_nonce__":"0"}""");

        var done = false;
        using var firstRead = new ManualResetEventSlim();
        var reader = new Thread(() =>
        {
            while (!Volatile.Read(ref done))
            {
                try { WidgetStore.ReadShared(MapPath); } catch (IOException) { }
                firstRead.Set();
            }
        });
        reader.Start();
        firstRead.Wait();

        var failed = new List<string>();
        for (var i = 1; i <= Writes; i++)
        {
            var tmp = MapPath + $".tmp.host.{i}";
            File.WriteAllText(tmp, $$"""{"__meta_nonce__":"{{i}}"}""");
            try
            {
                WidgetStore.RenameOver(tmp, MapPath); // the algorithm of Rust std::fs::rename
            }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException or System.ComponentModel.Win32Exception)
            {
                failed.Add($"{e.GetType().Name}: {e.Message}");
                File.Delete(tmp);
            }
        }
        Volatile.Write(ref done, true);
        reader.Join();

        Assert.Empty(failed.Distinct());
    }

    /// <summary>
    /// Given a map file another tool wrote with a UTF-8 BOM (Windows PowerShell 5
    /// <c>Set-Content -Encoding UTF8</c>),
    /// when the provider loads it,
    /// then it reads the keys (its reader skips the BOM, as the Rust host's does).
    /// </summary>
    [Fact]
    public void AMapFileWithAUtf8BomReads()
    {
        File.WriteAllText(MapPath, """{"tool":"x"}""", new System.Text.UTF8Encoding(encoderShouldEmitUTF8Identifier: true));
        Assert.Equal(0xEF, File.ReadAllBytes(MapPath)[0]);
        using var store = new WidgetStore(MapPath);
        Assert.Equal("x", store.Get("tool"));
    }

    private Dictionary<string, string> HostRead()
    {
        using var stream = new FileStream(MapPath, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
        using var text = new StreamReader(stream);
        // The host decodes every value (ADR 0015): the provider writes envelopes.
        return JsonSerializer.Deserialize<Dictionary<string, string>>(text.ReadToEnd())!
            .ToDictionary(kv => kv.Key, kv => WidgetCodec.Text(kv.Value));
    }
}
