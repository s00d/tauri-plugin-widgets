using System.Collections.Concurrent;

namespace TauriWidgets.WidgetProvider;

/// <summary>
/// Owner of each board instance's <c>CustomState</c> (sent back with every update, recovered on
/// provider start) and of the customize flow: "Customize widget" shows <see cref="CustomizeCard"/>
/// until its "Done" button (verb <see cref="ExitVerb"/>). Plain .NET, no WinAppSDK: the provider
/// calls it from the board callbacks, tests call it directly.
/// </summary>
public sealed class InstanceStates
{
    /// <summary>CustomState while the customize card is shown.</summary>
    public const string Customizing = "customizing";
    public const string ExitVerb = "exitCustomization";

    public const string CustomizeCard = """
        {"type":"AdaptiveCard","version":"1.5","body":[
          {"type":"TextBlock","text":"Customize this widget in the app.","wrap":true}],
         "actions":[
          {"type":"Action.Execute","title":"Open app","verb":"customize"},
          {"type":"Action.Execute","title":"Done","verb":"exitCustomization"}]}
        """;

    private readonly ConcurrentDictionary<string, string> _states = new(StringComparer.Ordinal);

    /// <summary>A pinned instance found on provider start, with the CustomState the board kept.</summary>
    public void Recover(string widgetId, string? customState) => _states[widgetId] = customState ?? "";

    /// <summary>The board's "Customize widget" menu.</summary>
    public void Customize(string widgetId) => _states[widgetId] = Customizing;

    /// <summary>True when <paramref name="verb"/> belongs to the customize flow (handled here, not a host action).</summary>
    public bool HandleVerb(string widgetId, string verb)
    {
        if (verb != ExitVerb) return false;
        _states[widgetId] = "";
        return true;
    }

    public void Remove(string widgetId) => _states.TryRemove(widgetId, out _);

    /// <summary>What to push for one instance: the customize card while customizing, else its card from the store.</summary>
    public (string Template, string Data, string CustomState) Card(WidgetStore store, string widgetId)
    {
        var state = _states.GetOrAdd(widgetId, "");
        var (template, data) = state == Customizing ? (CustomizeCard, "{}") : store.GetInstanceCard(widgetId);
        return (template, data, state);
    }
}
