using System.Text;
using System.Text.Json.Nodes;
using Ven4Docking.Core.Models;
using Ven4Docking.Core.Sharing;
using Ven4Docking.Core.Validation;

namespace Ven4Docking.Core.Tests;

public class LayoutExportTests
{
    internal static DockConfig SecretConfig() => new()
    {
        Port = 18765,
        Apps =
        {
            new AppEntry { Id = "obs", Title = "OBS", Kind = AppEntry.KindExe, Target = @"C:\OBS\obs64.exe", Args = "--startvirtualcam", Icon = "icons/SECRET-ICON.png" },
            new AppEntry { Id = "other", Title = "Other", Kind = AppEntry.KindExe, Target = @"C:\SECRET-OTHER.exe" },
        },
        Actions = new List<ActionEntry>
        {
            new() { Id = "go", Title = "Эфир", Kind = ActionEntry.KindMacro, Icon = "icons/SECRET-ICON2.png",
                    Steps = new List<MacroStep> { new() { Launch = "obs" }, new() { Wait = 500 }, new() { Keys = "Ctrl+F9" } } },
            new() { Id = "unused", Title = "SECRET-UNUSED", Kind = ActionEntry.KindText, Text = "SECRET-TEXT" },
        },
        Servers = { new ServerEntry { Id = "SECRET-SRV", Name = "SECRET-NAME", Host = "SECRET-HOST" } },
        Obs = new ObsSettings { PasswordDpapi = "SECRET-OBS" },
        Notify = new NotifySettings { Enabled = true, Apps = { ["SECRET-AUMID"] = "full" } },
        Wol = new WolSettings { Mac = "SECRET-MAC", Broadcast = "SECRET-BROADCAST" },
        Calendar = new CalendarSettings { Sources = { new CalendarSource { Id = "c1", Name = "SECRET-CAL", UrlDpapi = "SECRET-URL" } } },
        Phones = { new PhoneEntry { Id = "SECRET-PHONE", Name = "SECRET-PHONENAME", TokenHash = "SECRET-TOKEN" } },
    };

    internal static PanelLayout Layout() => JsonDefaults.Deserialize<PanelLayout>("""
        {"version": 9, "orientation": "landscape", "grid": {"cols": 8, "rows": 4}, "secretRoot": "SECRET-ROOT",
         "screens": [{"id": "main", "name": "Главный", "secretScreen": "SECRET-SCREEN", "blocks": [
            {"id": "x1", "type": "keys", "x": 0, "y": 0, "w": 4, "h": 1, "opts": {"actions": ["go"]}, "secretBlock": "SECRET-BLOCK"},
            {"id": "x2", "type": "servers", "x": 0, "y": 1, "w": 4, "h": 2, "opts": {"servers": ["SECRET-SRV"], "secretOpt": "SECRET-OPT"}},
            {"id": "x3", "type": "qr", "x": 4, "y": 0, "w": 2, "h": 2, "opts": {"text": "WIFI:S:home;P:SECRET-WIFI;;"}},
            {"id": "x4", "type": "gpu", "x": 4, "y": 2, "w": 2, "h": 2, "opts": {"gpu": "SECRET-GPU", "style": "ring"}},
            {"id": "x5", "type": "apps", "x": 0, "y": 3, "w": 4, "h": 1, "opts": {"apps": ["obs"]}}]}],
         "auto": [{"id": "r1", "enabled": true, "screen": "main", "when": {"kind": "process", "exe": "obs64.exe", "extra": "SECRET-WHEN"}, "extra": "SECRET-RULE"}]}
        """)!;

    [Fact]
    public void Nothing_secret_gets_into_the_file()
    {
        foreach (bool actions in new[] { false, true })
        {
            string json = LayoutExport.Create(Layout(), SecretConfig(), new ExportOptions("Моя") { WithActions = actions, Theme = "neon" });
            Assert.DoesNotContain("SECRET", json);
            Assert.Equal(actions, json.Contains("obs64.exe\",\n") || json.Contains(@"OBS\\obs64.exe"));
            var root = JsonNode.Parse(json)!.AsObject();
            Assert.Equal(actions
                ? new[] { "format", "formatVersion", "name", "layout", "apps", "actions", "theme" }
                : new[] { "format", "formatVersion", "name", "layout", "theme" }, root.Select(p => p.Key));
            Assert.Equal(new[] { "version", "orientation", "grid", "screens", "auto" }, root["layout"]!.AsObject().Select(p => p.Key));
        }
    }

    [Fact]
    public void Qr_text_only_by_its_own_switch()
    {
        Assert.True(LayoutExport.HasQrText(Layout()));
        Assert.Contains("SECRET-WIFI", LayoutExport.Create(Layout(), SecretConfig(), new ExportOptions("x") { WithQrText = true }));
        Assert.DoesNotContain("SECRET-WIFI", LayoutExport.Create(Layout(), SecretConfig(), new ExportOptions("x") { WithActions = true }));
    }

    [Fact]
    public void Ids_that_are_not_exported_are_removed_from_the_blocks()
    {
        var layout = JsonNode.Parse(LayoutExport.Create(Layout(), SecretConfig(), new ExportOptions("x")))!["layout"]!;
        var blocks = layout["screens"]![0]!["blocks"]!.AsArray();
        Assert.Empty(blocks[0]!["opts"]!["actions"]!.AsArray());
        Assert.Empty(blocks[1]!["opts"]!["servers"]!.AsArray());
        Assert.Empty(blocks[4]!["opts"]!["apps"]!.AsArray());
    }

    [Fact]
    public void Only_used_apps_and_actions_are_exported()
    {
        var root = JsonNode.Parse(LayoutExport.Create(Layout(), SecretConfig(), new ExportOptions("x") { WithActions = true }))!;
        Assert.Equal("obs", Assert.Single(root["apps"]!.AsArray())!["id"]!.GetValue<string>());
        Assert.Equal("go", Assert.Single(root["actions"]!.AsArray())!["id"]!.GetValue<string>());
        Assert.False(root["apps"]![0]!.AsObject().ContainsKey("icon"));
    }

    [Fact]
    public void Export_then_import_gives_the_same_layout()
    {
        string json = LayoutExport.Create(Layout(), SecretConfig(), new ExportOptions("Моя") { WithActions = true, WithQrText = true, Theme = "paper" });
        var (plan, error) = LayoutImport.Parse(Encoding.UTF8.GetBytes(json));
        Assert.Equal(ImportError.None, error);
        Assert.Empty(plan!.Dropped);
        Assert.Equal(("Моя", "paper"), (plan.Name, plan.Theme));
        var r = plan.Apply(new DockConfig(), new HashSet<string> { "obs" }, new HashSet<string> { "go" });
        Assert.Equal("obs", Assert.Single(r.NewApps).Id);
        Assert.Equal("obs", Assert.Single(r.NewActions).Steps![0].Launch);
        Assert.Equal(new[] { "keys", "servers", "qr", "gpu", "apps" }, r.Layout.AllBlocks().Select(b => b.Type));
        Assert.Equal("s1", Assert.Single(r.Layout.Auto!).Screen);
        Assert.Empty(LayoutValidator.Validate(r.Layout));
    }
}

public class LayoutImportTests
{
    private static (ImportPlan? Plan, ImportError Error) Parse(string json) => LayoutImport.Parse(Encoding.UTF8.GetBytes(json));

    private static ImportPlan Plan(string json)
    {
        var (plan, error) = Parse(json);
        Assert.Equal(ImportError.None, error);
        return plan!;
    }

    private static string File(string blocks = "", string rest = "", string layoutRest = "") => $$"""
        {"format": "ven4docking-layout", "formatVersion": 1, "name": "Тест",
         "layout": {"version": 1, "orientation": "landscape", "grid": {"cols": 8, "rows": 4},
                    "screens": [{"id": "one", "name": "Один", "blocks": [{{blocks}}]}] {{layoutRest}} } {{rest}} }
        """;

    private const string WithActions = """
        , "apps": [{"id": "calc", "title": "Калькулятор", "kind": "exe", "target": "C:\\Windows\\calc.exe", "args": "/x"},
                   {"id": "cmd", "title": "Команда", "kind": "command", "target": "shutdown /s"}],
          "actions": [{"id": "m", "title": "Цепочка", "kind": "macro", "steps": [{"launch": "calc"}, {"wait": 100}]},
                      {"id": "t", "title": "Текст", "kind": "text", "text": "строка 1\nстрока 2"}]
        """;

    private const string ActionBlocks = """
        {"id": "b1", "type": "apps", "x": 0, "y": 0, "w": 4, "h": 1, "opts": {"apps": ["calc", "cmd", "telegram"]}},
        {"id": "b2", "type": "keys", "x": 0, "y": 1, "w": 4, "h": 1, "opts": {"actions": ["m", "t", "local"]}}
        """;

    private static List<string> Ids(PanelLayout l, string type, string key) =>
        l.AllBlocks().Single(b => b.Type == type).Opts[key]!.AsArray().Select(n => n!.GetValue<string>()).ToList();

    [Fact]
    public void Nothing_is_added_without_confirmation()
    {
        var plan = Plan(File(ActionBlocks, WithActions));
        Assert.Equal(new[] { "calc", "cmd" }, plan.Apps.Select(a => a.Id));
        Assert.Equal(new[] { "m", "t" }, plan.Actions.Select(a => a.Id));

        // The config even has its own entries under the ids the file mentions: they must not appear on the panel either.
        var config = new DockConfig
        {
            Apps = { new AppEntry { Id = "telegram", Target = "t.exe" }, new AppEntry { Id = "calc", Target = "mine.exe" } },
            Actions = new List<ActionEntry> { new() { Id = "local", Kind = ActionEntry.KindMic } },
        };
        string before = JsonDefaults.Serialize(config);
        var r = plan.Apply(config, new HashSet<string>(), new HashSet<string>());
        Assert.Empty(r.NewApps);
        Assert.Empty(r.NewActions);
        Assert.Empty(Ids(r.Layout, "apps", "apps"));
        Assert.Empty(Ids(r.Layout, "keys", "actions"));
        Assert.Equal(before, JsonDefaults.Serialize(config));
        Assert.Empty(plan.SafeLayout().AllBlocks().SelectMany(b => (b.Opts["apps"] ?? b.Opts["actions"])!.AsArray()));
    }

    [Fact]
    public void Only_confirmed_items_are_taken()
    {
        var r = Plan(File(ActionBlocks, WithActions)).Apply(new DockConfig(), new HashSet<string> { "cmd" }, new HashSet<string> { "t" });
        Assert.Equal("cmd", Assert.Single(r.NewApps).Id);
        Assert.Equal("t", Assert.Single(r.NewActions).Id);
        Assert.Equal(new[] { "cmd" }, Ids(r.Layout, "apps", "apps"));
        Assert.Equal(new[] { "t" }, Ids(r.Layout, "keys", "actions"));
    }

    [Fact]
    public void A_macro_never_starts_an_app_that_was_not_confirmed()
    {
        // «calc» exists in the config, but it is another program.
        var config = new DockConfig { Apps = { new AppEntry { Id = "calc", Title = "Своё", Target = "mine.exe" } } };
        var r = Plan(File(ActionBlocks, WithActions)).Apply(config, new HashSet<string>(), new HashSet<string> { "m" });
        Assert.Empty(r.NewActions);
        Assert.Equal("m", Assert.Single(r.Skipped).Id);
        Assert.Empty(Ids(r.Layout, "keys", "actions"));
    }

    [Fact]
    public void Same_id_with_other_content_gets_a_new_id_everywhere()
    {
        var config = new DockConfig
        {
            Apps = { new AppEntry { Id = "calc", Title = "Своё", Target = "mine.exe" }, new AppEntry { Id = "calc-2", Target = "x.exe" } },
            Actions = new List<ActionEntry> { new() { Id = "m", Title = "Своё", Kind = ActionEntry.KindMic } },
        };
        var r = Plan(File(ActionBlocks, WithActions)).Apply(config, new HashSet<string> { "calc" }, new HashSet<string> { "m" });
        Assert.Equal("calc-3", Assert.Single(r.NewApps).Id);
        var action = Assert.Single(r.NewActions);
        Assert.Equal("m-2", action.Id);
        Assert.Equal("calc-3", action.Steps![0].Launch);
        Assert.Equal(new[] { "calc-3" }, Ids(r.Layout, "apps", "apps"));
        Assert.Equal(new[] { "m-2" }, Ids(r.Layout, "keys", "actions"));
    }

    [Fact]
    public void Same_id_with_same_content_is_not_added_twice()
    {
        var config = new DockConfig
        {
            Apps = { new AppEntry { Id = "calc", Title = "Калькулятор", Kind = "exe", Target = @"C:\Windows\calc.exe", Args = "/x", Icon = "icons/calc.png" } },
        };
        var r = Plan(File(ActionBlocks, WithActions)).Apply(config, new HashSet<string> { "calc" }, new HashSet<string> { "m" });
        Assert.Empty(r.NewApps);
        Assert.Equal(new[] { "calc" }, Ids(r.Layout, "apps", "apps"));
        Assert.Equal("calc", Assert.Single(r.NewActions).Steps![0].Launch);
    }

    [Theory]
    [InlineData("""{"id": "a", "title": "x", "kind": "url", "target": "javascript:alert(1)"}""")]
    [InlineData("""{"id": "a", "title": "x", "kind": "url", "target": "file:///C:/x.exe"}""")]
    [InlineData("""{"id": "a", "title": "x", "kind": "url", "target": "not a link"}""")]
    [InlineData("""{"id": "a", "title": "x", "kind": "exe", "target": "\\\\host\\share\\x.exe"}""")]
    [InlineData("""{"id": "a", "title": "x", "kind": "exe", "target": "//host/share/x.exe"}""")]
    [InlineData("""{"id": "a", "title": "x", "kind": "command", "target": "a\nb"}""")]
    [InlineData("""{"id": "a", "title": "x", "kind": "exe", "target": "a\u202Eexe.txt"}""")]
    [InlineData("""{"id": "a", "title": "x", "kind": "exe", "target": "a.exe", "args": 5}""")]
    [InlineData("""{"id": "a b", "title": "x", "kind": "exe", "target": "a.exe"}""")]
    [InlineData("""{"id": "a", "title": "x", "kind": "script", "target": "a.exe"}""")]
    [InlineData("""{"id": "a", "title": "x", "kind": "exe", "target": ""}""")]
    [InlineData("5")]
    public void Suspicious_apps_are_dropped(string app)
    {
        var plan = Plan(File(rest: $""", "apps": [{app}]"""));
        Assert.Empty(plan.Apps);
        Assert.Equal(ImportDrops.App, Assert.Single(plan.Dropped).Kind);
    }

    [Theory]
    [InlineData("""{"id": "a", "title": "x", "kind": "macro", "steps": [{"launch": "telegram"}]}""")] // not an app of the file
    [InlineData("""{"id": "a", "title": "x", "kind": "macro", "steps": [{"keys": "Ctrl+A", "text": "x"}]}""")]
    [InlineData("""{"id": "a", "title": "x", "kind": "macro", "steps": []}""")]
    [InlineData("""{"id": "a", "title": "x", "kind": "macro", "steps": [{"wait": 99999}]}""")]
    [InlineData("""{"id": "a", "title": "x", "kind": "keys", "keys": "Nope+Q"}""")]
    [InlineData("""{"id": "a", "title": "x", "kind": "text", "text": "a\u0007b"}""")]
    [InlineData("""{"id": "a", "title": "x", "kind": "format"}""")]
    public void Broken_actions_are_dropped(string action)
    {
        var plan = Plan(File(rest: $""", "actions": [{action}]"""));
        Assert.Empty(plan.Actions);
        Assert.Equal(ImportDrops.Action, Assert.Single(plan.Dropped).Kind);
    }

    [Fact]
    public void Unknown_things_are_dropped_and_listed()
    {
        var plan = Plan(File("""
            {"id": "b1", "type": "clock", "x": 0, "y": 0, "w": 3, "h": 2, "opts": {"weather": false, "onclick": "x"}, "html": "<b>"},
            {"id": "b2", "type": "terminal", "x": 3, "y": 0, "w": 2, "h": 2, "opts": {}},
            {"id": "b3", "type": "cpu", "x": 7, "y": 0, "w": 2, "h": 2, "opts": {}},
            {"id": "b4", "type": "cpu", "x": 1, "y": 1, "w": 2, "h": 2, "opts": {}},
            {"id": "b5", "type": "timer", "x": 0, "y": 2, "w": 2, "h": 2, "opts": {"mode": "bomb", "minutes": 1e9, "break": 7}},
            {"id": "b6", "type": "github", "x": 2, "y": 2, "w": 2, "h": 2, "opts": {"repos": ["ok/repo", "../x", "a/b/c"]}},
            {"id": "b7", "type": "servers", "x": 4, "y": 2, "w": 2, "h": 2, "opts": {"servers": ["site"]}}
            """, """, "obs": {"passwordDpapi": "x"}, "theme": "evil" """,
            """, "auto": [{"id": "a1", "screen": "one", "when": {"kind": "command", "run": "x"}}, {"id": "a2", "screen": "nowhere", "when": {"kind": "call"}}, {"id": "a3", "screen": "one", "when": {"kind": "game"}}]"""));
        var l = plan.SafeLayout();
        Assert.Equal(new[] { "clock", "timer", "github", "servers" }, l.AllBlocks().Select(b => b.Type));
        Assert.Equal(new[] { "b1", "b2", "b3", "b4" }, l.AllBlocks().Select(b => b.Id));
        var clock = l.Screens[0].Blocks[0].Opts;
        Assert.False(clock["weather"]!.GetValue<bool>());
        Assert.False(clock.ContainsKey("onclick"));
        var timer = l.Screens[0].Blocks[1].Opts;
        Assert.Equal(("timer", 25, 7), (timer["mode"]!.GetValue<string>(), timer["minutes"]!.GetValue<int>(), timer["break"]!.GetValue<int>()));
        Assert.Equal("ok/repo", Assert.Single(l.Screens[0].Blocks[2].Opts["repos"]!.AsArray())!.GetValue<string>());
        Assert.Empty(l.Screens[0].Blocks[3].Opts["servers"]!.AsArray());
        Assert.Equal(AutoWhen.KindGame, Assert.Single(l.Auto!).When.Kind);
        Assert.Null(plan.Theme);
        foreach (var kind in new[] { ImportDrops.Field, ImportDrops.Block, ImportDrops.Place, ImportDrops.Option, ImportDrops.Auto, ImportDrops.Theme })
            Assert.Contains(plan.Dropped, d => d.Kind == kind);
        Assert.Contains(plan.Dropped, d => d is { Kind: ImportDrops.Block, Detail: "terminal" });
        Assert.Contains(plan.Dropped, d => d is { Kind: ImportDrops.Field, Detail: "obs" });
        Assert.Equal(2, plan.Dropped.Count(d => d.Kind == ImportDrops.Place));
        Assert.Empty(LayoutValidator.Validate(l));
    }

    [Fact]
    public void Qr_text_longer_than_the_code_is_dropped()
    {
        string long1 = new('a', QrLink.MaxCodeBytes + 1);
        var plan = Plan(File($$"""{"id": "b1", "type": "qr", "x": 0, "y": 0, "w": 2, "h": 2, "opts": {"text": "{{long1}}"} }"""));
        Assert.Equal("", plan.SafeLayout().Screens[0].Blocks[0].Opts["text"]!.GetValue<string>());
        Assert.Equal(ImportDrops.Option, Assert.Single(plan.Dropped).Kind);
    }

    [Theory]
    [InlineData("", ImportError.NotJson)]
    [InlineData("\u0000\u0001\u0002garbage", ImportError.NotJson)]
    [InlineData("{\"format\":", ImportError.NotJson)]
    [InlineData("{\"format\":\"ven4docking-layout\",\"format\":\"x\"}", ImportError.NotJson)]
    [InlineData("[]", ImportError.NotPackage)]
    [InlineData("null", ImportError.NotPackage)]
    [InlineData("{}", ImportError.NotPackage)]
    [InlineData("{\"format\":\"other\",\"formatVersion\":1}", ImportError.NotPackage)]
    [InlineData("{\"format\":\"ven4docking-layout\"}", ImportError.NotPackage)]
    [InlineData("{\"format\":\"ven4docking-layout\",\"formatVersion\":2}", ImportError.NewerVersion)]
    [InlineData("{\"format\":\"ven4docking-layout\",\"formatVersion\":1}", ImportError.BadLayout)]
    [InlineData("{\"format\":\"ven4docking-layout\",\"formatVersion\":1,\"layout\":{\"screens\":[]}}", ImportError.BadLayout)]
    [InlineData("{\"format\":\"ven4docking-layout\",\"formatVersion\":1,\"layout\":{\"screens\":[5]}}", ImportError.BadLayout)]
    [InlineData("{\"format\":\"ven4docking-layout\",\"formatVersion\":1,\"layout\":{\"grid\":{\"cols\":999,\"rows\":4},\"screens\":[{\"blocks\":[]}]}}", ImportError.BadLayout)]
    [InlineData("{\"format\":\"ven4docking-layout\",\"formatVersion\":1,\"layout\":{\"screens\":[{\"forApp\":\"a.exe\",\"blocks\":[]}]}}", ImportError.BadLayout)]
    public void Garbage_is_refused(string text, ImportError expected)
    {
        var (plan, error) = Parse(text);
        Assert.Null(plan);
        Assert.Equal(expected, error);
    }

    [Fact]
    public void Deep_invalid_and_wrongly_encoded_files_are_refused()
    {
        Assert.Equal(ImportError.NotJson, Parse(new string('[', 5000)).Error);
        Assert.Equal(ImportError.NotJson, Parse("{\"format\":" + string.Concat(Enumerable.Repeat("{\"a\":", 100)) + "1" + new string('}', 101)).Error);
        Assert.Equal(ImportError.NotJson, LayoutImport.Parse(new byte[] { (byte)'"', 0xFF, 0xFE, (byte)'"' }).Error);
        Assert.Equal(ImportError.None, LayoutImport.Parse(Encoding.UTF8.GetPreamble().Concat(Encoding.UTF8.GetBytes(File())).ToArray()).Error);
    }

    [Fact]
    public void Huge_files_are_refused_without_reading_them_whole()
    {
        Assert.Equal(ImportError.TooBig, LayoutImport.Parse(new byte[LayoutPackage.MaxBytes + 1]).Error);
        using var tmp = new TempDir();
        string path = Path.Combine(tmp.Path, "big.v4dock");
        System.IO.File.WriteAllText(path, File() + new string(' ', 3 * LayoutPackage.MaxBytes));
        Assert.Equal(ImportError.TooBig, LayoutImport.ReadFile(path).Error);
        System.IO.File.WriteAllText(path, File());
        Assert.Equal(ImportError.None, LayoutImport.ReadFile(path).Error);
    }

    [Fact]
    public void Screens_over_the_limits_are_dropped()
    {
        string screens = string.Join(",", Enumerable.Range(1, 12).Select(i => $$"""{"id": "x{{i}}", "name": "N{{i}}", "blocks": []}"""));
        var plan = Plan($$"""{"format": "ven4docking-layout", "formatVersion": 1, "name": "x", "layout": {"screens": [{{screens}}]} }""");
        Assert.Equal(10, plan.SafeLayout().Screens.Count);
        Assert.Equal(new[] { "N11", "N12" }, plan.Dropped.Where(d => d.Kind == ImportDrops.Screen).Select(d => d.Detail));
    }
}

public class LayoutGalleryTests
{
    public static TheoryData<string> Ids => new(LayoutGallery.Ids);

    [Theory]
    [MemberData(nameof(Ids))]
    public void Every_built_in_layout_is_valid_and_complete(string id)
    {
        var ru = LayoutGallery.Load(id);
        var en = LayoutGallery.Load(id, "en");
        foreach (var plan in new[] { ru, en })
        {
            Assert.Empty(plan.Dropped);
            Assert.Empty(plan.Apps);
            Assert.Empty(plan.Actions);
            var layout = plan.SafeLayout();
            Assert.Empty(LayoutValidator.Validate(layout));
            Assert.Equal((8, 4), (layout.Grid.Cols, layout.Grid.Rows));
            Assert.All(layout.Screens, s => Assert.NotEmpty(s.Blocks));
        }
        Assert.Equal(ru.SafeLayout().Screens.Count, en.SafeLayout().Screens.Count);
        // every screen has its English name
        Assert.All(en.SafeLayout().Screens, s => Assert.DoesNotContain(s.Name, c => c is >= 'А' and <= 'я'));
    }

    [Fact]
    public void Seven_layouts_and_the_first_three_match_the_first_run_templates()
    {
        Assert.Equal(7, LayoutGallery.Ids.Count);
        foreach (var t in LayoutTemplates.All)
        {
            var main = LayoutGallery.Load(t).SafeLayout().Screens[0].Blocks.Select(b => (b.Type, b.X, b.Y, b.W, b.H));
            Assert.Equal(LayoutTemplates.Create(t).Screens[0].Blocks.Select(b => (b.Type, b.X, b.Y, b.W, b.H)), main);
        }
    }

    [Fact]
    public void Automation_of_the_built_in_layouts_points_at_their_screens()
    {
        Assert.Equal("call", Assert.Single(LayoutGallery.Load("workday").SafeLayout().Auto!).When.Kind);
        Assert.Equal("obs64.exe", Assert.Single(LayoutGallery.Load("streamer").SafeLayout().Auto!).When.Exe);
        Assert.Equal("s2", Assert.Single(LayoutGallery.Load("game").SafeLayout().Auto!).Screen);
    }
}
