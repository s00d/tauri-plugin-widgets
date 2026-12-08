using System.Diagnostics;
using System.Text.Json;

namespace TauriWidgets.WidgetProvider;

/// <summary>
/// The Board with the app closed. A <c>set</c> tap and a due redraw (next timeline entry,
/// timer tick) need the plugin's Rust core, so the provider starts the app exe in its helper
/// mode (<c>--tauri-widgets-board</c>, path from the store's <c>board_host</c>) with one
/// request on stdin: <c>board::tap</c> / <c>board::card</c> run under the store lock and exit
/// before any Tauri code. The provider pushes the new card when the store file changes.
/// Plain .NET: tests pass a fake <c>run</c>.
/// </summary>
public sealed class BoardHelper
{
    /// <summary>Verb of a tap with <c>set</c> and no action (Rust <c>board::SET_VERB</c>): nothing for the app.</summary>
    public const string SetVerb = "$set";
    public const string Arg = "--tauri-widgets-board";

    /// <summary>Longest a helper run may take; the provider then goes on without it.</summary>
    private const int TimeoutMs = 15_000;

    private readonly Func<string, string, bool> _run;
    private readonly object _one = new();

    /// <param name="run">(exe, request JSON) → whether the helper did it; default starts the process.</param>
    public BoardHelper(Func<string, string, bool>? run = null) => _run = run ?? RunProcess;

    /// <summary>
    /// A Board tap whose <c>data.tap.set</c> is present: the helper writes the state, queues
    /// <c>$state</c> and the action for the app and redraws the card. False when the tap has no
    /// <c>set</c>, no app exe is known or the helper failed: the caller queues the tap itself.
    /// </summary>
    public bool Tap(WidgetStore store, string boardId, string verb, JsonElement? data)
    {
        if (data is not { ValueKind: JsonValueKind.Object } d
            || !d.TryGetProperty("tap", out var tap)
            || !tap.TryGetProperty("set", out var set)
            || set.ValueKind != JsonValueKind.Object)
        {
            return false;
        }
        return Run(store, new Dictionary<string, object?>
        {
            ["op"] = "tap",
            ["key"] = store.CardKey(boardId),
            ["instance"] = boardId,
            ["verb"] = verb,
            ["payload"] = d.TryGetProperty("payload", out var p) ? p : null,
            ["set"] = set,
        });
    }

    /// <summary>Draw the card of <paramref name="boardId"/> as of now (its <c>ac:next:</c> came).</summary>
    public bool Render(WidgetStore store, string boardId) =>
        Run(store, new Dictionary<string, object?> { ["op"] = "render", ["key"] = store.CardKey(boardId) });

    /// <summary>
    /// A planned redraw fired: draw the card when its <c>ac:next:</c> came (the store write
    /// that follows plans the next one) and return null; else (a timer that fired a few ms
    /// early, a host that drew it meanwhile) return the milliseconds to wait again.
    /// </summary>
    public long? Redraw(WidgetStore store, string boardId, long nowMs)
    {
        var due = DueIn(store, boardId, nowMs);
        if (due is > 0) return due;
        if (due == 0) Render(store, boardId);
        return null;
    }

    /// <summary>
    /// Milliseconds until the card of <paramref name="boardId"/> must be drawn again
    /// (<c>ac:next:</c>, 0 when passed); null when nothing changes by itself.
    /// </summary>
    public static long? DueIn(WidgetStore store, string boardId, long nowMs)
    {
        var raw = store.Get(WidgetStore.NextKey(store.CardKey(boardId)));
        return long.TryParse(raw, out var at) ? Math.Max(0, at - nowMs) : null;
    }

    private bool Run(WidgetStore store, Dictionary<string, object?> request)
    {
        var exe = store.HelperExe();
        if (exe is null || !File.Exists(exe)) return false;
        // One helper at a time: each takes the store lock anyway.
        lock (_one)
        {
            try
            {
                var ok = _run(exe, JsonSerializer.Serialize(request));
                if (!ok) store.Log("helper", "", $"{request["op"]} {request["key"]} failed");
                return ok;
            }
            catch (Exception e) when (e is IOException or System.ComponentModel.Win32Exception or InvalidOperationException)
            {
                store.Log("helper", "", e.Message);
                return false;
            }
        }
    }

    private static bool RunProcess(string exe, string request)
    {
        using var p = Process.Start(new ProcessStartInfo(exe, Arg)
        {
            RedirectStandardInput = true,
            UseShellExecute = false,
            CreateNoWindow = true,
            WorkingDirectory = Path.GetDirectoryName(exe)!,
        })!;
        p.StandardInput.Write(request);
        p.StandardInput.Close();
        if (!p.WaitForExit(TimeoutMs))
        {
            p.Kill();
            return false;
        }
        return p.ExitCode == 0;
    }
}
