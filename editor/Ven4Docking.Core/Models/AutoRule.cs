using System.Text.Json;
using System.Text.Json.Serialization;

namespace Ven4Docking.Core.Models;

/// <summary>
/// «Когда → показать экран» (spec 1.2 §5). The order in <see cref="PanelLayout.Auto"/> is the priority;
/// showing a screen is the only thing a rule can do.
/// </summary>
public sealed class AutoRule
{
    public const int MaxRules = 20;

    public string Id { get; set; } = "";
    public bool Enabled { get; set; } = true;
    public string Screen { get; set; } = "";
    public AutoWhen When { get; set; } = new();

    [JsonExtensionData]
    public Dictionary<string, JsonElement>? Extra { get; set; }
}

public sealed class AutoWhen
{
    public const string KindProcess = "process";
    public const string KindTime = "time";
    public const string KindCall = "call";
    public const string KindAlert = "alert";
    public const string KindGame = "game";

    public const string LevelWarn = "warn";
    public const string LevelBad = "bad";

    public static readonly IReadOnlyList<string> Kinds = new[] { KindProcess, KindTime, KindCall, KindGame, KindAlert };
    public static readonly IReadOnlyList<string> Levels = new[] { LevelWarn, LevelBad };

    public string Kind { get; set; } = KindProcess;
    public string? Exe { get; set; }
    public string? From { get; set; }
    public string? To { get; set; }

    /// <summary>1 = Monday … 7 = Sunday; null = every day.</summary>
    public List<int>? Days { get; set; }

    public string? Level { get; set; }

    [JsonExtensionData]
    public Dictionary<string, JsonElement>? Extra { get; set; }

    public static AutoWhen Create(string kind) => kind switch
    {
        KindProcess => new AutoWhen { Kind = kind, Exe = "" },
        KindTime => new AutoWhen { Kind = kind, From = "09:00", To = "18:00" },
        KindAlert => new AutoWhen { Kind = kind, Level = LevelBad },
        KindCall or KindGame => new AutoWhen { Kind = kind },
        _ => throw new ArgumentException("Unknown rule kind: " + kind, nameof(kind)),
    };
}
