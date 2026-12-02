using System.Net;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;
using Ven4Docking.Core.Admin;
using Ven4Docking.Core.Models;
using Ven4Docking.Core.Security;
using Ven4Docking.Core.Storage;
using Ven4Docking.Core.Validation;

namespace Ven4Docking.Core.Tests;

public class Config12Tests
{
    /// <summary>docs/specs 1.2 §4.</summary>
    private const string SpecConfig = """
        {
          "version": 1, "apps": [], "servers": [],
          "alerts": {
            "enabled": true, "flash": true, "sound": false, "quiet": {"from": "23:00", "to": "07:00"},
            "rules": [
              {"id": "server", "kind": "server", "target": "*", "enabled": true, "forSec": 60},
              {"id": "cpu", "kind": "temp", "target": "cpu", "enabled": true, "above": 90, "hyst": 5, "forSec": 30},
              {"id": "gpu", "kind": "temp", "target": "gpu", "enabled": true, "above": 88, "hyst": 5, "forSec": 30},
              {"id": "disk", "kind": "disk", "target": "*", "enabled": true, "above": 95, "hyst": 1, "forSec": 0},
              {"id": "ram", "kind": "ram", "target": "", "enabled": false, "above": 95, "hyst": 5, "forSec": 60},
              {"id": "status", "kind": "status", "target": "*", "enabled": true, "forSec": 0}
            ]
          },
          "call": {"ignore": ["sndvol.exe"]},
          "games": {"exes": ["cs2.exe"], "auto": true},
          "calendar": {"busyOnly": false, "sources": [{"id": "c1", "name": "Личный", "urlDpapi": "AQAAANCM…"}]},
          "phones": [{"id": "p1", "name": "", "theme": "neon", "accentFromCover": true,
                      "saver": {"enabled": true, "afterMin": 10, "venchik": true, "weather": true},
                      "guestHide": ["notify", "media", "servers", "calendar", "ai", "status"]}]
        }
        """;

    [Fact]
    public void Spec_config_round_trips_unchanged_and_is_valid()
    {
        var c = JsonDefaults.Deserialize<DockConfig>(SpecConfig)!;
        string back = JsonDefaults.Serialize(c);
        Assert.True(JsonNode.DeepEquals(JsonNode.Parse(SpecConfig), JsonNode.Parse(back)), back);
        Assert.Empty(ConfigValidator.Validate(c));
        Assert.Equal("neon", c.Phones[0].Theme);
        Assert.Equal(10, c.Phones[0].Saver!.AfterMin);
        Assert.Equal(GuestHide.Default, c.Phones[0].GuestHide!);
    }

    [Fact]
    public void Default_alerts_are_those_of_the_spec_without_quiet_hours()
    {
        var expected = JsonNode.Parse(SpecConfig)!["alerts"]!.AsObject();
        expected.Remove("quiet");
        var actual = JsonNode.Parse(JsonDefaults.Serialize(new AlertSettings()));
        Assert.True(JsonNode.DeepEquals(expected, actual), actual!.ToJsonString());
        Assert.Null(JsonDefaults.Deserialize<AlertSettings>("{}")!.Quiet);
        Assert.Equal(6, JsonDefaults.Deserialize<AlertSettings>("{}")!.Rules.Count);
        Assert.Empty(JsonDefaults.Deserialize<AlertSettings>("""{"rules":[]}""")!.Rules);
    }

    [Fact]
    public void Fields_of_newer_versions_survive()
    {
        const string json = """
            {"version":1,"apps":[],"servers":[],
             "alerts":{"enabled":true,"flash":true,"sound":true,"rules":[{"id":"x","kind":"ram","target":"","enabled":true,"above":90,"forSec":0,"tone":"ding"}],"later":1},
             "call":{"ignore":[],"later":2},"games":{"exes":[],"auto":false,"later":3},
             "calendar":{"busyOnly":true,"sources":[{"id":"c","name":"n","urlDpapi":"x","color":"red"}],"later":4},
             "phones":[{"id":"p","name":"n","saver":{"enabled":true,"afterMin":5,"venchik":false,"weather":false,"later":5}}]}
            """;
        Assert.True(JsonNode.DeepEquals(JsonNode.Parse(json), JsonNode.Parse(JsonDefaults.Serialize(JsonDefaults.Deserialize<DockConfig>(json)))));
    }

    [Fact]
    public void A_1_1_config_gets_no_new_fields()
    {
        var c = JsonDefaults.Deserialize<DockConfig>(Samples.SpecConfig)!;
        Assert.True(JsonNode.DeepEquals(JsonNode.Parse(Samples.SpecConfig), JsonNode.Parse(JsonDefaults.Serialize(c))));
        Assert.Null(c.Alerts);
    }

    [Fact]
    public void Changing_a_rule_kind_gives_valid_numbers()
    {
        foreach (var kind in AlertRule.Kinds)
        {
            var r = new AlertRule { Id = "r" };
            r.ResetFor(kind);
            Assert.Empty(ConfigValidator.CheckRule(r));
            Assert.Equal(r.HasThreshold, r.Above is not null);
        }
    }

    [Theory]
    [InlineData("temp", "cpu", 90.0, 5.0, 30, null)]
    [InlineData("temp", "ssd", 90.0, 5.0, 30, ConfigIssueKinds.BadTarget)]
    [InlineData("temp", "cpu", 0.0, 5.0, 30, ConfigIssueKinds.BadAbove)]
    [InlineData("temp", "cpu", 151.0, 5.0, 30, ConfigIssueKinds.BadAbove)]
    [InlineData("temp", "cpu", null, 5.0, 30, ConfigIssueKinds.BadAbove)]
    [InlineData("temp", "cpu", 90.0, 51.0, 30, ConfigIssueKinds.BadHyst)]
    [InlineData("temp", "cpu", 90.0, -1.0, 30, ConfigIssueKinds.BadHyst)]
    [InlineData("temp", "cpu", 90.0, null, 30, null)]
    [InlineData("disk", "C:", 95.0, 1.0, 3600, null)]
    [InlineData("disk", "C:", 95.0, 1.0, 3601, ConfigIssueKinds.BadForSec)]
    [InlineData("disk", @"C:\", 95.0, 1.0, 0, ConfigIssueKinds.BadTarget)]
    [InlineData("server", "site", null, null, 60, null)]
    [InlineData("server", "плохой id", null, null, 60, ConfigIssueKinds.BadTarget)]
    [InlineData("server", "", null, null, 60, ConfigIssueKinds.BadTarget)]
    [InlineData("status", "router", null, null, -1, ConfigIssueKinds.BadForSec)]
    [InlineData("ram", "", 95.0, 5.0, 60, null)]
    [InlineData("fan", "*", 95.0, 5.0, 60, ConfigIssueKinds.BadKind)]
    public void Alert_rules_are_checked(string kind, string target, double? above, double? hyst, int forSec, string? issue)
    {
        var rule = new AlertRule { Id = "r", Kind = kind, Target = target, Above = above, Hyst = hyst, ForSec = forSec };
        Assert.Equal(issue is null ? Array.Empty<string>() : new[] { issue }, ConfigValidator.CheckRule(rule));
    }

    [Fact]
    public void Alert_list_limits()
    {
        var c = new DockConfig { Alerts = new AlertSettings { Quiet = new QuietHours { From = "25:00" } } };
        c.Alerts.Rules.Clear();
        for (int i = 0; i < 31; i++) c.Alerts.Rules.Add(new AlertRule { Id = "r" + Math.Min(i, 29), Kind = "ram", Above = 90 });
        Assert.Equal(new[] { ConfigIssueKinds.BadTime, ConfigIssueKinds.TooMany, ConfigIssueKinds.DuplicateId },
            ConfigValidator.Validate(c).Select(i => i.Kind));
        Assert.All(ConfigValidator.Validate(c), i => Assert.Equal(ConfigIssue.Alerts, i.Section));
    }

    [Fact]
    public void Phone_and_integration_limits()
    {
        var c = new DockConfig
        {
            Phones = { new PhoneEntry { Id = "p", Theme = "pink", Saver = new SaverSettings { AfterMin = 241 }, GuestHide = new List<string> { "nope" } } },
            Games = new GameSettings { Exes = { @"C:\x.exe" } },
            Call = new CallSettings { Ignore = Enumerable.Range(0, 51).Select(i => $"a{i}.exe").ToList() },
            Calendar = new CalendarSettings { Sources = { new CalendarSource { Id = "c", Name = "n" } } },
        };
        Assert.Equal(
            new[] { ConfigIssueKinds.BadExe, ConfigIssueKinds.TooMany, ConfigIssueKinds.NoUrl, ConfigIssueKinds.BadTheme, ConfigIssueKinds.BadSaver, ConfigIssueKinds.BadGuest },
            ConfigValidator.Validate(c).Select(i => i.Kind));
        c.Phones[0] = new PhoneEntry { Id = "p", Saver = new SaverSettings { AfterMin = 1 }, GuestHide = new List<string>(GuestHide.Choices) };
        Assert.DoesNotContain(ConfigValidator.Validate(c), i => i.Section == ConfigIssue.Phones);
    }

    [Theory]
    [InlineData("9:05", "09:05")]
    [InlineData(" 23:59 ", "23:59")]
    [InlineData("24:00", null)]
    [InlineData("7:5", null)]
    [InlineData("-1:00", null)]
    [InlineData("", null)]
    [InlineData(null, null)]
    public void Time_is_normalized(string? text, string? expected) => Assert.Equal(expected, TimeOfDay.Normalize(text));

    [Fact]
    public void Exe_lists_are_parsed()
    {
        Assert.Equal(new[] { "cs2.exe", "dota2.exe", "a.exe" }, ExeNames.Parse("cs2.exe\r\n C:\\Games\\dota2.exe \n\nCS2.EXE, a.exe;"));
        Assert.Empty(ExeNames.Parse(null));
        Assert.False(ExeNames.IsValid("a*.exe"));
        Assert.False(ExeNames.IsValid(" "));
    }
}

public class CalendarLinkTests
{
    private const string Link = "https://calendar.example.com/private-abc123/basic.ics";

    [Fact]
    public void The_link_is_stored_only_encrypted_and_comes_back()
    {
        var s = new CalendarSource { Id = "c1", Name = "Личный" };
        Assert.True(s.SetUrl("  webcal" + Link["https".Length..] + " "));
        string json = JsonDefaults.Serialize(new DockConfig { Calendar = new CalendarSettings { Sources = { s } } });
        Assert.DoesNotContain("private-abc123", json);
        var read = JsonDefaults.Deserialize<DockConfig>(json)!.Calendar!.Sources[0];
        Assert.True(Dpapi.TryUnprotect(read.UrlDpapi, out var back));
        Assert.Equal(Link, back);
        Assert.True(read.HasUrl);

        string? kept = s.UrlDpapi;
        Assert.False(s.SetUrl("http://calendar.example.com/x.ics"));
        Assert.Equal(kept, s.UrlDpapi); // a bad link does not replace the stored one
    }

    [Theory]
    [InlineData("https://host/x.ics", true)]
    [InlineData("webcal://host/x.ics", true)]
    [InlineData("http://host/x.ics", false)]
    [InlineData("ftp://host/x.ics", false)]
    [InlineData("https://user:pass@host/x.ics", false)]
    [InlineData("https://host/a b", false)]
    [InlineData("host/x.ics", false)]
    [InlineData("", false)]
    public void Only_https_links(string text, bool ok) => Assert.Equal(ok, CalendarSource.NormalizeUrl(text) is not null);

    [Theory]
    [InlineData("https://ya.ru", true)]
    [InlineData("http://192.168.1.1/x?y=1", true)]
    [InlineData("ftp://ya.ru", false)]
    [InlineData("javascript:alert(1)", false)]
    [InlineData("ya.ru", false)]
    [InlineData("https://ya.ru/a b", false)]
    public void Qr_link_is_http(string text, bool ok) => Assert.Equal(ok, QrLink.IsValid(text));

    [Fact]
    public void Qr_link_length()
    {
        Assert.True(QrLink.IsValid("https://a.ru/" + new string('x', QrLink.MaxLength - 13)));
        Assert.False(QrLink.IsValid("https://a.ru/" + new string('x', QrLink.MaxLength - 12)));
        Assert.True(QrLink.FitsCode(new string('x', 213)));
        Assert.False(QrLink.FitsCode(new string('ж', 107)));
    }
}

public class AutomationTests
{
    /// <summary>docs/specs 1.2 §5.</summary>
    private const string SpecAuto = """
        {"version": 1, "orientation": "landscape", "grid": {"cols": 8, "rows": 4},
         "screens": [{"id": "s1", "name": "1", "blocks": []}, {"id": "s3", "name": "3", "blocks": []}, {"id": "s4", "name": "4", "blocks": []},
                     {"id": "s5", "name": "5", "blocks": []}, {"id": "s6", "name": "6", "blocks": []}],
         "auto": [
          {"id": "a1", "enabled": true, "screen": "s3", "when": {"kind": "process", "exe": "obs64.exe"}},
          {"id": "a2", "enabled": true, "screen": "s4", "when": {"kind": "time", "from": "09:00", "to": "18:00", "days": [1, 2, 3, 4, 5]}},
          {"id": "a3", "enabled": true, "screen": "s5", "when": {"kind": "call"}},
          {"id": "a4", "enabled": true, "screen": "s1", "when": {"kind": "alert", "level": "bad"}},
          {"id": "a5", "enabled": true, "screen": "s6", "when": {"kind": "game"}}]}
        """;

    private static PanelLayout Layout(params AutoRule[] rules) => new()
    {
        Screens = { new LayoutScreen { Id = "s1", Name = "1" } },
        Auto = rules.ToList(),
    };

    private static AutoRule Rule(AutoWhen when, string id = "a1", string screen = "s1") => new() { Id = id, Screen = screen, When = when };

    [Fact]
    public void Spec_rules_round_trip_and_are_valid()
    {
        var l = JsonDefaults.Deserialize<PanelLayout>(SpecAuto)!;
        Assert.True(JsonNode.DeepEquals(JsonNode.Parse(SpecAuto), JsonNode.Parse(JsonDefaults.Serialize(l))));
        Assert.Empty(LayoutValidator.Validate(l));
        Assert.Equal(new[] { 1, 2, 3, 4, 5 }, l.Auto![1].When.Days!);
        Assert.False(JsonNode.Parse(JsonDefaults.Serialize(new PanelLayout()))!.AsObject().ContainsKey("auto"));
    }

    [Fact]
    public void New_rules_of_every_kind_are_valid_once_the_exe_is_set()
    {
        foreach (var kind in AutoWhen.Kinds)
        {
            var when = AutoWhen.Create(kind);
            if (kind == AutoWhen.KindProcess)
            {
                Assert.Equal(AutoIssueKinds.BadExe, AutoValidator.CheckWhen(when));
                when.Exe = "a.exe";
            }
            Assert.Null(AutoValidator.CheckWhen(when));
        }
    }

    public static TheoryData<AutoWhen, string?> Conditions => new()
    {
        { new AutoWhen { Kind = "process", Exe = @"C:\a.exe" }, AutoIssueKinds.BadExe },
        { new AutoWhen { Kind = "time", From = "22:00", To = "06:00" }, null },
        { new AutoWhen { Kind = "time", From = "9:00", To = "18:00" }, AutoIssueKinds.BadTime },
        { new AutoWhen { Kind = "time", From = "09:00", To = "09:00" }, AutoIssueKinds.BadTime },
        { new AutoWhen { Kind = "time", From = "09:00" }, AutoIssueKinds.BadTime },
        { new AutoWhen { Kind = "time", From = "09:00", To = "10:00", Days = new() { 0 } }, AutoIssueKinds.BadDays },
        { new AutoWhen { Kind = "time", From = "09:00", To = "10:00", Days = new() }, AutoIssueKinds.BadDays },
        { new AutoWhen { Kind = "time", From = "09:00", To = "10:00", Days = new() { 1, 1 } }, AutoIssueKinds.BadDays },
        { new AutoWhen { Kind = "alert", Level = "warn" }, null },
        { new AutoWhen { Kind = "alert" }, AutoIssueKinds.BadLevel },
        { new AutoWhen { Kind = "launch" }, AutoIssueKinds.BadKind },
    };

    [Theory]
    [MemberData(nameof(Conditions))]
    public void Conditions_are_checked(AutoWhen when, string? issue) => Assert.Equal(issue, AutoValidator.CheckWhen(when));

    [Fact]
    public void Layout_with_a_broken_rule_is_not_saved()
    {
        var l = Layout(Rule(new AutoWhen { Kind = "call" }), Rule(new AutoWhen { Kind = "game" }, "a2", "gone"));
        var issue = Assert.Single(LayoutValidator.Validate(l));
        Assert.Equal(IssueKinds.Auto, issue.Kind);
        Assert.Equal(new[] { "a2" }, issue.RuleIds);
        Assert.Empty(issue.BlockIds);

        using var tmp = new TempDir();
        var r = new LocalStore(new EditorPaths(tmp.Path, tmp.Path)).SaveLayout("p1", l);
        Assert.Equal((false, IssueKinds.Auto), (r.Ok, r.Error));
    }

    [Fact]
    public void Count_and_ids()
    {
        var many = Enumerable.Range(0, 21).Select(i => Rule(new AutoWhen { Kind = "call" }, "a" + i)).ToArray();
        Assert.Equal(AutoIssueKinds.TooMany, Assert.Single(AutoValidator.Validate(Layout(many))).Kind);
        Assert.Empty(AutoValidator.Validate(Layout(many[..20])));
        Assert.Equal(AutoIssueKinds.DuplicateId,
            Assert.Single(AutoValidator.Validate(Layout(Rule(new AutoWhen { Kind = "call" }), Rule(new AutoWhen { Kind = "game" })))).Kind);
    }
}

public class BlockOptionsTests
{
    [Fact]
    public void Block_types_have_spec_defaults()
    {
        var expect = new Dictionary<string, (int W, int H, string Opts)>
        {
            ["status"] = (3, 2, """{"ids":[]}"""),
            ["system"] = (3, 1, "{}"),
            ["alerts"] = (3, 2, """{"max":5}"""),
            ["call"] = (4, 2, """{"mic":true,"output":true}"""),
            ["venchik"] = (2, 2, """{"caption":true}"""),
            ["timer"] = (2, 2, """{"mode":"timer","minutes":25,"break":5}"""),
            ["guest"] = (1, 1, "{}"),
            ["calendar"] = (3, 2, """{"days":2,"max":5}"""),
            ["github"] = (3, 2, """{"repos":["Ven4ru/Ven4Docking"]}"""),
            ["youtube"] = (3, 1, """{"channel":""}"""),
            ["game"] = (3, 2, "{}"),
            ["qr"] = (2, 2, """{"text":""}"""),
        };
        foreach (var (id, e) in expect)
        {
            var t = BlockTypes.Find(id)!;
            Assert.Equal((e.W, e.H), (t.DefaultW, t.DefaultH));
            Assert.True(JsonNode.DeepEquals(JsonNode.Parse(e.Opts), t.CreateDefaultOpts()), id);
            Assert.Equal(1, t.Glyph.Length);
        }
        Assert.Equal(29, BlockTypes.All.Count);
        var ram = BlockTypes.Find("ram")!.CreateDefaultOpts();
        Assert.Equal((false, 0, "big"), (ram["top"]!.GetValue<bool>(), ram["minFree"]!.GetValue<int>(), ram["style"]!.GetValue<string>()));
        Assert.True(BlockTypes.Find("media")!.CreateDefaultOpts()["cover"]!.GetValue<bool>());
        Assert.False(BlockTypes.Find("disks")!.CreateDefaultOpts()["showFree"]!.GetValue<bool>());
        Assert.Equal("big", BlockTypes.Find("gpu")!.CreateDefaultOpts()["style"]!.GetValue<string>());
    }

    [Fact]
    public void Defaults_of_every_block_pass_their_own_check()
    {
        foreach (var t in BlockTypes.All)
        {
            var dropped = new List<string>();
            var clean = BlockOptions.Sanitize(t.Id, t.CreateDefaultOpts(), dropped.Add);
            Assert.Empty(dropped);
            Assert.True(JsonNode.DeepEquals(t.CreateDefaultOpts(), clean), t.Id);
        }
    }

    [Theory]
    [InlineData("youtube", "channel", "\"UC1234567890abcdefghij_-\"", true)]
    [InlineData("youtube", "channel", "\"https://youtube.com/x\"", false)]
    [InlineData("calendar", "days", "14", true)]
    [InlineData("calendar", "days", "15", false)]
    [InlineData("calendar", "days", "1.5", false)]
    [InlineData("calendar", "days", "\"3\"", false)]
    [InlineData("cpu", "style", "\"ring\"", true)]
    [InlineData("cpu", "style", "\"url(x)\"", false)]
    [InlineData("media", "cover", "1", false)]
    [InlineData("media", "buttons", "[\"next\",\"eject\"]", false)]
    [InlineData("power", "buttons", "[\"lock\"]", true)]
    [InlineData("status", "ids", "[\"router\",\"a b\"]", false)]
    [InlineData("github", "repos", "[\"a/b\",\"a/c\",\"a/d\",\"a/e\",\"a/f\",\"a/g\"]", false)]
    public void Values_are_checked(string type, string key, string value, bool ok)
    {
        var dropped = new List<string>();
        BlockOptions.Sanitize(type, new JsonObject { [key] = JsonNode.Parse(value) }, dropped.Add);
        Assert.Equal(ok ? Array.Empty<string>() : new[] { key }, dropped);
    }
}

public class AdminClient12Tests
{
    [Fact]
    public async Task Status_files_alerts_calendar_and_qr()
    {
        var h = new StubHandler((req, _) => req.RequestUri!.AbsolutePath switch
        {
            "/admin/status-d" => StubHandler.Json(HttpStatusCode.OK,
                """{"dir":"C:\\x\\status.d","items":[{"id":"router","title":"Роутер","state":"ok","value":"12 мс","ts":1780000000,"ttl":600}],"errors":[{"file":"bad.json","error":"json"}]}"""),
            "/admin/alerts" => StubHandler.Json(HttpStatusCode.OK,
                """{"items":[{"id":"disk:C:","kind":"disk","target":"C:","name":"C:","level":"warn","value":97.2,"limit":95,"since":1780000000.5,"acked":false}]}"""),
            "/admin/calendar/test" => StubHandler.Json(HttpStatusCode.OK, """{"ok":true,"count":12}"""),
            _ => new HttpResponseMessage(HttpStatusCode.OK),
        });
        using var c = AdminClient.Create(18765, () => "k", h);

        var s = await c.GetStatusDAsync();
        Assert.Equal(("router", "ok", "12 мс"), (s.Items[0].Id, s.Items[0].State, s.Items[0].Value));
        Assert.Equal("bad.json", Assert.Single(s.Errors).File);

        var a = Assert.Single((await c.GetAlertsAsync()).Items);
        Assert.Equal(("disk", "warn", 97.2), (a.Kind, a.Level, a.Value));

        var t = await c.TestCalendarAsync("AQAA");
        Assert.Equal((true, 12), (t.Ok, t.Count));
        Assert.Equal("""{"urlDpapi":"AQAA"}""", h.Calls[^1].Body);

        await c.SendQrAsync("https://ya.ru");
        Assert.Equal((HttpMethod.Post, "/admin/qr"), (h.Calls[^1].Request.Method, h.Calls[^1].Request.RequestUri!.AbsolutePath));
        Assert.Equal("""{"text":"https://ya.ru"}""", h.Calls[^1].Body);
    }

    [Fact]
    public async Task Old_agent_and_rejected_automation()
    {
        var h = new StubHandler((req, _) => req.Method == HttpMethod.Put
            ? StubHandler.Json(HttpStatusCode.BadRequest, """{"error":"auto","rules":["a2"]}""")
            : new HttpResponseMessage(HttpStatusCode.NotFound));
        using var c = AdminClient.Create(18765, () => "k", h);
        Assert.True((await Assert.ThrowsAsync<AdminException>(() => c.GetStatusDAsync())).AgentTooOld);
        var r = await c.PutLayoutAsync("p1", LayoutTemplates.Create(LayoutTemplates.AppsOnly));
        Assert.Equal(("auto", "a2"), (r.Error, Assert.Single(r.Blocks!)));
    }
}

/// <summary>Strings.resx (Russian) and Strings.en.resx must not drift apart, and every key used in the editor must exist.</summary>
public class StringsTests
{
    private static string Src(string file) => Path.Combine(AppContext.BaseDirectory, "EditorSrc", file);

    private static Dictionary<string, string> Read(string file) => System.Xml.Linq.XDocument.Load(Src(file)).Root!
        .Elements("data").ToDictionary(e => e.Attribute("name")!.Value, e => e.Element("value")!.Value);

    private static IEnumerable<string> Placeholders(string s) => Regex.Matches(s, @"\{\d+[^}]*\}").Select(m => m.Value).Distinct().Order();

    [Fact]
    public void Both_languages_have_the_same_keys_and_placeholders()
    {
        var ru = Read("Strings.resx");
        var en = Read("Strings.en.resx");
        Assert.Empty(ru.Keys.Except(en.Keys));
        Assert.Empty(en.Keys.Except(ru.Keys));
        Assert.Empty(ru.Where(p => !Placeholders(p.Value).SequenceEqual(Placeholders(en[p.Key]))).Select(p => p.Key));
        Assert.Empty(ru.Concat(en).Where(p => string.IsNullOrWhiteSpace(p.Value)).Select(p => p.Key));
        Assert.Empty(en.Where(p => p.Value.Any(c => c is >= 'А' and <= 'я') && p.Key != "Language_ru").Select(p => p.Key));
    }

    [Fact]
    public void Keys_used_in_the_editor_exist()
    {
        var ru = Read("Strings.resx");
        var missing = new SortedSet<string>();
        foreach (var file in Directory.EnumerateFiles(Path.Combine(AppContext.BaseDirectory, "EditorSrc")))
        {
            string text = File.ReadAllText(file);
            var keys = file.EndsWith(".xaml")
                ? Regex.Matches(text, @"\{l:L ([A-Za-z0-9_-]+)\}")
                : Regex.Matches(text, @"Loc\.[TF]\(""([A-Za-z0-9_-]+)""[,)]");
            foreach (Match m in keys)
                if (!ru.ContainsKey(m.Groups[1].Value)) missing.Add(m.Groups[1].Value);
        }
        Assert.Empty(missing);
    }

    [Fact]
    public void Built_keys_exist()
    {
        var ru = Read("Strings.resx");
        IEnumerable<string> Keys()
        {
            foreach (var t in BlockTypes.All)
            {
                yield return "Block_" + t.Id;
                foreach (var f in BlockOptions.Fields(t.Id).Where(f => f.Shown && f.Kind != OptKind.Ids))
                {
                    yield return $"Opts_{t.Id}_{f.Key}";
                    if (f.Kind == OptKind.Choice)
                        foreach (var c in f.Choices!) yield return $"Opts_{f.Key}_{c}";
                }
            }
            foreach (var b in BlockTypes.MediaButtons) yield return "Media_" + b;
            foreach (var t in PanelThemes.All) yield return "PanelTheme_" + t;
            foreach (var k in AutoWhen.Kinds) yield return "AutoKind_" + k;
            foreach (var k in AutoWhen.Levels) yield return "AutoLevel_" + k;
            foreach (var k in AlertRule.Kinds) yield return "AlertKind_" + k;
            foreach (var g in Core.Sharing.LayoutGallery.Ids)
            {
                yield return "Gallery_" + g;
                yield return "GalleryHint_" + g;
            }
            foreach (var k in Constants(typeof(AutoIssueKinds))) yield return "AutoIssue_" + k;
            foreach (var k in Constants(typeof(ConfigIssueKinds))) yield return "ConfigIssue_" + k;
            foreach (var k in Constants(typeof(Core.Sharing.ImportDrops))) yield return "ImportDrop_" + k;
            foreach (var e in Enum.GetNames<Core.Sharing.ImportError>().Where(e => e != "None")) yield return "ImportError_" + e;
            for (int d = 1; d <= 7; d++) yield return "Day_" + d;
            foreach (var s in new[] { "ok", "warn", "bad", "stale" }) yield return "State_" + s;
        }
        var missing = Keys().Where(k => !ru.ContainsKey(k)).ToList();
        Assert.Empty(missing);
    }

    private static IEnumerable<string> Constants(Type t) => t.GetFields().Where(f => f.IsLiteral).Select(f => (string)f.GetRawConstantValue()!);
}
