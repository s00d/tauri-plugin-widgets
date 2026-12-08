using System.Runtime.CompilerServices;

namespace TauriWidgets.WidgetProvider.Tests;

/// <summary>
/// The provider reads user environment variables (<c>TAURI_WIDGET_LOGICAL_ID</c>, the store path)
/// that the setup docs tell a developer to <c>setx</c>. The tests assume none is set: on a machine
/// with <c>TAURI_WIDGET_LOGICAL_ID=example</c> four InstanceTests failed. Cleared for this test
/// process before any test runs.
/// </summary>
internal static class TestEnvironment
{
    [ModuleInitializer]
    internal static void Clear()
    {
        foreach (var key in new[] { "TAURI_WIDGET_LOGICAL_ID", "TAURI_WIDGETS_DATA", "WIDGET_DATA_DIR" })
        {
            Environment.SetEnvironmentVariable(key, null);
        }
    }
}
