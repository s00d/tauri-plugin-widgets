using System.IO.Compression;
using System.Text;
using System.Text.Json;

namespace TauriWidgets.WidgetProvider;

/// <summary>
/// The one stored-value format (ADR 0015; Rust <c>codec</c>, Swift <c>TauriCodec</c>, Kotlin
/// <c>WidgetCodec</c>): every value in <c>widget_data.json</c> is written as
/// <c>{"n":&lt;UTF-8 byte length&gt;,"z":"&lt;standard base64 of raw deflate&gt;"}</c>. A value that
/// is not envelope-shaped is plain (0.8.0 maps) and reads as is; an envelope-shaped value that
/// does not decode is broken. Held to <c>tests/fixtures/codec/vectors.json</c>.
/// </summary>
public static class WidgetCodec
{
    /// <summary>The largest decoded value (generated <c>MAX_STORED_VALUE_BYTES</c>).</summary>
    public const int MaxStoredValueBytes = 4 * 1024 * 1024;

    public enum Kind { Plain, Inflated, Broken }

    public sealed class BrokenValueException(string why) : Exception(why);

    private static readonly UTF8Encoding Strict = new(encoderShouldEmitUTF8Identifier: false, throwOnInvalidBytes: true);

    /// <summary>The envelope of <paramref name="text"/>; throws when it is over <paramref name="max"/> bytes.</summary>
    public static string Pack(string text, int max = MaxStoredValueBytes)
    {
        var n = Strict.GetByteCount(text);
        if (n > max) throw new ArgumentException($"value is {n} bytes; the limit is {max}");
        return Envelope(text);
    }

    /// <summary>The envelope of <paramref name="text"/>, unchecked.</summary>
    public static string Envelope(string text)
    {
        var src = Strict.GetBytes(text);
        // An empty stream is one empty final block (what zlib writes); DeflateStream may write nothing.
        if (src.Length == 0) return "{\"n\":0,\"z\":\"AwA=\"}";
        using var out_ = new MemoryStream();
        using (var d = new DeflateStream(out_, CompressionLevel.SmallestSize, leaveOpen: true))
        {
            d.Write(src);
        }
        return $"{{\"n\":{src.Length},\"z\":\"{Convert.ToBase64String(out_.ToArray())}\"}}";
    }

    /// <summary>Reads a stored value: plain when it is not an object with exactly the keys
    /// <c>n</c> and <c>z</c>, else the envelope decoded with <c>n</c> at most <paramref name="max"/>.</summary>
    public static (Kind Kind, string? Text) Unpack(string stored, int max = MaxStoredValueBytes)
    {
        if (!stored.TrimStart(' ', '\t', '\n', '\r').StartsWith('{')) return (Kind.Plain, stored);
        JsonDocument doc;
        try { doc = JsonDocument.Parse(stored); }
        catch (JsonException) { return (Kind.Plain, stored); }
        using (doc)
        {
            var root = doc.RootElement;
            if (root.ValueKind != JsonValueKind.Object) return (Kind.Plain, stored);
            var props = root.EnumerateObject().Select(p => p.Name).ToArray();
            if (props.Length != 2 || !props.Contains("n") || !props.Contains("z")) return (Kind.Plain, stored);
            var nv = root.GetProperty("n");
            var zv = root.GetProperty("z");
            if (nv.ValueKind != JsonValueKind.Number || !nv.TryGetInt64(out var n) || zv.ValueKind != JsonValueKind.String)
                return (Kind.Broken, null);
            if (n < 0 || n > max) return (Kind.Broken, null);
            byte[] deflated;
            try { deflated = Convert.FromBase64String(zv.GetString()!); }
            catch (FormatException) { return (Kind.Broken, null); }
            // One byte over n: an output that fills it is longer than n.
            var buf = new byte[n + 1];
            var len = 0;
            try
            {
                using var inflate = new DeflateStream(new MemoryStream(deflated), CompressionMode.Decompress);
                int got;
                while (len < buf.Length && (got = inflate.Read(buf, len, buf.Length - len)) > 0) len += got;
            }
            catch (InvalidDataException) { return (Kind.Broken, null); }
            if (len != n) return (Kind.Broken, null);
            try { return (Kind.Inflated, Strict.GetString(buf, 0, len)); }
            catch (DecoderFallbackException) { return (Kind.Broken, null); }
        }
    }

    /// <summary>The text of a stored value; throws <see cref="BrokenValueException"/> for a broken envelope.</summary>
    public static string Text(string stored, int max = MaxStoredValueBytes)
    {
        var (kind, text) = Unpack(stored, max);
        return kind == Kind.Broken ? throw new BrokenValueException("stored value is a broken envelope") : text!;
    }

    /// <summary>A renderer's read: null for a missing or broken value (drawn like a value that does not parse).</summary>
    public static string? Readable(string? stored)
    {
        if (stored is null) return null;
        var (kind, text) = Unpack(stored);
        return kind == Kind.Broken ? null : text;
    }
}
