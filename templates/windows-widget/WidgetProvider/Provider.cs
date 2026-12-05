using System.Runtime.InteropServices;
#if !WIDGET_SMOKE
using Microsoft.Windows.Widgets.Providers;
#endif

namespace TauriWidgets.WidgetProvider;

/// <summary>
/// Thin IWidgetProvider shim: reads Adaptive Card template/data from WidgetStore
/// (written by the Tauri Rust host) and pushes updates to Widgets Board.
/// The host card holds one body per size (<c>$when</c> on <c>$host.widgetSize</c>), so every
/// advertised size renders from the same template. Timers and time ranges are text the host
/// rebuilds once a minute while the app runs (Adaptive Cards have no clock); the provider only
/// pushes what the store holds.
/// </summary>
[ComVisible(true)]
[Guid("{{WIDGET_PROVIDER_CLSID}}")]
[ClassInterface(ClassInterfaceType.None)]
public sealed class WidgetProvider
#if !WIDGET_SMOKE
    : IWidgetProvider, IWidgetProvider2, IWidgetProviderAnalytics, IWidgetProviderErrors
#endif
{
    /// <summary>Per-instance CustomState and the customize flow.</summary>
    private static readonly InstanceStates States = new();
#if !WIDGET_SMOKE
    private static int _recovered;
#endif

    private static readonly WidgetStore Store = new();
    private static readonly BoardInstances Board = new();

    static WidgetProvider()
    {
        Store.Changed += () =>
        {
            foreach (var id in Board.Active)
            {
                try
                {
                    // Any store write lands here (the host writes data several times a
                    // second for a live widget): re-send only a card that changed.
                    Push(id, onlyIfChanged: true);
                }
                catch
                {
                    // host may have removed the widget mid-update
                }
            }
        };
    }

#if !WIDGET_SMOKE
    public WidgetProvider()
    {
        // Provider (re)started while widgets are pinned: pick them up with their CustomState.
        if (Interlocked.Exchange(ref _recovered, 1) != 0) return;
        try
        {
            foreach (var info in WidgetManager.GetDefault().GetWidgetInfos() ?? Array.Empty<WidgetInfo>())
            {
                var id = info.WidgetContext.Id;
                States.Recover(id, info.CustomState);
                Store.TrackWidget(id);
                Board.Pin(id);
                Push(id);
            }
        }
        catch
        {
            // Board not ready / no widgets: CreateWidget / Activate will add them.
        }
    }

    public void CreateWidget(WidgetContext widgetContext)
    {
        var id = widgetContext.Id;
        Store.TrackWidget(id);
        Board.Pin(id);
        Push(id);
    }

    public void DeleteWidget(string widgetId, string customState)
    {
        States.Remove(widgetId);
        Store.UntrackWidget(widgetId);
        // A deactivated (hidden) widget is still pinned: exit only when none is left.
        if (Board.Unpin(widgetId))
        {
            Program.ExitEvent.Set();
        }
    }

    public void OnActionInvoked(WidgetActionInvokedArgs actionInvokedArgs)
    {
        var verb = actionInvokedArgs.Verb ?? "action";
        var widgetId = actionInvokedArgs.WidgetContext.Id;
        if (States.HandleVerb(widgetId, verb))
        {
            Push(widgetId);
            return;
        }
        System.Text.Json.JsonElement? data = null;
        try
        {
            var raw = actionInvokedArgs.Data;
            if (!string.IsNullOrWhiteSpace(raw))
            {
                using var doc = System.Text.Json.JsonDocument.Parse(raw);
                data = doc.RootElement.Clone();
            }
        }
        catch
        {
            // ignore malformed action data
        }
        Store.EnqueueAction(verb, widgetId, data);
        Push(widgetId);
    }

    public void OnWidgetContextChanged(WidgetContextChangedArgs contextChangedArgs)
    {
        Push(contextChangedArgs.WidgetContext.Id);
    }

    public void Activate(WidgetContext widgetContext)
    {
        Board.Activate(widgetContext.Id);
        Store.TrackWidget(widgetContext.Id);
        Push(widgetContext.Id);
    }

    public void Deactivate(string widgetId)
    {
        Board.Deactivate(widgetId);
    }

    /// <summary>IWidgetProvider2: "Customize widget" in the board menu. Shows a card whose
    /// "Open app" button reaches the host as action <c>customize</c>; "Done" restores the card.</summary>
    public void OnCustomizationRequested(WidgetCustomizationRequestedArgs customizationRequestedArgs)
    {
        var id = customizationRequestedArgs.WidgetContext.Id;
        States.Customize(id);
        Push(id);
    }

    /// <summary>IWidgetProviderAnalytics (Windows 11 build 26900+).</summary>
    public void OnAnalyticsInfoReported(WidgetAnalyticsInfoReportedArgs args) =>
        Store.Log("analytics", args.WidgetContext?.Id ?? "", args.AnalyticsJson);

    /// <summary>IWidgetProviderErrors (Windows 11 build 26900+): e.g. a card the board failed to render.</summary>
    public void OnErrorInfoReported(WidgetErrorInfoReportedArgs args) =>
        Store.Log("error", args.WidgetContext?.Id ?? "", args.ErrorJson);
#else
    // WIDGET_SMOKE: compile-check path without WinAppSDK / VS Appx tools.
    public void CreateWidget(string widgetId)
    {
        Store.TrackWidget(widgetId);
        Board.Pin(widgetId);
        Push(widgetId);
    }

    public void DeleteWidget(string widgetId)
    {
        Store.UntrackWidget(widgetId);
        if (Board.Unpin(widgetId))
        {
            Program.ExitEvent.Set();
        }
    }
#endif

    /// <summary>Last card sent per board instance (template, data, state).</summary>
    private static readonly Dictionary<string, (string, string, string)> Sent = new();

    private static void Push(string widgetId, bool onlyIfChanged = false)
    {
        // Own card of this board instance first, then the logical widget's (see Store.GetInstanceCard).
        var (template, data, state) = States.Card(Store, widgetId);
        lock (Sent)
        {
            var card = (template, data, state);
            if (onlyIfChanged && Sent.TryGetValue(widgetId, out var last) && last == card) return;
            Sent[widgetId] = card;
        }

#if !WIDGET_SMOKE
        WidgetUpdateRequestOptions options = new(widgetId)
        {
            Template = template,
            Data = data,
            CustomState = state,
        };
        WidgetManager.GetDefault().UpdateWidget(options);
#else
        _ = (template, data, state);
#endif
    }
}
