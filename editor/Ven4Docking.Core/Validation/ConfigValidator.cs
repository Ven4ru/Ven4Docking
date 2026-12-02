using Ven4Docking.Core.Models;

namespace Ven4Docking.Core.Validation;

public static class ConfigIssueKinds
{
    public const string BadId = "badId";
    public const string DuplicateId = "duplicateId";
    public const string TooMany = "tooMany";
    public const string BadKind = "badKind";
    public const string BadTarget = "badTarget";
    public const string BadAbove = "badAbove";
    public const string BadHyst = "badHyst";
    public const string BadForSec = "badForSec";
    public const string BadTime = "badTime";
    public const string BadExe = "badExe";
    public const string BadName = "badName";
    public const string NoUrl = "noUrl";
    public const string BadTheme = "badTheme";
    public const string BadSaver = "badSaver";
    public const string BadGuest = "badGuest";
    public const string BadCamera = "badCamera";
}

/// <summary>A problem of one 1.2 setting. <see cref="Section"/> is the editor section that shows it.</summary>
public sealed record ConfigIssue(string Section, string Kind, string Id)
{
    public const string Alerts = "Alerts";
    public const string Integrations = "Integrations";
    public const string Phones = "Phones";
    public const string Camera = "Camera";
}

/// <summary>Limits of the 1.2 config fields (spec 1.2 §4): checked before saving, so the section can point at the line.</summary>
public static class ConfigValidator
{
    public static IReadOnlyList<ConfigIssue> Validate(DockConfig config)
    {
        var issues = new List<ConfigIssue>();
        if (config.Alerts is { } a) CheckAlerts(a, issues);
        if (config.Games is { } g) CheckExes(g.Exes, GameSettings.MaxExes, "games", issues);
        if (config.Call is { } c) CheckExes(c.Ignore, CallSettings.MaxIgnore, "call", issues);
        if (config.Calendar is { } cal) CheckCalendar(cal, issues);
        foreach (var p in config.Phones) CheckPhone(p, issues);
        if (config.Camera is { } cam) CheckCamera(cam, issues);
        return issues;
    }

    private static void CheckAlerts(AlertSettings a, List<ConfigIssue> issues)
    {
        void Add(string kind, string id) => issues.Add(new ConfigIssue(ConfigIssue.Alerts, kind, id));
        if (a.Quiet is { } q && (!TimeOfDay.IsValid(q.From) || !TimeOfDay.IsValid(q.To) || q.From == q.To)) Add(ConfigIssueKinds.BadTime, "quiet");
        if (a.Rules.Count > AlertSettings.MaxRules) Add(ConfigIssueKinds.TooMany, "rules");
        var ids = new HashSet<string>(StringComparer.Ordinal);
        foreach (var r in a.Rules)
        {
            if (!ActionValidator.IsValidId(r.Id)) Add(ConfigIssueKinds.BadId, r.Id);
            else if (!ids.Add(r.Id)) Add(ConfigIssueKinds.DuplicateId, r.Id);
            foreach (var kind in CheckRule(r)) Add(kind, r.Id);
        }
    }

    public static IEnumerable<string> CheckRule(AlertRule r)
    {
        if (!AlertRule.Kinds.Contains(r.Kind))
        {
            yield return ConfigIssueKinds.BadKind;
            yield break;
        }
        if (!IsValidTarget(r.Kind, r.Target)) yield return ConfigIssueKinds.BadTarget;
        if (r.HasThreshold && !(r.Above >= AlertRule.MinAbove && r.Above <= AlertRule.MaxAbove)) yield return ConfigIssueKinds.BadAbove;
        if (r.HasThreshold && r.Hyst is { } h && !(h >= AlertRule.MinHyst && h <= AlertRule.MaxHyst)) yield return ConfigIssueKinds.BadHyst;
        if (r.ForSec is < AlertRule.MinForSec or > AlertRule.MaxForSec) yield return ConfigIssueKinds.BadForSec;
    }

    public static bool IsValidTarget(string kind, string? target)
    {
        string t = target ?? "";
        return kind switch
        {
            AlertRule.KindTemp => t is AlertRule.AnyTarget or "cpu" or "gpu",
            AlertRule.KindDisk => t == AlertRule.AnyTarget || (t.Length == 2 && char.IsAsciiLetter(t[0]) && t[1] == ':'),
            AlertRule.KindRam => t is "" or AlertRule.AnyTarget,
            _ => t == AlertRule.AnyTarget || ActionValidator.IsValidId(t),
        };
    }

    private static void CheckExes(List<string> exes, int max, string id, List<ConfigIssue> issues)
    {
        if (exes.Count > max) issues.Add(new ConfigIssue(ConfigIssue.Integrations, ConfigIssueKinds.TooMany, id));
        if (exes.Any(e => !ExeNames.IsValid(e))) issues.Add(new ConfigIssue(ConfigIssue.Integrations, ConfigIssueKinds.BadExe, id));
    }

    private static void CheckCalendar(CalendarSettings cal, List<ConfigIssue> issues)
    {
        void Add(string kind, string id) => issues.Add(new ConfigIssue(ConfigIssue.Integrations, kind, id));
        if (cal.Sources.Count > CalendarSettings.MaxSources) Add(ConfigIssueKinds.TooMany, "calendar");
        var ids = new HashSet<string>(StringComparer.Ordinal);
        foreach (var s in cal.Sources)
        {
            if (!ActionValidator.IsValidId(s.Id)) Add(ConfigIssueKinds.BadId, s.Id);
            else if (!ids.Add(s.Id)) Add(ConfigIssueKinds.DuplicateId, s.Id);
            if (s.Name.Length > CalendarSource.MaxName || !UnsafeText.IsPlain(s.Name)) Add(ConfigIssueKinds.BadName, s.Id);
            if (!s.HasUrl) Add(ConfigIssueKinds.NoUrl, s.Id);
        }
    }

    private static void CheckCamera(CameraSettings cam, List<ConfigIssue> issues)
    {
        if (!CameraSettings.IsValidQuality(cam.Quality)) issues.Add(new ConfigIssue(ConfigIssue.Camera, ConfigIssueKinds.BadCamera, "quality"));
        if (!CameraSettings.IsValidCamera(cam.Camera)) issues.Add(new ConfigIssue(ConfigIssue.Camera, ConfigIssueKinds.BadCamera, "camera"));
        if (cam.Phones.Any(p => !ActionValidator.IsValidId(p))) issues.Add(new ConfigIssue(ConfigIssue.Camera, ConfigIssueKinds.BadCamera, "phones"));
    }

    private static void CheckPhone(PhoneEntry p, List<ConfigIssue> issues)
    {
        void Add(string kind) => issues.Add(new ConfigIssue(ConfigIssue.Phones, kind, p.Id));
        if (p.Theme is not null && !PanelThemes.IsKnown(p.Theme)) Add(ConfigIssueKinds.BadTheme);
        if (p.Saver?.AfterMin is < SaverSettings.MinAfter or > SaverSettings.MaxAfter) Add(ConfigIssueKinds.BadSaver);
        if (p.GuestHide is { } g && g.Any(t => BlockTypes.Find(t) is null)) Add(ConfigIssueKinds.BadGuest);
    }
}
