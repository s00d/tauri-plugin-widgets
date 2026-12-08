using System.Text.Json;
using TauriWidgets.WidgetProvider;
using Xunit;

namespace TauriWidgets.WidgetProvider.Tests;

/// <summary>
/// The Board with the app closed: the provider hands a <c>set</c> tap and a due redraw to the
/// app exe's helper mode (<c>--tauri-widgets-board</c>, Rust <c>board::tap</c> / <c>board::card</c>),
/// found in the store's <c>board_host</c>. The helper run is faked here: what it is asked is the boundary.
/// </summary>
public sealed class BoardHelperTests : IDisposable
{
    private readonly DirectoryInfo _dir = Directory.CreateTempSubdirectory("tpw-helper-");
    private string MapPath => Path.Combine(_dir.FullName, "widget_data.json");
    private readonly List<(string Exe, JsonElement Request)> _runs = new();
    private bool _ok = true;

    public void Dispose() => _dir.Delete(recursive: true);

    private BoardHelper Helper() => new((exe, json) =>
    {
        _runs.Add((exe, JsonDocument.Parse(json).RootElement.Clone()));
        return _ok;
    });

    private WidgetStore Store(Dictionary<string, string> map)
    {
        File.WriteAllText(MapPath, JsonSerializer.Serialize(map));
        return new WidgetStore(MapPath, Path.Combine(_dir.FullName, "none.json"));
    }

    private static JsonElement Data(string json) => JsonDocument.Parse(json).RootElement.Clone();

    private Dictionary<string, string> Placed(string exe) => new()
    {
        [WidgetStore.TemplateKey("default")] = "{}",
        [WidgetStore.BoardHostKey] = JsonSerializer.Serialize(new { exe, images = (string?)null }),
    };

    /// <summary>
    /// Given a placed Board widget whose app exe is known,
    /// when the user taps a link with <c>set</c> on the Board,
    /// then the provider asks the helper to apply that tap to the card's key, with the Board
    /// instance, the verb, the payload and the <c>set</c> as drawn,
    /// and the tap is not queued for the app by the provider (the helper queues it).
    /// </summary>
    [Fact]
    public void ASetTapGoesToTheHelperWithTheDrawnSet()
    {
        var exe = Path.Combine(_dir.FullName, "app.exe");
        File.WriteAllText(exe, "");
        using var store = Store(Placed(exe));

        var data = Data("""{"payload":"true","tap":{"set":{"n":"$inc","m":"{{state.n}}"}}}""");
        Assert.True(Helper().Tap(store, "B1", "$set", data));

        var (ranExe, req) = Assert.Single(_runs);
        Assert.Equal(exe, ranExe);
        Assert.Equal("tap", req.GetProperty("op").GetString());
        Assert.Equal("default", req.GetProperty("key").GetString());
        Assert.Equal("B1", req.GetProperty("instance").GetString());
        Assert.Equal("$set", req.GetProperty("verb").GetString());
        Assert.Equal("true", req.GetProperty("payload").GetString());
        Assert.Equal("{{state.n}}", req.GetProperty("set").GetProperty("m").GetString());
        Assert.Null(store.Get(WidgetStore.PendingActionsKey));
    }

    /// <summary>
    /// Given a tap without <c>set</c>, or no known app exe, or a helper that fails,
    /// when the user taps on the Board,
    /// then the helper is not used (or reports failure) and the provider queues the tap itself.
    /// </summary>
    [Fact]
    public void WithoutSetOrHelperTheTapIsNotTakenByTheHelper()
    {
        var exe = Path.Combine(_dir.FullName, "app.exe");
        File.WriteAllText(exe, "");
        using (var store = Store(Placed(exe)))
        {
            Assert.False(Helper().Tap(store, "B1", "refresh", Data("""{"payload":"x"}""")));
            Assert.False(Helper().Tap(store, "B1", "refresh", null));
            Assert.Empty(_runs);
            _ok = false;
            Assert.False(Helper().Tap(store, "B1", "$set", Data("""{"tap":{"set":{"n":1}}}""")));
        }
        using (var store = Store(Placed(Path.Combine(_dir.FullName, "missing.exe"))))
        {
            _runs.Clear();
            Assert.False(Helper().Tap(store, "B1", "$set", Data("""{"tap":{"set":{"n":1}}}""")));
            Assert.Empty(_runs);
        }
    }

    /// <summary>
    /// Given a Board card whose next timeline entry (or timer tick) starts at <c>ac:next:</c>,
    /// when the provider plans that instance's next redraw,
    /// then it is due at that time (at once when it already passed), none without <c>ac:next:</c>,
    /// and a due redraw asks the helper to draw the card's key.
    /// </summary>
    [Fact]
    public void TheNextEntryIsDrawnByTheHelperWhenDue()
    {
        var exe = Path.Combine(_dir.FullName, "app.exe");
        File.WriteAllText(exe, "");
        var map = Placed(exe);
        map[WidgetStore.NextKey("default")] = "1000";
        using (var store = Store(map))
        {
            Assert.Equal(400, BoardHelper.DueIn(store, "B1", nowMs: 600));
            Assert.Equal(0, BoardHelper.DueIn(store, "B1", nowMs: 1500));
            Assert.True(Helper().Render(store, "B1"));
            var (_, req) = Assert.Single(_runs);
            Assert.Equal("render", req.GetProperty("op").GetString());
            Assert.Equal("default", req.GetProperty("key").GetString());
        }
        using (var store = Store(Placed(exe)))
        {
            Assert.Null(BoardHelper.DueIn(store, "B1", nowMs: 600));
        }
    }

    /// <summary>
    /// Given a planned redraw of a card due at <c>ac:next:</c> = 1000,
    /// when its timer fires a few ms early (or the app drew the card meanwhile),
    /// then nothing is drawn and the provider is told to wait again, instead of dropping the plan;
    /// when it fires on time, the helper draws it and nothing is planned (its store write plans the next).
    /// </summary>
    [Fact]
    public void ARedrawThatFiresEarlyIsPlannedAgain()
    {
        var exe = Path.Combine(_dir.FullName, "app.exe");
        File.WriteAllText(exe, "");
        var map = Placed(exe);
        map[WidgetStore.NextKey("default")] = "1000";
        using var store = Store(map);
        var helper = Helper();

        Assert.Equal(4, helper.Redraw(store, "B1", nowMs: 996));
        Assert.Empty(_runs);
        Assert.Null(helper.Redraw(store, "B1", nowMs: 1000));
        Assert.Equal("render", Assert.Single(_runs).Request.GetProperty("op").GetString());
    }
}
