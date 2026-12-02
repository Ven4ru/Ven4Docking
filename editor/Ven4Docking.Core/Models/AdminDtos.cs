using System.Text.Json;
using System.Text.Json.Serialization;

namespace Ven4Docking.Core.Models;

/// <summary>GET /admin/phones item.</summary>
public sealed class PhoneInfo
{
    public string Id { get; set; } = "";
    public string? Name { get; set; }
    public string? Model { get; set; }
    public string? Android { get; set; }
    public string? Webview { get; set; }

    /// <summary>versionName of the launcher on the phone; absent for launchers that did not report it.</summary>
    public string? LauncherVersion { get; set; }

    public double? Battery { get; set; }
    public double? Temp { get; set; }
    public double? LastSeen { get; set; }
    public bool Online { get; set; }

    [JsonExtensionData]
    public Dictionary<string, JsonElement>? Extra { get; set; }
}

/// <summary>GET /admin/pairs item.</summary>
public sealed class PairRequest
{
    public string PairId { get; set; } = "";
    public string? Model { get; set; }
    public string? Android { get; set; }
    public string Code { get; set; } = "";
    public string? Ip { get; set; }
}

/// <summary>POST /admin/phones/token response.</summary>
public sealed class PhoneTokenResult
{
    public string Id { get; set; } = "";
    public string Token { get; set; } = "";
}

/// <summary>POST /admin/servers/test response.</summary>
public sealed class ServerTestResult
{
    public bool Ok { get; set; }
    public double? Ping { get; set; }
    public string? Err { get; set; }
}

/// <summary>GET /admin/ai/sources item.</summary>
public sealed class AiSourceInfo
{
    public string Id { get; set; } = "";
    public string Name { get; set; } = "";
    public bool Installed { get; set; }
    public double? LastData { get; set; }
}

/// <summary>GET /admin/status.</summary>
public sealed class AgentStatus
{
    public string Version { get; set; } = "";
    public int Port { get; set; }
    public double? CpuPct { get; set; }
    public long? RamBytes { get; set; }
    public int ActivePanels { get; set; }
    public Dictionary<string, JsonElement>? BlockErrors { get; set; }

    /// <summary>
    /// "ok" | "missing" | "blocked" | "unknown" — the inbound firewall rule of the agent. Absent in older agents.
    /// </summary>
    public string? Firewall { get; set; }

    [JsonIgnore]
    public FirewallState FirewallState => FirewallStates.Parse(Firewall);
}

/// <summary>Firewall rule state reported by the agent in <c>GET /admin/status</c>.</summary>
public enum FirewallState
{
    /// <summary>The agent did not say (older agent, unknown value, agent offline): show nothing.</summary>
    Unknown,
    Ok,
    /// <summary>No inbound rule: the phone cannot reach the PC over Wi-Fi.</summary>
    Missing,
    /// <summary>Windows created a Block rule for the agent program (the user pressed «Cancel» in its prompt).</summary>
    Blocked,
}

public static class FirewallStates
{
    public static FirewallState Parse(string? value) => value?.Trim().ToLowerInvariant() switch
    {
        "ok" => FirewallState.Ok,
        "missing" => FirewallState.Missing,
        "blocked" => FirewallState.Blocked,
        _ => FirewallState.Unknown,
    };

    /// <summary>The editor warns and offers «Исправить» only for these states.</summary>
    public static bool NeedsFix(FirewallState state) => state is FirewallState.Missing or FirewallState.Blocked;
}

// ---------- 1.1 (spec 1.1 §5, «Редактор») ----------

/// <summary>GET /admin/notify/apps: apps the agent saw notifications from since it started (no text).</summary>
public sealed class NotifyAppsResponse
{
    /// <summary>allowed | denied | unspecified | off — the Windows notification access of the agent.</summary>
    public string? Access { get; set; }
    public List<NotifyAppInfo> Apps { get; set; } = new();
}

public sealed class NotifyAppInfo
{
    public string Aumid { get; set; } = "";
    public string? Name { get; set; }
    public double? LastSeen { get; set; }
}

public static class NotifyAccess
{
    public const string Allowed = "allowed";
    public const string Denied = "denied";
    public const string Unspecified = "unspecified";
    public const string Off = "off";
}

/// <summary>GET /admin/audio/devices.</summary>
public sealed class AudioDevicesResponse
{
    public List<AudioDeviceInfo> Outputs { get; set; } = new();
    public List<AudioDeviceInfo> Inputs { get; set; } = new();
}

public sealed class AudioDeviceInfo
{
    public string Id { get; set; } = "";
    public string Name { get; set; } = "";
    public bool Default { get; set; }
}

/// <summary>POST /admin/obs/test response.</summary>
public sealed class ObsTestResult
{
    public bool Ok { get; set; }
    public string? Version { get; set; }
    public string? Error { get; set; }
}

/// <summary>GET /admin/processes item: a program with a window (for «Экран программы»).</summary>
public sealed class ProcessInfo
{
    public string Name { get; set; } = "";
    public string? Title { get; set; }
}

/// <summary>GET /admin/wol: what the agent found on the adapter with the default route.</summary>
public sealed class WolInfo
{
    public string? Mac { get; set; }
    public string? Broadcast { get; set; }
    public string? Adapter { get; set; }

    /// <summary>Wake on LAN allowed in Windows for the adapter; null = the agent could not tell.</summary>
    public bool? WakeEnabled { get; set; }
}

// ---------- 1.2 (spec 1.2 §3, §6) ----------

/// <summary>GET /admin/status-d.</summary>
public sealed class StatusDResponse
{
    public string? Dir { get; set; }
    public List<StatusDItem> Items { get; set; } = new();
    public List<StatusDError> Errors { get; set; } = new();
}

public sealed class StatusDItem
{
    public string Id { get; set; } = "";
    public string? Title { get; set; }

    /// <summary>ok | warn | bad | stale.</summary>
    public string State { get; set; } = "";
    public string? Value { get; set; }
    public string? Text { get; set; }
    public double? Ts { get; set; }
    public double? Ttl { get; set; }
}

public sealed class StatusDError
{
    public string File { get; set; } = "";
    public string Error { get; set; } = "";
}

/// <summary>POST /admin/calendar/test response.</summary>
public sealed class CalendarTestResult
{
    public bool Ok { get; set; }
    public int? Count { get; set; }
    public string? Error { get; set; }
}

/// <summary>GET /admin/alerts.</summary>
public sealed class AlertsResponse
{
    public List<AlertItem> Items { get; set; } = new();
}

public sealed class AlertItem
{
    public string Id { get; set; } = "";
    public string Kind { get; set; } = "";
    public string? Target { get; set; }
    public string? Name { get; set; }

    /// <summary>warn | bad.</summary>
    public string Level { get; set; } = "";
    public double? Value { get; set; }
    public double? Limit { get; set; }
    public string? Text { get; set; }
    public double? Since { get; set; }
    public bool Acked { get; set; }
}

/// <summary>Result of PUT /admin/layouts or a local file save.</summary>
public sealed record SaveResult(bool Ok, string? Error = null, IReadOnlyList<string>? Blocks = null, int? NewVersion = null)
{
    public static SaveResult Success(int? version = null) => new(true, NewVersion: version);
}

// ---------- 1.3: camera module (spec 1.3 §11) ----------

/// <summary>GET /admin/camera.</summary>
public sealed class CameraStatus
{
    public CameraModuleInfo? Module { get; set; }

    /// <summary>vcam (Windows 11 virtual camera) | obs (Windows 10, stream for OBS) | none.</summary>
    public string? Mode { get; set; }

    public bool VcamRegistered { get; set; }

    /// <summary>off | asking | on.</summary>
    public string? State { get; set; }

    public string? Phone { get; set; }
    public int? W { get; set; }
    public int? H { get; set; }
    public double? Fps { get; set; }
    public int? Kbps { get; set; }

    /// <summary>http://127.0.0.1:8765/camera/&lt;number&gt;.ts on Windows 10 while the camera is on.</summary>
    public string? ObsUrl { get; set; }

    public string? Error { get; set; }

    /// <summary>The network the camera works in: the one a phone was just refused on, otherwise the PC's own.</summary>
    public CameraNetwork? Network { get; set; }

    /// <summary>Public networks the person confirmed as theirs (by the router's MAC).</summary>
    public List<TrustedNetwork>? TrustedNetworks { get; set; }

    [JsonExtensionData]
    public Dictionary<string, JsonElement>? Extra { get; set; }

    [JsonIgnore]
    public bool ModuleInstalled => Module?.Installed == true;
}

/// <summary>Spec 1.3 §8, variant 1: private — open; public — open only when confirmed («Это ваша сеть?»).</summary>
public sealed class CameraNetwork
{
    public string? Name { get; set; }

    /// <summary>private | public | domain | unknown (as Windows marks the network).</summary>
    public string? Category { get; set; }

    public string? GatewayMac { get; set; }

    /// <summary>open | ask | closed.</summary>
    public string? Verdict { get; set; }
}

public sealed class TrustedNetwork
{
    public string? GatewayMac { get; set; }
    public string? Name { get; set; }
}

public sealed class CameraModuleInfo
{
    public bool Installed { get; set; }
    public string? Version { get; set; }
}

/// <summary>POST /admin/camera response.</summary>
public sealed class CameraOpResult
{
    public bool Ok { get; set; }
    public string? State { get; set; }
    public string? Error { get; set; }
}

public static class CameraStates
{
    public const string Off = "off";
    public const string Asking = "asking";
    public const string On = "on";

    public const string ModeVcam = "vcam";
    public const string ModeObs = "obs";
    public const string ModeNone = "none";

    public const string NetworkOpen = "open";
    public const string NetworkAsk = "ask";
    public const string NetworkClosed = "closed";
    public const string NetworkPublic = "public";

    /// <summary>Unknown or absent → off.</summary>
    public static string Normalize(string? state) => state is Asking or On ? state : Off;
}
