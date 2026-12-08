using System.Text.Json;
using TauriWidgets.WidgetProvider;
using Xunit;

namespace TauriWidgets.WidgetProvider.Tests;

/// <summary>
/// What the provider pushes for one board instance (<see cref="InstanceStates.Card"/>): the card
/// the host wrote for it (<see cref="WidgetStore.GetInstanceCard"/>), or the customize card while
/// its CustomState says so. Logical widget id is the default, <c>"default"</c>.
/// </summary>
public sealed class InstanceTests : IDisposable
{
    private readonly DirectoryInfo _dir = Directory.CreateTempSubdirectory("tpw-instance-");
    private string MapPath => Path.Combine(_dir.FullName, "widget_data.json");

    public void Dispose() => _dir.Delete(recursive: true);

    private WidgetStore StoreWith(Dictionary<string, string> map)
    {
        File.WriteAllText(MapPath, JsonSerializer.Serialize(map));
        return new WidgetStore(MapPath);
    }

    private static string Card(string text) =>
        $$"""{"type":"AdaptiveCard","version":"1.5","body":[{"type":"TextBlock","text":"{{text}}"}]}""";

    /// <summary>
    /// Given the host wrote a card for the logical widget, one for instance b1 (<c>default#b1</c>)
    /// and one under the raw board id b2,
    /// when the provider builds each instance's card,
    /// then b1 and b2 get their own card and data, any other instance the logical one;
    /// and with no card at all an instance waits for the host with empty data.
    /// </summary>
    [Fact]
    public void EachInstanceGetsItsOwnCardElseTheLogicalOne()
    {
        using var store = StoreWith(new()
        {
            [WidgetStore.TemplateKey("default")] = Card("logical"),
            [WidgetStore.DataKey("default")] = """{"v":"logical"}""",
            [WidgetStore.TemplateKey("default#b1")] = Card("b1"),
            [WidgetStore.DataKey("default#b1")] = """{"v":"b1"}""",
            [WidgetStore.TemplateKey("b2")] = Card("b2"),
        });
        var states = new InstanceStates();

        Assert.Equal((Card("b1"), """{"v":"b1"}""", ""), states.Card(store, "b1"));
        Assert.Equal((Card("b2"), "{}", ""), states.Card(store, "b2"));
        Assert.Equal((Card("logical"), """{"v":"logical"}""", ""), states.Card(store, "b3"));

        File.Delete(MapPath);
        using var empty = new WidgetStore(MapPath);
        var (template, data, _) = states.Card(empty, "b1");
        Assert.Contains("Waiting for host", template);
        Assert.Equal("{}", data);
    }

    /// <summary>
    /// Given a fresh install: no store file, and a bundled <c>initial-cards.json</c> with a card for
    /// the logical widget,
    /// when the provider builds an instance's card, then it is the bundled one with empty data;
    /// once the host writes its card, the host's wins; a broken or missing bundle file waits for the host.
    /// </summary>
    [Fact]
    public void BundledCardUntilTheHostWritesOne()
    {
        var bundle = Path.Combine(_dir.FullName, WidgetStore.BundledCardsFile);
        File.WriteAllText(bundle, """{"cards":{"default":""" + Card("bundled") + "}}");
        var states = new InstanceStates();

        using (var fresh = new WidgetStore(MapPath, bundle))
        {
            Assert.Equal((Card("bundled"), "{}", ""), states.Card(fresh, "b1"));
        }

        File.WriteAllText(MapPath, JsonSerializer.Serialize(new Dictionary<string, string>
        {
            [WidgetStore.TemplateKey("default")] = Card("host"),
        }));
        using (var written = new WidgetStore(MapPath, bundle))
        {
            Assert.Equal((Card("host"), "{}", ""), states.Card(written, "b1"));
        }

        File.Delete(MapPath);
        File.WriteAllText(bundle, "{not json");
        using (var broken = new WidgetStore(MapPath, bundle))
        {
            Assert.Contains("Waiting for host", states.Card(broken, "b1").Template);
        }
        using (var none = new WidgetStore(MapPath, Path.Combine(_dir.FullName, "missing.json")))
        {
            Assert.Contains("Waiting for host", states.Card(none, "b1").Template);
        }
    }

    /// <summary>
    /// Given two instances showing their cards,
    /// when the board asks to customize b1, then b1 shows the customize card (state "customizing")
    /// and b2 its own card;
    /// when b1 sends a host action, then it stays in the customize card (the action is the host's);
    /// when b1 presses "Done", then the flow takes the verb and b1 shows its own card again.
    /// </summary>
    [Fact]
    public void CustomizeShowsTheCustomizeCardUntilDone()
    {
        using var store = StoreWith(new()
        {
            [WidgetStore.TemplateKey("default#b1")] = Card("b1"),
            [WidgetStore.TemplateKey("default#b2")] = Card("b2"),
        });
        var states = new InstanceStates();

        states.Customize("b1");
        Assert.Equal((InstanceStates.CustomizeCard, "{}", InstanceStates.Customizing), states.Card(store, "b1"));
        Assert.Equal((Card("b2"), "{}", ""), states.Card(store, "b2"));

        Assert.False(states.HandleVerb("b1", "customize"));
        Assert.Equal(InstanceStates.Customizing, states.Card(store, "b1").CustomState);

        Assert.True(states.HandleVerb("b1", InstanceStates.ExitVerb));
        Assert.Equal((Card("b1"), "{}", ""), states.Card(store, "b1"));
    }

    /// <summary>
    /// Given the customize card,
    /// then it is an AC 1.5 card whose buttons send <c>customize</c> (to the host) and the flow's exit verb.
    /// </summary>
    [Fact]
    public void CustomizeCardButtonsMatchTheFlow()
    {
        using var doc = JsonDocument.Parse(InstanceStates.CustomizeCard);
        Assert.Equal("1.5", doc.RootElement.GetProperty("version").GetString());
        var verbs = doc.RootElement.GetProperty("actions").EnumerateArray().Select(a => a.GetProperty("verb").GetString());
        Assert.Equal(new[] { "customize", InstanceStates.ExitVerb }, verbs);
    }

    /// <summary>
    /// Given the provider restarted while b1 was customizing and b2 had no CustomState,
    /// when it recovers them from the board's widget infos,
    /// then b1 still shows the customize card and b2 its own card, each sending its CustomState back;
    /// and when b1 is deleted, then a new b1 starts with an empty CustomState.
    /// </summary>
    [Fact]
    public void CustomStateRoundTripsThroughRecover()
    {
        using var store = StoreWith(new()
        {
            [WidgetStore.TemplateKey("default#b1")] = Card("b1"),
            [WidgetStore.TemplateKey("default#b2")] = Card("b2"),
        });
        var states = new InstanceStates();

        states.Recover("b1", InstanceStates.Customizing);
        states.Recover("b2", null);
        Assert.Equal((InstanceStates.CustomizeCard, "{}", InstanceStates.Customizing), states.Card(store, "b1"));
        Assert.Equal((Card("b2"), "{}", ""), states.Card(store, "b2"));

        states.Remove("b1");
        Assert.Equal((Card("b1"), "{}", ""), states.Card(store, "b1"));
    }

    /// <summary>
    /// Given the host wrote the logical card under group <c>g.app</c> and b1's own card under <c>g.b1</c>,
    /// when the user taps a button on b1, on b2, and on b3 of a fresh store,
    /// then each queued tap names the logical widget (not the board GUID), the board instance,
    /// and the group its card was written under (<c>default</c> without a card).
    /// </summary>
    [Fact]
    public void BoardTapNamesTheLogicalWidgetItsInstanceAndGroup()
    {
        using var store = StoreWith(new()
        {
            [WidgetStore.TemplateKey("default")] = Card("logical"),
            [WidgetStore.GroupKey("default")] = "g.app",
            [WidgetStore.TemplateKey("default#b1")] = Card("b1"),
            [WidgetStore.GroupKey("default#b1")] = "g.b1",
        });
        store.EnqueueAction("tap", "b1", null);
        store.EnqueueAction("tap", "b2", null);

        string Queue(WidgetStore s) => s.Get(WidgetStore.PendingActionsKey)!;
        var taps = JsonSerializer.Deserialize<JsonElement[]>(Queue(store))!
            .Select(e => (e.GetProperty("widgetId").GetString(), e.GetProperty("instance").GetString(), e.GetProperty("group").GetString()));
        Assert.Equal(new (string?, string?, string?)[] { ("default", "b1", "g.b1"), ("default", "b2", "g.app") }, taps);

        File.Delete(MapPath);
        using var fresh = new WidgetStore(MapPath);
        fresh.EnqueueAction("tap", "b3", null);
        var tap = JsonSerializer.Deserialize<JsonElement[]>(Queue(fresh))!.Single();
        Assert.Equal(("default", "b3", "default"),
            (tap.GetProperty("widgetId").GetString(), tap.GetProperty("instance").GetString(), tap.GetProperty("group").GetString()));
    }

    /// <summary>
    /// Given widgets a and b placed on the board,
    /// when the board hides a (Deactivate), b is deleted, a is shown again, and a is deleted,
    /// then updates go to the active ones only, deleting b does not end the provider while a is
    /// still pinned, and deleting the last pinned one does; an instance the board activates
    /// without a create (provider restarted) counts as pinned.
    /// </summary>
    [Fact]
    public void ProviderLivesWhileAnyInstanceIsPinned()
    {
        var board = new BoardInstances();
        board.Pin("a");
        board.Pin("b");
        Assert.Equal(new[] { "a", "b" }, board.Active.Order());

        board.Deactivate("a");
        Assert.Equal(new[] { "b" }, board.Active);

        Assert.False(board.Unpin("b"));
        Assert.Empty(board.Active);

        board.Activate("a");
        Assert.Equal(new[] { "a" }, board.Active);
        Assert.True(board.Unpin("a"));

        board.Deactivate("c");
        Assert.Empty(board.Active);
        board.Activate("c");
        Assert.True(board.Unpin("c"));
    }
}
