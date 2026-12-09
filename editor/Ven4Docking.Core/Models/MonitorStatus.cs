using System.Text.Json;
using System.Text.Json.Serialization;

namespace Ven4Docking.Core.Models;

/// <summary>
/// <c>GET /admin/monitor</c> (spec 1.4 §8, contract SEAMS §3):
/// <c>{"module":bool,"driver":"installed|missing|error","active":"&lt;phoneId&gt;"|null,"phones":[…]}</c>.
/// </summary>
public sealed class MonitorStatus
{
    /// <summary>The agent sees modules\monitor\module.json.</summary>
    public bool Module { get; set; }

    /// <summary>installed | missing | error.</summary>
    public string? Driver { get; set; }

    /// <summary>The phone that is a monitor right now; null when the mode is off.</summary>
    public string? Active { get; set; }

    public List<MonitorPhoneStatus>? Phones { get; set; }

    [JsonExtensionData]
    public Dictionary<string, JsonElement>? Extra { get; set; }

    [JsonIgnore]
    public bool DriverInstalled => Driver == MonitorStates.DriverInstalled;

    public MonitorPhoneStatus? Phone(string phoneId) => Phones?.FirstOrDefault(p => p.Id == phoneId);
}

public sealed class MonitorPhoneStatus
{
    public string Id { get; set; } = "";

    /// <summary>The agent sees this phone in adb with the status «device».</summary>
    public bool Usb { get; set; }

    /// <summary>ok | no_usb | unauthorized | blocked | unknown.</summary>
    public string? Reason { get; set; }

    public int? Fps { get; set; }

    /// <summary>hardware | software (while the phone is the monitor).</summary>
    public string? Encoder { get; set; }

    public int? LatencyMs { get; set; }

    [JsonExtensionData]
    public Dictionary<string, JsonElement>? Extra { get; set; }
}

/// <summary>What «Телефоны» says about the USB monitor of one phone.</summary>
public enum MonitorPhoneKind
{
    /// <summary>Neither the editor nor the agent sees the module.</summary>
    NoModule,
    /// <summary>The module is there but the driver is not installed.</summary>
    NoDriver,
    /// <summary>The driver reports an error: «переустановите драйвер» in «Модули».</summary>
    DriverError,
    /// <summary>Forbidden in the editor (<c>monitor.blocked</c>).</summary>
    Blocked,
    /// <summary>This phone is the monitor now.</summary>
    Active,
    /// <summary>Cable connected, USB debugging allowed: «Стать монитором» is on the panel.</summary>
    Cable,
    NoCable,
    /// <summary>The phone has not allowed USB debugging for this PC.</summary>
    Unauthorized,
    /// <summary>A cable is there but the agent could not match it to this phone yet.</summary>
    Unknown,
    /// <summary>
    /// The module is in the folder, but the agent has not answered about it yet (the request failed, or the agent has
    /// not caught up after the install): nothing is known about the driver.
    /// </summary>
    Waiting,
}

public sealed record MonitorPhoneState(MonitorPhoneKind Kind, int? Fps = null, string? Encoder = null, int? LatencyMs = null);

public static class MonitorStates
{
    public const string DriverInstalled = "installed";
    public const string DriverMissing = "missing";
    public const string DriverError = "error";

    public const string ReasonOk = "ok";
    public const string ReasonNoUsb = "no_usb";
    public const string ReasonUnauthorized = "unauthorized";
    public const string ReasonBlocked = "blocked";
    public const string ReasonUnknown = "unknown";

    public const string EncoderHardware = "hardware";
    public const string EncoderSoftware = "software";

    /// <summary>
    /// The state of one phone from the agent's answer. <paramref name="moduleHere"/>: the editor sees the module folder
    /// (the agent may not have caught up yet); <paramref name="blocked"/>: the phone is forbidden in config.json, which
    /// wins over a stale «ok» of the agent until the configuration is saved.
    /// </summary>
    public static MonitorPhoneState ForPhone(MonitorStatus? status, string phoneId, bool moduleHere, bool blocked)
    {
        // no answer, or the agent does not see the module yet: «драйвер не установлен» would be a guess
        if (status is null || !status.Module)
            return new MonitorPhoneState(moduleHere ? MonitorPhoneKind.Waiting : MonitorPhoneKind.NoModule);
        if (status.Active == phoneId && status.Phone(phoneId) is var active)
            return new MonitorPhoneState(MonitorPhoneKind.Active, active?.Fps, active?.Encoder, active?.LatencyMs);
        if (status.Driver == DriverError) return new MonitorPhoneState(MonitorPhoneKind.DriverError);
        if (!status.DriverInstalled) return new MonitorPhoneState(MonitorPhoneKind.NoDriver);
        if (blocked) return new MonitorPhoneState(MonitorPhoneKind.Blocked);
        var p = status.Phone(phoneId);
        if (p is null) return new MonitorPhoneState(MonitorPhoneKind.NoCable);
        return p.Reason switch
        {
            ReasonOk when p.Usb => new MonitorPhoneState(MonitorPhoneKind.Cable),
            ReasonOk or ReasonNoUsb => new MonitorPhoneState(MonitorPhoneKind.NoCable),
            ReasonUnauthorized => new MonitorPhoneState(MonitorPhoneKind.Unauthorized),
            ReasonBlocked => new MonitorPhoneState(MonitorPhoneKind.Blocked),
            _ => new MonitorPhoneState(p.Usb ? MonitorPhoneKind.Unknown : MonitorPhoneKind.NoCable),
        };
    }

    public static bool IsHardware(string? encoder) => encoder == EncoderHardware;
}

/// <summary>POST /admin/monitor response (the body may be empty: 200 is enough).</summary>
public sealed class MonitorOpResult
{
    public bool Ok { get; set; } = true;
    public string? Error { get; set; }
}
