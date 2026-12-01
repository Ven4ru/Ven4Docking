using System.Globalization;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;

namespace Ven4Docking.Core.Models;

public enum OptKind
{
    Flag,
    Number,
    Text,
    Choice,
    /// <summary>A list of strings typed by the user, one per line.</summary>
    Lines,
    /// <summary>A list of ids picked with checkboxes (apps, servers, sources, buttons, actions).</summary>
    Ids,
    /// <summary>Belongs to this PC only (a graphics card): never leaves it and never comes from a file.</summary>
    Local,
}

/// <summary>One option of a block: what the editor shows and what an imported layout may contain.</summary>
public sealed record OptField(string Key, OptKind Kind)
{
    public int Min { get; init; }
    public int Max { get; init; } = 1000;
    public int MaxItems { get; init; } = 64;
    public int MaxBytes { get; init; } = 64;
    public IReadOnlyList<string>? Choices { get; init; }
    public Regex? Pattern { get; init; }

    /// <summary>Has its own control in the block properties (the rest are set through the JSON text).</summary>
    public bool Shown { get; init; } = true;

    public bool IsValidText(string s) =>
        Encoding.UTF8.GetByteCount(s) <= MaxBytes
        && UnsafeText.IsPlain(s)
        && (Pattern is null || s.Length == 0 || Pattern.IsMatch(s))
        && (Choices is null || Choices.Contains(s));
}

public static class UnsafeText
{
    /// <summary>Direction marks: they make a string look different from what it is.</summary>
    public static bool IsDirectionMark(char c) =>
        (int)c is (>= 0x202A and <= 0x202E) or (>= 0x2066 and <= 0x2069) or 0x200E or 0x200F or 0x061C;

    /// <summary>One line of text without control characters and direction marks.</summary>
    public static bool IsPlain(string s) =>
        !s.Any(c => char.IsControl(c) || IsDirectionMark(c) || (int)c is 0x2028 or 0x2029);
}

public static partial class BlockOptions
{
    public const string StyleBig = "big";
    public const string StyleRing = "ring";
    public static readonly IReadOnlyList<string> Styles = new[] { StyleBig, StyleRing };

    public const string TimerTimer = "timer";
    public const string TimerPomodoro = "pomodoro";
    public const string TimerStopwatch = "stopwatch";
    public static readonly IReadOnlyList<string> TimerModes = new[] { TimerTimer, TimerPomodoro, TimerStopwatch };

    public const int MaxRepos = 5;

    [GeneratedRegex(@"^[A-Za-z0-9][A-Za-z0-9-]{0,38}/[A-Za-z0-9._-]{1,100}\z")]
    private static partial Regex RepoPattern();

    [GeneratedRegex(@"^UC[A-Za-z0-9_-]{22}\z")]
    private static partial Regex ChannelPattern();

    [GeneratedRegex(@"^[A-Za-z0-9_-]{1,64}\z")]
    private static partial Regex IdPattern();

    private static readonly IReadOnlyDictionary<string, IReadOnlyList<OptField>> ByType = Build();

    private static OptField Flag(string key) => new(key, OptKind.Flag);
    private static OptField Num(string key, int min, int max) => new(key, OptKind.Number) { Min = min, Max = max };
    private static OptField Limit(string key) => new(key, OptKind.Number) { Shown = false };
    private static OptField Style() => new("style", OptKind.Choice) { Choices = Styles };

    private static OptField Ids(string key, IReadOnlyList<string>? choices = null) =>
        new(key, OptKind.Ids) { Choices = choices, Pattern = choices is null ? IdPattern() : null };

    private static Dictionary<string, IReadOnlyList<OptField>> Build() => new(StringComparer.Ordinal)
    {
        [BlockTypes.Clock] = new[] { Flag("weather"), Flag("h24"), Flag("h12") with { Shown = false } },
        [BlockTypes.Cpu] = new[] { Style(), Flag("cores"), Limit("warn"), Limit("hot") },
        [BlockTypes.Gpu] = new[]
        {
            Style(), new OptField("gpu", OptKind.Local) { Shown = false }, Limit("warn"), Limit("hot"),
            new OptField("show", OptKind.Lines) { Choices = new[] { "temp", "vram", "fan", "graph" }, Shown = false },
        },
        [BlockTypes.Ram] = new[] { Style(), Flag("top"), Num("minFree", 0, 4096), Limit("warn"), Limit("hot") },
        [BlockTypes.Disks] = new[]
        {
            Flag("showFree"), Num("minFree", 0, 100_000),
            new OptField("disks", OptKind.Lines) { MaxItems = 26, MaxBytes = 8 }, Limit("warn"), Limit("hot"),
        },
        [BlockTypes.Ai] = new[] { Ids("sources", AiSettings.KnownSources) },
        [BlockTypes.Apps] = new[] { Ids("apps") },
        [BlockTypes.Media] = new[] { Ids("buttons", BlockTypes.MediaButtons), Flag("cover") },
        [BlockTypes.Servers] = new[] { Ids("servers") },
        [BlockTypes.Phone] = new[] { Num("hotTemp", 20, 100), Limit("hot") },
        [BlockTypes.Power] = new[] { Ids("buttons", BlockTypes.PowerButtons) },
        [BlockTypes.Keys] = new[] { Ids("actions") },
        [BlockTypes.Mixer] = BlockTypes.MixerParts.Select(Flag).ToArray(),
        [BlockTypes.Obs] = BlockTypes.ObsParts.Select(Flag).ToArray(),
        [BlockTypes.Notify] = new[] { Num("max", 1, BlockTypes.NotifyMaxLimit) },
        [BlockTypes.Status] = new[] { new OptField("ids", OptKind.Lines) { MaxItems = 32, Pattern = IdPattern() } },
        [BlockTypes.Alerts] = new[] { Num("max", 1, 20) },
        [BlockTypes.Call] = new[] { Flag("mic"), Flag("output") },
        [BlockTypes.Venchik] = new[] { Flag("caption") },
        [BlockTypes.Timer] = new[]
        {
            new OptField("mode", OptKind.Choice) { Choices = TimerModes }, Num("minutes", 1, 600), Num("break", 1, 120),
        },
        [BlockTypes.Calendar] = new[] { Num("days", 1, 14), Num("max", 1, 20) },
        [BlockTypes.Github] = new[] { new OptField("repos", OptKind.Lines) { MaxItems = MaxRepos, MaxBytes = 140, Pattern = RepoPattern() } },
        [BlockTypes.Youtube] = new[] { new OptField("channel", OptKind.Text) { Pattern = ChannelPattern() } },
        [BlockTypes.Qr] = new[] { new OptField("text", OptKind.Text) { MaxBytes = QrLink.MaxCodeBytes } },
    };

    public static IReadOnlyList<OptField> Fields(string type) =>
        ByType.TryGetValue(type, out var f) ? f : Array.Empty<OptField>();

    public static double? ReadNumber(JsonNode? n) =>
        n is JsonValue v && v.GetValueKind() == JsonValueKind.Number
        && double.TryParse(v.ToJsonString(), NumberStyles.Float, CultureInfo.InvariantCulture, out double d)
            ? d : null;

    public static bool? ReadFlag(JsonNode? n) => n is not JsonValue v ? null : v.GetValueKind() switch
    {
        JsonValueKind.True => true,
        JsonValueKind.False => false,
        _ => null,
    };

    public static string? ReadText(JsonNode? n) =>
        n is JsonValue v && v.GetValueKind() == JsonValueKind.String ? v.GetValue<string>() : null;

    /// <summary>
    /// A copy with the known options only, each inside its limits; everything else falls back to the default of the
    /// block and is reported by key.
    /// </summary>
    public static JsonObject Sanitize(string type, JsonObject source, Action<string>? dropped = null)
    {
        var bt = BlockTypes.Find(type) ?? throw new ArgumentException("Unknown block type: " + type, nameof(type));
        var result = bt.CreateDefaultOpts();
        var fields = Fields(type).ToDictionary(f => f.Key, StringComparer.Ordinal);
        foreach (var (key, node) in source)
        {
            if (!fields.TryGetValue(key, out var f))
            {
                dropped?.Invoke(key);
                continue;
            }
            if (f.Kind == OptKind.Local) continue;
            var value = Clean(f, node, out bool partial);
            if (value is not null) result[key] = value;
            if (value is null || partial) dropped?.Invoke(key);
        }
        return result;
    }

    private static JsonNode? Clean(OptField f, JsonNode? node, out bool partial)
    {
        partial = false;
        switch (f.Kind)
        {
            case OptKind.Flag:
                return ReadFlag(node) is { } b ? JsonValue.Create(b) : null;
            case OptKind.Number:
                if (ReadNumber(node) is not { } d || !(d >= f.Min && d <= f.Max) || d != Math.Floor(d)) return null;
                return JsonValue.Create((int)d);
            case OptKind.Text:
            case OptKind.Choice:
                return ReadText(node) is { } s && f.IsValidText(s) ? JsonValue.Create(s) : null;
            case OptKind.Lines:
            case OptKind.Ids:
                if (node is not JsonArray arr) return null;
                var items = arr.Select(ReadText).OfType<string>().Where(x => x.Length > 0 && f.IsValidText(x))
                    .Distinct(StringComparer.Ordinal).Take(f.MaxItems).ToList();
                partial = items.Count != arr.Count;
                return new JsonArray(items.Select(x => (JsonNode?)JsonValue.Create(x)).ToArray());
            default:
                return null;
        }
    }
}
