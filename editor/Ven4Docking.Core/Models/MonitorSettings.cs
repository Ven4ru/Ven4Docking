using System.Text.Json;
using System.Text.Json.Serialization;

namespace Ven4Docking.Core.Models;

/// <summary>
/// <c>config.monitor</c> (spec 1.4 §13): <c>{"blocked":["&lt;phone id&gt;"],"debugOverlay":false}</c>. Absent → every paired
/// phone may become a monitor and the debug line is off. Unknown fields are kept.
/// </summary>
public sealed class MonitorSettings
{
    public List<string> Blocked { get; set; } = new();

    /// <summary>The debug line on the phone's monitor screen (fps, Mbit/s, decode time, touch-to-frame delay).</summary>
    public bool DebugOverlay { get; set; }

    [JsonExtensionData]
    public Dictionary<string, JsonElement>? Extra { get; set; }

    public bool IsBlocked(string phoneId) => Blocked.Contains(phoneId, StringComparer.Ordinal);

    /// <summary>The section carries nothing but defaults: it is dropped, so «no section» stays «everything allowed».</summary>
    [JsonIgnore]
    public bool IsDefault => Blocked.Count == 0 && !DebugOverlay && (Extra is null || Extra.Count == 0);

    /// <summary>USB monitor allowed for a phone (by default) or forbidden (<c>monitor.blocked</c>).</summary>
    public static bool IsAllowed(DockConfig config, string phoneId) => config.Monitor?.IsBlocked(phoneId) != true;

    /// <summary>
    /// Allows or forbids the USB monitor for a phone. Forbidding creates <c>config.monitor</c>; allowing the last
    /// forbidden phone removes a section left with defaults only. Other phones and unknown fields stay as they were.
    /// </summary>
    public static void SetAllowed(DockConfig config, string phoneId, bool allowed)
    {
        if (string.IsNullOrEmpty(phoneId)) return;
        if (!allowed)
        {
            var m = config.Monitor ??= new MonitorSettings();
            if (!m.IsBlocked(phoneId)) m.Blocked.Add(phoneId);
            return;
        }
        if (config.Monitor is not { } mon) return;
        mon.Blocked.RemoveAll(p => p == phoneId);
        if (mon.IsDefault) config.Monitor = null;
    }

    public static void SetDebugOverlay(DockConfig config, bool on)
    {
        if (on)
        {
            (config.Monitor ??= new MonitorSettings()).DebugOverlay = true;
            return;
        }
        if (config.Monitor is not { } mon) return;
        mon.DebugOverlay = false;
        if (mon.IsDefault) config.Monitor = null;
    }
}
