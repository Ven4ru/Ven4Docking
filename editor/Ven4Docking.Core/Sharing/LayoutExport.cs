using System.Text.Json;
using System.Text.Json.Nodes;
using Ven4Docking.Core.Models;

namespace Ven4Docking.Core.Sharing;

/// <summary>The <c>.v4dock</c> file (spec 1.2 §11).</summary>
public static class LayoutPackage
{
    public const string Extension = ".v4dock";
    public const string Format = "ven4docking-layout";
    public const int FormatVersion = 1;
    public const int MaxBytes = 256 * 1024;
    public const int MaxName = 64;
}

public sealed record ExportOptions(string Name)
{
    /// <summary>Also the apps and actions the layout uses.</summary>
    public bool WithActions { get; init; }

    /// <summary>Also the text of the QR blocks (a Wi-Fi password is often there).</summary>
    public bool WithQrText { get; init; }

    public string? Theme { get; init; }
}

/// <summary>
/// Writes a layout for other people. Built from a list of what may leave the PC, not by removing secrets: only the
/// known layout fields and options, and — when asked — the used apps and actions without icons.
/// </summary>
public static class LayoutExport
{
    public static string Create(PanelLayout layout, DockConfig config, ExportOptions options)
    {
        var apps = options.WithActions ? UsedApps(layout, config) : Array.Empty<AppEntry>();
        var actions = options.WithActions ? UsedActions(layout, config) : Array.Empty<ActionEntry>();
        var root = new JsonObject
        {
            ["format"] = LayoutPackage.Format,
            ["formatVersion"] = LayoutPackage.FormatVersion,
            ["name"] = options.Name.Trim(),
            ["layout"] = ToNode(CleanLayout(layout, apps, actions, options.WithQrText)),
        };
        if (apps.Count > 0) root["apps"] = ToNode(apps.Select(CleanApp).ToList());
        if (actions.Count > 0) root["actions"] = ToNode(actions.Select(CleanAction).ToList());
        if (PanelThemes.IsKnown(options.Theme)) root["theme"] = options.Theme;
        return root.ToJsonString(new JsonSerializerOptions(JsonDefaults.Options));
    }

    private static JsonNode? ToNode<T>(T value) => JsonSerializer.SerializeToNode(value, JsonDefaults.Options);

    /// <summary>Actions on the «Кнопки» blocks, in the config order.</summary>
    public static IReadOnlyList<ActionEntry> UsedActions(PanelLayout layout, DockConfig config)
    {
        var ids = Refs(layout, BlockTypes.Keys, "actions").ToHashSet(StringComparer.Ordinal);
        return (config.Actions ?? new List<ActionEntry>()).Where(a => ids.Contains(a.Id)).ToList();
    }

    /// <summary>Apps on the «Приложения» blocks (an empty list there means all of them) and in the macros.</summary>
    public static IReadOnlyList<AppEntry> UsedApps(PanelLayout layout, DockConfig config)
    {
        var blocks = layout.AllBlocks().Where(b => b.Type == BlockTypes.Apps).ToList();
        if (blocks.Any(b => b.Opts["apps"] is not JsonArray { Count: > 0 })) return config.Apps.ToList();
        var ids = Refs(layout, BlockTypes.Apps, "apps")
            .Concat(UsedActions(layout, config).SelectMany(a => a.Steps ?? new List<MacroStep>()).Select(s => s.Launch).OfType<string>())
            .ToHashSet(StringComparer.Ordinal);
        return config.Apps.Where(a => ids.Contains(a.Id)).ToList();
    }

    public static bool HasQrText(PanelLayout layout) =>
        layout.AllBlocks().Any(b => b.Type == BlockTypes.Qr && !string.IsNullOrEmpty(BlockOptions.ReadText(b.Opts["text"])));

    internal static IEnumerable<string> Refs(PanelLayout layout, string type, string key) =>
        layout.AllBlocks().Where(b => b.Type == type)
            .SelectMany(b => b.Opts[key] as JsonArray ?? new JsonArray())
            .Select(BlockOptions.ReadText).OfType<string>();

    /// <summary>Keeps only the ids that <paramref name="map"/> knows, replaced by what it returns.</summary>
    internal static void MapRefs(JsonObject opts, string key, Func<string, string?> map)
    {
        var ids = (opts[key] as JsonArray ?? new JsonArray()).Select(BlockOptions.ReadText).OfType<string>()
            .Select(map).OfType<string>().Distinct(StringComparer.Ordinal);
        opts[key] = new JsonArray(ids.Select(i => (JsonNode?)JsonValue.Create(i)).ToArray());
    }

    private static PanelLayout CleanLayout(PanelLayout source, IReadOnlyList<AppEntry> apps, IReadOnlyList<ActionEntry> actions, bool qr)
    {
        var appIds = apps.Select(a => a.Id).ToHashSet(StringComparer.Ordinal);
        var actionIds = actions.Select(a => a.Id).ToHashSet(StringComparer.Ordinal);
        return new PanelLayout
        {
            Version = 0,
            Grid = new GridSize { Cols = source.Grid.Cols, Rows = source.Grid.Rows },
            Screens = source.Screens.Select(s => new LayoutScreen
            {
                Id = s.Id,
                Name = s.Name,
                ForApp = s.ForApp,
                Blocks = s.Blocks.Where(b => BlockTypes.Find(b.Type) is not null).Select(b => CleanBlock(b, appIds, actionIds, qr)).ToList(),
            }).ToList(),
            Auto = source.Auto is not { Count: > 0 } ? null : source.Auto.Select(r => new AutoRule
            {
                Id = r.Id,
                Enabled = r.Enabled,
                Screen = r.Screen,
                When = new AutoWhen { Kind = r.When.Kind, Exe = r.When.Exe, From = r.When.From, To = r.When.To, Days = r.When.Days?.ToList(), Level = r.When.Level },
            }).ToList(),
        };
    }

    private static LayoutBlock CleanBlock(LayoutBlock b, HashSet<string> appIds, HashSet<string> actionIds, bool qr)
    {
        var opts = BlockOptions.Sanitize(b.Type, b.Opts);
        switch (b.Type)
        {
            case BlockTypes.Servers: MapRefs(opts, "servers", _ => null); break;
            case BlockTypes.Apps: MapRefs(opts, "apps", id => appIds.Contains(id) ? id : null); break;
            case BlockTypes.Keys: MapRefs(opts, "actions", id => actionIds.Contains(id) ? id : null); break;
            case BlockTypes.Qr when !qr: opts["text"] = ""; break;
        }
        return new LayoutBlock { Id = b.Id, Type = b.Type, X = b.X, Y = b.Y, W = b.W, H = b.H, Opts = opts };
    }

    internal static AppEntry CleanApp(AppEntry a) => new()
    {
        Id = a.Id, Title = a.Title, Kind = a.Kind, Target = a.Target, Args = string.IsNullOrEmpty(a.Args) ? null : a.Args,
    };

    internal static ActionEntry CleanAction(ActionEntry a)
    {
        var r = new ActionEntry
        {
            Id = a.Id, Title = a.Title, Kind = a.Kind, Keys = a.Keys, Text = a.Text,
            Devices = a.Devices?.ToList(),
            Steps = a.Steps?.Select(s => new MacroStep { Keys = s.Keys, Text = s.Text, Wait = s.Wait, Launch = s.Launch }).ToList(),
        };
        r.KeepOnlyKindFields();
        return r;
    }
}
