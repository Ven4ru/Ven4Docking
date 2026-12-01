using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using Ven4Docking.Core.Models;
using Ven4Docking.Core.Validation;

namespace Ven4Docking.Core.Sharing;

public enum ImportError
{
    None,
    TooBig,
    NotJson,
    NotPackage,
    NewerVersion,
    BadLayout,
}

/// <summary>Something of the file that was not taken; <see cref="Kind"/> is one of <see cref="ImportDrops"/>.</summary>
public sealed record ImportDrop(string Kind, string Detail);

public static class ImportDrops
{
    public const string Field = "field";
    public const string Screen = "screen";
    public const string Block = "block";
    public const string Place = "place";
    public const string Option = "option";
    public const string Auto = "auto";
    public const string App = "app";
    public const string Action = "action";
    public const string Theme = "theme";
}

/// <summary>
/// A parsed <c>.v4dock</c> file (spec 1.2 §11). Everything in it is another person's input: only known types, fields and
/// values inside the limits are taken. Apps and actions are candidates — none of them gets into the config until
/// <see cref="Apply"/> is told its id.
/// </summary>
public sealed class ImportPlan
{
    internal ImportPlan(string name, PanelLayout layout, List<AppEntry> apps, List<ActionEntry> actions, string? theme, List<ImportDrop> dropped)
    {
        Name = name;
        _layout = layout;
        Apps = apps;
        Actions = actions;
        Theme = theme;
        Dropped = dropped;
    }

    private readonly PanelLayout _layout;

    public string Name { get; }
    public IReadOnlyList<AppEntry> Apps { get; }
    public IReadOnlyList<ActionEntry> Actions { get; }
    public string? Theme { get; }
    public IReadOnlyList<ImportDrop> Dropped { get; }

    /// <summary>The layout without any app or action: what is shown in the preview and what a plain «Применить» gives.</summary>
    public PanelLayout SafeLayout() => Apply(new DockConfig(), EmptySet, EmptySet).Layout;

    private static readonly IReadOnlySet<string> EmptySet = new HashSet<string>();

    /// <summary>
    /// The layout plus what has to be added to the config. <paramref name="config"/> is only read. An id taken by
    /// something else gets a new one; the same thing under the same id is not added twice.
    /// </summary>
    public ImportResult Apply(DockConfig config, IReadOnlySet<string> acceptedApps, IReadOnlySet<string> acceptedActions)
    {
        var appIds = new Dictionary<string, string>(StringComparer.Ordinal);
        var newApps = new List<AppEntry>();
        var usedApps = config.Apps.Select(a => a.Id).ToHashSet(StringComparer.Ordinal);
        foreach (var a in Apps.Where(a => acceptedApps.Contains(a.Id)))
        {
            var app = LayoutExport.CleanApp(a);
            if (config.Apps.FirstOrDefault(x => x.Id == app.Id) is { } same && Same(LayoutExport.CleanApp(same), app))
            {
                appIds[a.Id] = same.Id;
                continue;
            }
            app.Id = FreeId(a.Id, usedApps);
            appIds[a.Id] = app.Id;
            newApps.Add(app);
        }

        var actionIds = new Dictionary<string, string>(StringComparer.Ordinal);
        var newActions = new List<ActionEntry>();
        var skipped = new List<ActionEntry>();
        var current = config.Actions ?? new List<ActionEntry>();
        var usedActions = current.Select(a => a.Id).ToHashSet(StringComparer.Ordinal);
        foreach (var a in Actions.Where(a => acceptedActions.Contains(a.Id)))
        {
            var action = LayoutExport.CleanAction(a);
            // A macro may start only what was accepted together with it, never an app of this PC with the same id.
            if ((action.Steps ?? new List<MacroStep>()).Any(s => s.Launch is { } l && !appIds.ContainsKey(l)))
            {
                skipped.Add(a);
                continue;
            }
            foreach (var s in action.Steps ?? new List<MacroStep>())
                if (s.Launch is { } launch) s.Launch = appIds[launch];
            if (current.FirstOrDefault(x => x.Id == action.Id) is { } same && Same(LayoutExport.CleanAction(same), action))
            {
                actionIds[a.Id] = same.Id;
                continue;
            }
            if (current.Count + newActions.Count >= LayoutImport.MaxActions)
            {
                skipped.Add(a);
                continue;
            }
            action.Id = FreeId(a.Id, usedActions);
            actionIds[a.Id] = action.Id;
            newActions.Add(action);
        }

        var layout = _layout.Clone();
        foreach (var b in layout.AllBlocks())
        {
            if (b.Type == BlockTypes.Apps) LayoutExport.MapRefs(b.Opts, "apps", id => appIds.GetValueOrDefault(id));
            else if (b.Type == BlockTypes.Keys) LayoutExport.MapRefs(b.Opts, "actions", id => actionIds.GetValueOrDefault(id));
        }
        return new ImportResult(layout, newApps, newActions, skipped);
    }

    private static bool Same<T>(T a, T b) =>
        JsonDefaults.Serialize(a, indented: false) == JsonDefaults.Serialize(b, indented: false);

    private static string FreeId(string id, HashSet<string> used)
    {
        string result = id;
        for (int n = 2; !used.Add(result); n++)
        {
            string suffix = "-" + n;
            result = (id.Length + suffix.Length > 64 ? id[..(64 - suffix.Length)] : id) + suffix;
        }
        return result;
    }
}

/// <param name="Skipped">Accepted actions that could not be taken: a macro without its app, or the list is full.</param>
public sealed record ImportResult(PanelLayout Layout, IReadOnlyList<AppEntry> NewApps, IReadOnlyList<ActionEntry> NewActions, IReadOnlyList<ActionEntry> Skipped);

public static class LayoutImport
{
    public const int MaxApps = 100;
    public const int MaxActions = 100; // MAX_ACTIONS of the agent
    public const int MaxTitle = 64;
    public const int MaxTarget = 2048;
    public const int MaxGrid = 24;

    private static readonly string[] RootFields = { "format", "formatVersion", "name", "layout", "apps", "actions", "theme" };

    private static readonly string[] RefusedSchemes = { "file", "javascript", "vbscript", "data", "ms-msdt", "search-ms" };

    private static readonly UTF8Encoding StrictUtf8 = new(false, throwOnInvalidBytes: true);

    /// <summary>Reads at most one byte over the limit, whatever the file claims to be.</summary>
    public static (ImportPlan? Plan, ImportError Error) ReadFile(string path)
    {
        using var f = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read);
        var buffer = new byte[LayoutPackage.MaxBytes + 1];
        int n = f.ReadAtLeast(buffer, buffer.Length, throwOnEndOfStream: false);
        return Parse(buffer.AsSpan(0, n));
    }

    public static (ImportPlan? Plan, ImportError Error) Parse(ReadOnlySpan<byte> file)
    {
        if (file.Length > LayoutPackage.MaxBytes) return (null, ImportError.TooBig);
        if (file is [0xEF, 0xBB, 0xBF, ..]) file = file[3..];
        JsonObject? root;
        try
        {
            var options = new JsonNodeOptions { PropertyNameCaseInsensitive = false };
            root = JsonNode.Parse(StrictUtf8.GetString(file), options, new JsonDocumentOptions { MaxDepth = 32 }) as JsonObject;
            // Duplicate property names are only found when the object is first used; walk it all here, inside the try.
            root?.DeepClone();
            Touch(root);
        }
        catch (Exception e) when (e is JsonException or ArgumentException) { return (null, ImportError.NotJson); }
        if (root is null || BlockOptions.ReadText(root["format"]) != LayoutPackage.Format) return (null, ImportError.NotPackage);
        if (BlockOptions.ReadNumber(root["formatVersion"]) is not { } version || version < 1 || version != Math.Floor(version))
            return (null, ImportError.NotPackage);
        if (version > LayoutPackage.FormatVersion) return (null, ImportError.NewerVersion);

        var dropped = new List<ImportDrop>();
        ReportUnknown(root, RootFields, dropped);
        string name = Line(root["name"], LayoutPackage.MaxName) ?? "";
        var layout = ReadLayout(root["layout"], dropped);
        if (layout is null) return (null, ImportError.BadLayout);
        var apps = ReadApps(root["apps"], dropped);
        var actions = ReadActions(root["actions"], apps, dropped);
        string? theme = null;
        if (root["theme"] is { } t)
        {
            theme = BlockOptions.ReadText(t);
            if (!PanelThemes.IsKnown(theme))
            {
                dropped.Add(new ImportDrop(ImportDrops.Theme, Short(theme)));
                theme = null;
            }
        }
        return (new ImportPlan(name, layout, apps, actions, theme, dropped), ImportError.None);
    }

    private static void Touch(JsonNode? node)
    {
        if (node is JsonObject o)
            foreach (var (_, v) in o) Touch(v);
        else if (node is JsonArray a)
            foreach (var v in a) Touch(v);
    }

    // ---------- layout ----------

    private static PanelLayout? ReadLayout(JsonNode? node, List<ImportDrop> dropped)
    {
        if (node is not JsonObject o || o["screens"] is not JsonArray screens) return null;
        ReportUnknown(o, new[] { "version", "orientation", "grid", "screens", "auto" }, dropped);
        var grid = new GridSize();
        if (o["grid"] is { } g)
        {
            if (Int(g["cols"], 1, MaxGrid) is not { } cols || Int(g["rows"], 1, MaxGrid) is not { } rows) return null;
            (grid.Cols, grid.Rows) = (cols, rows);
        }
        if (screens.Count < PanelLayout.MinScreens) return null;

        var layout = new PanelLayout { Grid = grid };
        var screenIds = new Dictionary<string, string>(StringComparer.Ordinal);
        int program = 0, blockNo = 0;
        foreach (var s in screens)
        {
            if (s is not JsonObject so || so["blocks"] is not JsonArray blocks || layout.Screens.Count >= PanelLayout.MaxScreens)
            {
                dropped.Add(new ImportDrop(ImportDrops.Screen, Short(Line((s as JsonObject)?["name"], MaxTitle))));
                continue;
            }
            var screen = new LayoutScreen
            {
                Id = "s" + (layout.Screens.Count + 1),
                Name = Line(so["name"], MaxTitle) ?? "",
            };
            if (BlockOptions.ReadText(so["forApp"]) is { Length: > 0 } forApp)
            {
                if (!ExeNames.IsValid(forApp) || !UnsafeText.IsPlain(forApp) || ++program > LayoutScreen.MaxProgramScreens)
                {
                    dropped.Add(new ImportDrop(ImportDrops.Screen, Short(screen.Name)));
                    continue;
                }
                screen.ForApp = forApp.Trim();
            }
            if (screen.Name.Length == 0) screen.Name = screen.Id;
            ReportUnknown(so, new[] { "id", "name", "forApp", "blocks" }, dropped);
            foreach (var b in blocks)
            {
                if (ReadBlock(b, screen, grid, dropped) is not { } block) continue;
                block.Id = "b" + ++blockNo;
                screen.Blocks.Add(block);
            }
            if (BlockOptions.ReadText(so["id"]) is { } id) screenIds.TryAdd(id, screen.Id);
            layout.Screens.Add(screen);
        }
        if (layout.Screens.Count == 0 || layout.Screens.All(s => s.IsProgramScreen)) return null;

        ReadAuto(o["auto"], layout, screenIds, dropped);
        return LayoutValidator.Validate(layout).Count == 0 ? layout : null;
    }

    private static LayoutBlock? ReadBlock(JsonNode? node, LayoutScreen screen, GridSize grid, List<ImportDrop> dropped)
    {
        var o = node as JsonObject;
        string? type = BlockOptions.ReadText(o?["type"]);
        if (o is null || type is null || BlockTypes.Find(type) is null)
        {
            dropped.Add(new ImportDrop(ImportDrops.Block, Short(type)));
            return null;
        }
        if (Int(o["x"], 0, MaxGrid) is not { } x || Int(o["y"], 0, MaxGrid) is not { } y
            || Int(o["w"], 1, MaxGrid) is not { } w || Int(o["h"], 1, MaxGrid) is not { } h
            || !LayoutEditing.IsFree(screen, grid, x, y, w, h))
        {
            dropped.Add(new ImportDrop(ImportDrops.Place, type));
            return null;
        }
        ReportUnknown(o, new[] { "id", "type", "x", "y", "w", "h", "opts" }, dropped);
        var opts = BlockOptions.Sanitize(type, o["opts"] as JsonObject ?? new JsonObject(),
            key => dropped.Add(new ImportDrop(ImportDrops.Option, $"{type}.{Short(key)}")));
        if (type == BlockTypes.Servers && opts["servers"] is JsonArray { Count: > 0 })
        {
            // ids of someone else's servers mean nothing here
            opts["servers"] = new JsonArray();
            dropped.Add(new ImportDrop(ImportDrops.Option, "servers.servers"));
        }
        return new LayoutBlock { Type = type, X = x, Y = y, W = w, H = h, Opts = opts };
    }

    private static void ReadAuto(JsonNode? node, PanelLayout layout, Dictionary<string, string> screenIds, List<ImportDrop> dropped)
    {
        if (node is null) return;
        if (node is not JsonArray rules)
        {
            dropped.Add(new ImportDrop(ImportDrops.Auto, ""));
            return;
        }
        var result = new List<AutoRule>();
        foreach (var n in rules)
        {
            var o = n as JsonObject;
            var w = o?["when"] as JsonObject;
            var when = new AutoWhen { Kind = BlockOptions.ReadText(w?["kind"]) ?? "" };
            switch (when.Kind)
            {
                case AutoWhen.KindProcess:
                    when.Exe = BlockOptions.ReadText(w!["exe"])?.Trim();
                    break;
                case AutoWhen.KindTime:
                    when.From = BlockOptions.ReadText(w!["from"]);
                    when.To = BlockOptions.ReadText(w["to"]);
                    if (w["days"] is { } d)
                        when.Days = (d as JsonArray)?.Select(x => Int(x, 1, 7) ?? 0).ToList() ?? new List<int>();
                    break;
                case AutoWhen.KindAlert:
                    when.Level = BlockOptions.ReadText(w!["level"]);
                    break;
            }
            string? screen = BlockOptions.ReadText(o?["screen"]) is { } s ? screenIds.GetValueOrDefault(s) : null;
            if (screen is null || AutoValidator.CheckWhen(when) is not null || (when.Exe is { } exe && !UnsafeText.IsPlain(exe))
                || result.Count >= AutoRule.MaxRules)
            {
                dropped.Add(new ImportDrop(ImportDrops.Auto, Short(when.Kind)));
                continue;
            }
            result.Add(new AutoRule
            {
                Id = "a" + (result.Count + 1),
                Enabled = BlockOptions.ReadFlag(o!["enabled"]) ?? true,
                Screen = screen,
                When = when,
            });
        }
        if (result.Count > 0) layout.Auto = result;
    }

    // ---------- apps and actions ----------

    private static List<AppEntry> ReadApps(JsonNode? node, List<ImportDrop> dropped)
    {
        var result = new List<AppEntry>();
        if (node is null) return result;
        foreach (var n in node as JsonArray ?? new JsonArray((JsonNode?)null))
        {
            var o = n as JsonObject;
            var app = new AppEntry
            {
                Id = BlockOptions.ReadText(o?["id"]) ?? "",
                Title = Line(o?["title"], MaxTitle) ?? "",
                Kind = BlockOptions.ReadText(o?["kind"]) ?? "",
                Target = BlockOptions.ReadText(o?["target"]) ?? "",
                Args = o?["args"] is { } a ? BlockOptions.ReadText(a) ?? "\0" : null, // "\0" is refused below
            };
            if (string.IsNullOrEmpty(app.Args)) app.Args = null;
            if (result.Count >= MaxApps || result.Any(x => x.Id == app.Id) || !IsAcceptable(app))
            {
                dropped.Add(new ImportDrop(ImportDrops.App, Short(app.Title.Length > 0 ? app.Title : app.Id)));
                continue;
            }
            ReportUnknown(o!, new[] { "id", "title", "kind", "target", "args", "icon" }, dropped);
            result.Add(app);
        }
        return result;
    }

    /// <summary>What can be offered to the user at all: the list shows it as it is, so nothing in it may look different.</summary>
    public static bool IsAcceptable(AppEntry a)
    {
        if (!ActionValidator.IsValidId(a.Id)) return false;
        if (a.Target.Trim().Length == 0 || a.Target.Length > MaxTarget || (a.Args?.Length ?? 0) > MaxTarget) return false;
        if (!UnsafeText.IsPlain(a.Target) || !UnsafeText.IsPlain(a.Args ?? "")) return false;
        switch (a.Kind)
        {
            case AppEntry.KindUrl:
                return Uri.TryCreate(a.Target.Trim(), UriKind.Absolute, out var u) && !u.IsUnc && !RefusedSchemes.Contains(u.Scheme);
            case AppEntry.KindExe:
            case AppEntry.KindShortcut:
                string t = a.Target.Trim().Trim('"').Replace('/', '\\');
                return !t.StartsWith(@"\\", StringComparison.Ordinal); // a program from someone's network share
            case AppEntry.KindCommand:
                return true;
            default:
                return false;
        }
    }

    private static List<ActionEntry> ReadActions(JsonNode? node, List<AppEntry> apps, List<ImportDrop> dropped)
    {
        var result = new List<ActionEntry>();
        if (node is null) return result;
        foreach (var n in node as JsonArray ?? new JsonArray((JsonNode?)null))
        {
            var o = n as JsonObject;
            var action = new ActionEntry
            {
                Id = BlockOptions.ReadText(o?["id"]) ?? "",
                Title = Line(o?["title"], MaxTitle) ?? "",
                Kind = BlockOptions.ReadText(o?["kind"]) ?? "",
                Keys = BlockOptions.ReadText(o?["keys"]),
                Text = BlockOptions.ReadText(o?["text"]),
                Devices = (o?["devices"] as JsonArray)?.Select(d => BlockOptions.ReadText(d) ?? "").ToList(),
                Steps = (o?["steps"] as JsonArray)?.Select(ReadStep).ToList(),
            };
            action.KeepOnlyKindFields();
            if (result.Count >= MaxActions || result.Any(x => x.Id == action.Id) || !IsAcceptable(action, apps))
            {
                dropped.Add(new ImportDrop(ImportDrops.Action, Short(action.Title.Length > 0 ? action.Title : action.Id)));
                continue;
            }
            ReportUnknown(o!, new[] { "id", "title", "icon", "kind", "keys", "text", "steps", "devices" }, dropped);
            result.Add(action);
        }
        return result;
    }

    private static MacroStep ReadStep(JsonNode? n)
    {
        // An empty step has no kind, so the validator refuses the whole action.
        if (n is not JsonObject o || o.Count != 1) return new MacroStep();
        return new MacroStep
        {
            Keys = BlockOptions.ReadText(o["keys"]),
            Text = BlockOptions.ReadText(o["text"]),
            Wait = Int(o["wait"], MacroStep.MinWait, MacroStep.MaxWait),
            Launch = BlockOptions.ReadText(o["launch"]),
        };
    }

    private static bool IsAcceptable(ActionEntry a, List<AppEntry> apps)
    {
        if (ActionValidator.Validate(new DockConfig { Apps = apps, Actions = new List<ActionEntry> { a } }).Count > 0) return false;
        if (a.Devices is { } d && (d.Count > 16 || d.Any(x => x.Length > 512 || !UnsafeText.IsPlain(x)))) return false;
        return IsTypable(a.Text) && (a.Steps ?? new List<MacroStep>()).All(s => IsTypable(s.Text));
    }

    /// <summary>Typed text may have several lines, but nothing invisible that changes how it reads.</summary>
    private static bool IsTypable(string? text) =>
        (text ?? "").All(c => c is '\r' or '\n' or '\t' || !(char.IsControl(c) || UnsafeText.IsDirectionMark(c)));

    // ---------- helpers ----------

    private static int? Int(JsonNode? n, int min, int max) =>
        BlockOptions.ReadNumber(n) is { } d && d == Math.Floor(d) && d >= min && d <= max ? (int)d : null;

    /// <summary>A one-line string without invisible characters, cut to the limit; null when there is no string.</summary>
    private static string? Line(JsonNode? n, int max)
    {
        if (BlockOptions.ReadText(n) is not { } s) return null;
        s = new string(s.Where(c => UnsafeText.IsPlain(c.ToString())).ToArray()).Trim();
        return s.Length > max ? s[..max].TrimEnd() : s;
    }

    private static string Short(string? s) =>
        Line(JsonValue.Create(s ?? ""), 40) ?? "";

    private static void ReportUnknown(JsonObject o, string[] known, List<ImportDrop> dropped)
    {
        foreach (var (key, _) in o)
            if (!known.Contains(key)) dropped.Add(new ImportDrop(ImportDrops.Field, Short(key)));
    }
}
