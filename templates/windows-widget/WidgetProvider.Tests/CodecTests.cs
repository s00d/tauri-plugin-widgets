using System.Text.Json;
using System.Text.Json.Nodes;
using TauriWidgets.WidgetProvider;
using Xunit;

namespace TauriWidgets.WidgetProvider.Tests;

/// <summary>
/// Shared codec corpus <c>tests/fixtures/codec/</c> (ADR 0015; Rust <c>corpus_codec</c>, Swift and
/// Kotlin <c>CorpusCodec</c>): the provider reads every vector as listed, writes envelopes Rust
/// reads (<c>by-dotnet.json</c>), and reads 0.8.0 and mixed maps through <see cref="WidgetStore"/>.
/// </summary>
public sealed class CodecTests : IDisposable
{
    private const int ActivityMax = 64 * 1024;
    private readonly DirectoryInfo _tmp = Directory.CreateTempSubdirectory("tpw-codec-");

    public void Dispose() => _tmp.Delete(recursive: true);

    private static string Dir()
    {
        for (var d = new DirectoryInfo(AppContext.BaseDirectory); d is not null; d = d.Parent)
        {
            var c = Path.Combine(d.FullName, "tests", "fixtures", "codec");
            if (Directory.Exists(c)) return c;
        }
        throw new DirectoryNotFoundException("tests/fixtures/codec above " + AppContext.BaseDirectory);
    }

    private static JsonNode Json(string name) => JsonNode.Parse(File.ReadAllText(Path.Combine(Dir(), name)))!;

    private static IEnumerable<JsonObject> Cases() => Json("vectors.json")["cases"]!.AsArray().Select(c => c!.AsObject());

    /// <summary>The text a case reads as: <c>text</c>, else <c>repeat.s</c> × <c>repeat.n</c>.</summary>
    private static string? TextOf(JsonObject c) =>
        c["text"]?.GetValue<string>()
        ?? (c["repeat"] is JsonObject r ? string.Concat(Enumerable.Repeat(r["s"]!.GetValue<string>(), r["n"]!.GetValue<int>())) : null);

    private static string KindName(WidgetCodec.Kind k) => k switch
    {
        WidgetCodec.Kind.Plain => "plain",
        WidgetCodec.Kind.Inflated => "inflated",
        _ => "error",
    };

    /// <summary>Given <c>vectors.json</c>, when each stored value is read under the store cap and the
    /// activity cap, then it is plain, inflated or an error as listed, with the listed text.</summary>
    [Fact]
    public void VectorsDecodeAsListed()
    {
        var limits = Json("vectors.json")["limits"]!;
        Assert.Equal(WidgetCodec.MaxStoredValueBytes, limits["maxStoredValueBytes"]!.GetValue<int>());
        Assert.Equal(ActivityMax, limits["maxInflatedBytes"]!.GetValue<int>());
        foreach (var c in Cases())
        {
            var name = c["name"]!.GetValue<string>();
            var stored = c["stored"]!.GetValue<string>();
            foreach (var (field, max) in new[] { ("store", WidgetCodec.MaxStoredValueBytes), ("activity", ActivityMax) })
            {
                var (kind, text) = WidgetCodec.Unpack(stored, max);
                Assert.True(c[field]!.GetValue<string>() == KindName(kind), $"{name} ({field}): {KindName(kind)}");
                if (kind != WidgetCodec.Kind.Broken) Assert.True(TextOf(c) == text, $"{name} ({field})");
            }
            if (c["store"]!.GetValue<string>() == "error")
            {
                Assert.Throws<WidgetCodec.BrokenValueException>(() => WidgetCodec.Text(stored));
                Assert.Null(WidgetCodec.Readable(stored));
            }
        }
    }

    /// <summary>Given every written plain of the vectors, when the provider packs it, then it reads
    /// back, an over-cap value is refused, and <c>by-dotnet.json</c> (Rust reads it) holds the
    /// envelopes: written when missing or with <c>UPDATE_SNAPSHOTS</c>, else compared.</summary>
    [Fact]
    public void WritesEnvelopesRustReads()
    {
        var out_ = new SortedDictionary<string, string>(StringComparer.Ordinal);
        foreach (var c in Cases())
        {
            var plain = c["plain"]?.GetValue<string>() ?? (c["repeat"] is not null ? TextOf(c) : null);
            if (plain is null) continue;
            var name = c["name"]!.GetValue<string>();
            if (c["store"]!.GetValue<string>() == "error")
            {
                Assert.Throws<ArgumentException>(() => WidgetCodec.Pack(plain));
                continue;
            }
            var stored = WidgetCodec.Pack(plain);
            Assert.StartsWith($"{{\"n\":{System.Text.Encoding.UTF8.GetByteCount(plain)},\"z\":\"", stored);
            Assert.Equal((WidgetCodec.Kind.Inflated, plain), WidgetCodec.Unpack(stored));
            out_[name] = stored;
        }
        var file = Path.Combine(Dir(), "by-dotnet.json");
        if (Environment.GetEnvironmentVariable("UPDATE_SNAPSHOTS") is not null || !File.Exists(file))
        {
            File.WriteAllText(file, JsonSerializer.Serialize(out_, new JsonSerializerOptions
            {
                WriteIndented = true,
                Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping,
            }) + "\n");
        }
        var written = JsonSerializer.Deserialize<Dictionary<string, string>>(File.ReadAllText(file))!;
        Assert.Equal(out_.OrderBy(kv => kv.Key, StringComparer.Ordinal), written.OrderBy(kv => kv.Key, StringComparer.Ordinal));
    }

    /// <summary>Given the three example configs as Rust stored them (<c>example-stored.json</c>), when
    /// the provider reads them, then each is the resolve fixture's config.</summary>
    [Fact]
    public void ExampleConfigsReadBack()
    {
        var stored = Json("example-stored.json");
        foreach (var name in new[] { "crypto", "analog-clock", "weather" })
        {
            var want = JsonNode.Parse(File.ReadAllText(Path.Combine(Dir(), "..", "resolve", $"example-{name}.json")))!["config"]!;
            var got = JsonNode.Parse(WidgetCodec.Text(stored[name]!.GetValue<string>()))!;
            Assert.True(JsonNode.DeepEquals(want, got), name);
        }
    }

    /// <summary>Given a 0.8.0 map (plain values, also with a BOM) and a rollout map (plain and
    /// envelopes side by side, one broken), when the provider's store loads it, then every value
    /// reads as <c>expected.json</c> lists and the broken one is unreadable, never its raw text.</summary>
    [Theory]
    [InlineData("legacy-0.8.0/widget_data.json", "legacy-0.8.0/expected.json")]
    [InlineData("legacy-0.8.0/widget_data.bom.json", "legacy-0.8.0/expected.json")]
    [InlineData("mixed/widget_data.json", "mixed/expected.json")]
    public void LegacyAndMixedMapsRead(string file, string expected)
    {
        var path = Path.Combine(_tmp.FullName, "widget_data.json");
        File.Copy(Path.Combine(Dir(), file), path, overwrite: true);
        using var store = new WidgetStore(path, Path.Combine(_tmp.FullName, "none.json"));
        foreach (var (key, w) in Json(expected).AsObject())
        {
            Assert.True(w!["text"]?.GetValue<string>() == store.Get(key), $"{file}: {key}");
        }
    }

    /// <summary>Given a 0.8.0 map, when the provider queues a tap, then the queue and the meta it
    /// rewrites are envelopes and the tap is appended to the old plain queue.</summary>
    [Fact]
    public void AWriteOverALegacyMapEnvelopes()
    {
        var path = Path.Combine(_tmp.FullName, "widget_data.json");
        File.Copy(Path.Combine(Dir(), "legacy-0.8.0/widget_data.json"), path, overwrite: true);
        using (var store = new WidgetStore(path, Path.Combine(_tmp.FullName, "none.json")))
        {
            store.EnqueueAction("tap", "b1", null);
        }
        var raw = JsonSerializer.Deserialize<Dictionary<string, string>>(File.ReadAllText(path))!;
        foreach (var key in new[] { WidgetStore.PendingActionsKey, WidgetStore.MetaNonceKey, "__meta_updated_at__" })
        {
            Assert.Equal(WidgetCodec.Kind.Inflated, WidgetCodec.Unpack(raw[key]).Kind);
        }
        Assert.Equal("18", WidgetCodec.Text(raw[WidgetStore.MetaNonceKey]));
        Assert.Equal(2, JsonNode.Parse(WidgetCodec.Text(raw[WidgetStore.PendingActionsKey]))!.AsArray().Count);
        // Values the provider did not write stay as they were.
        Assert.Equal(WidgetCodec.Kind.Plain, WidgetCodec.Unpack(raw["config:weather"]).Kind);
    }
}
