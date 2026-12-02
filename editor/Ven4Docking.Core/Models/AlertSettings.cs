using System.Text.Json;
using System.Text.Json.Serialization;

namespace Ven4Docking.Core.Models;

/// <summary>
/// <c>config.alerts</c> (spec 1.2 §4, §7). A new object carries the values the agent uses when the field is absent.
/// </summary>
public sealed class AlertSettings
{
    public const int MaxRules = 30;

    public bool Enabled { get; set; } = true;
    public bool Flash { get; set; } = true;
    public bool Sound { get; set; }

    /// <summary>Quiet hours by the PC clock; null = none.</summary>
    public QuietHours? Quiet { get; set; }

    public List<AlertRule> Rules { get; set; } = DefaultRules();

    [JsonExtensionData]
    public Dictionary<string, JsonElement>? Extra { get; set; }

    public static List<AlertRule> DefaultRules() => new()
    {
        new() { Id = "server", Kind = AlertRule.KindServer, Target = "*", ForSec = 60 },
        new() { Id = "cpu", Kind = AlertRule.KindTemp, Target = "cpu", Above = 90, Hyst = 5, ForSec = 30 },
        new() { Id = "gpu", Kind = AlertRule.KindTemp, Target = "gpu", Above = 88, Hyst = 5, ForSec = 30 },
        new() { Id = "disk", Kind = AlertRule.KindDisk, Target = "*", Above = 95, Hyst = 1, ForSec = 0 },
        new() { Id = "ram", Kind = AlertRule.KindRam, Target = "", Enabled = false, Above = 95, Hyst = 5, ForSec = 60 },
        new() { Id = "status", Kind = AlertRule.KindStatus, Target = "*", ForSec = 0 },
    };
}

public sealed class QuietHours
{
    public string From { get; set; } = "23:00";
    public string To { get; set; } = "07:00";

    [JsonExtensionData]
    public Dictionary<string, JsonElement>? Extra { get; set; }
}

/// <summary>One alert rule: server | temp | disk | ram | status.</summary>
public sealed class AlertRule
{
    public const string KindServer = "server";
    public const string KindTemp = "temp";
    public const string KindDisk = "disk";
    public const string KindRam = "ram";
    public const string KindStatus = "status";

    public const string AnyTarget = "*";

    public const double MinAbove = 1, MaxAbove = 150;
    public const double MinHyst = 0, MaxHyst = 50;
    public const int MinForSec = 0, MaxForSec = 3600;

    public static readonly IReadOnlyList<string> Kinds = new[] { KindServer, KindTemp, KindDisk, KindRam, KindStatus };

    public string Id { get; set; } = "";
    public string Kind { get; set; } = KindServer;

    /// <summary>«*», a server id, a drive («C:»), «cpu» / «gpu» or the id of a state file.</summary>
    public string Target { get; set; } = "";

    public bool Enabled { get; set; } = true;
    public double? Above { get; set; }
    public double? Hyst { get; set; }
    public int ForSec { get; set; }

    [JsonExtensionData]
    public Dictionary<string, JsonElement>? Extra { get; set; }

    /// <summary>temp, disk and ram compare a number; server and status have only good and bad.</summary>
    [JsonIgnore] public bool HasThreshold => Kind is KindTemp or KindDisk or KindRam;

    /// <summary>A rule of another kind with sensible numbers (the rule's kind was changed, or a rule was added).</summary>
    public void ResetFor(string kind)
    {
        Kind = kind;
        (string Target, double? Above, double? Hyst, int ForSec) d = kind switch
        {
            KindTemp => ("cpu", 90, 5, 30),
            KindDisk => (AnyTarget, 95, 1, 0),
            KindRam => ("", 95, 5, 60),
            KindStatus => (AnyTarget, null, null, 0),
            _ => (AnyTarget, null, null, 60),
        };
        (Target, Above, Hyst, ForSec) = d;
    }
}

/// <summary>«ЧЧ:ММ» fields of the config and of the layout.</summary>
public static class TimeOfDay
{
    public static bool IsValid(string? text) => text is not null && Normalize(text) == text;

    /// <summary>« 9:05» → «09:05»; null when it is not a time.</summary>
    public static string? Normalize(string? text)
    {
        var parts = (text ?? "").Trim().Split(':');
        if (parts.Length != 2 || parts[0].Length is < 1 or > 2 || parts[1].Length != 2) return null;
        if (!parts.All(p => p.All(char.IsAsciiDigit))) return null;
        int h = int.Parse(parts[0]), m = int.Parse(parts[1]);
        return h < 24 && m < 60 ? $"{h:00}:{m:00}" : null;
    }
}
