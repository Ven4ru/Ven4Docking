using Ven4Docking.Core.Models;

namespace Ven4Docking.Core.Validation;

public static class AutoIssueKinds
{
    public const string BadId = "badId";
    public const string DuplicateId = "duplicateId";
    public const string TooMany = "tooMany";
    public const string BadScreen = "badScreen";
    public const string BadKind = "badKind";
    public const string BadExe = "badExe";
    public const string BadTime = "badTime";
    public const string BadDays = "badDays";
    public const string BadLevel = "badLevel";
}

public sealed record AutoIssue(string RuleId, string Kind);

/// <summary>Rules of «Автоматика» (spec 1.2 §5): up to 20, an existing screen, a known condition.</summary>
public static class AutoValidator
{
    public static IReadOnlyList<AutoIssue> Validate(PanelLayout layout)
    {
        var issues = new List<AutoIssue>();
        if (layout.Auto is null) return issues;
        var screens = layout.Screens.Select(s => s.Id).ToHashSet(StringComparer.Ordinal);
        var ids = new HashSet<string>(StringComparer.Ordinal);
        int n = 0;
        foreach (var r in layout.Auto)
        {
            if (++n > AutoRule.MaxRules) issues.Add(new AutoIssue(r.Id, AutoIssueKinds.TooMany));
            if (!ActionValidator.IsValidId(r.Id)) issues.Add(new AutoIssue(r.Id, AutoIssueKinds.BadId));
            else if (!ids.Add(r.Id)) issues.Add(new AutoIssue(r.Id, AutoIssueKinds.DuplicateId));
            if (!screens.Contains(r.Screen)) issues.Add(new AutoIssue(r.Id, AutoIssueKinds.BadScreen));
            if (CheckWhen(r.When) is { } kind) issues.Add(new AutoIssue(r.Id, kind));
        }
        return issues;
    }

    /// <summary>Null when the condition is fine.</summary>
    public static string? CheckWhen(AutoWhen? w)
    {
        switch (w?.Kind)
        {
            case AutoWhen.KindProcess:
                return ExeNames.IsValid(w.Exe) ? null : AutoIssueKinds.BadExe;
            case AutoWhen.KindTime:
                if (!TimeOfDay.IsValid(w.From) || !TimeOfDay.IsValid(w.To) || w.From == w.To) return AutoIssueKinds.BadTime;
                return w.Days is null || (w.Days.Count is > 0 and <= 7 && w.Days.All(d => d is >= 1 and <= 7) && w.Days.Distinct().Count() == w.Days.Count)
                    ? null : AutoIssueKinds.BadDays;
            case AutoWhen.KindAlert:
                return w.Level is AutoWhen.LevelWarn or AutoWhen.LevelBad ? null : AutoIssueKinds.BadLevel;
            case AutoWhen.KindCall:
            case AutoWhen.KindGame:
                return null;
            default:
                return AutoIssueKinds.BadKind;
        }
    }

    public static IReadOnlyList<string> BadRules(PanelLayout layout) =>
        Validate(layout).Select(i => i.RuleId).Distinct(StringComparer.Ordinal).ToList();
}
