using System.Collections.ObjectModel;
using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using Ven4Docking.Core.Models;
using Ven4Docking.Core.Validation;
using Ven4Docking.Editor.Services;

namespace Ven4Docking.Editor.ViewModels;

/// <summary>A line of «Автоматика»: when → which screen.</summary>
public sealed partial class AutoRuleItem : ObservableObject
{
    private readonly ScreensViewModel _owner;

    public AutoRuleItem(ScreensViewModel owner, AutoRule model)
    {
        _owner = owner;
        Model = model;
        FillDays();
    }

    public AutoRule Model { get; }

    public IReadOnlyList<Choice> Kinds { get; } = AutoWhen.Kinds.Select(k => new Choice(k, Loc.T("AutoKind_" + k))).ToList();
    public IReadOnlyList<Choice> Levels { get; } = AutoWhen.Levels.Select(k => new Choice(k, Loc.T("AutoLevel_" + k))).ToList();
    public ObservableCollection<CheckItem> Days { get; } = new();

    /// <summary>Screens by name; the one the rule points at stays in the list even when it is gone.</summary>
    public IReadOnlyList<Choice> ScreenChoices
    {
        get
        {
            var list = _owner.Session.Layout.Screens.Select(s => new Choice(s.Id, s.Name)).ToList();
            if (list.All(c => c.Id != Model.Screen)) list.Add(new Choice(Model.Screen, Loc.T("Auto_NoScreen")));
            return list;
        }
    }

    public bool IsProcess => Model.When.Kind == AutoWhen.KindProcess;
    public bool IsTime => Model.When.Kind == AutoWhen.KindTime;
    public bool IsAlert => Model.When.Kind == AutoWhen.KindAlert;

    [ObservableProperty] private string _problem = "";

    private void Edit(Action change, [System.Runtime.CompilerServices.CallerMemberName] string? prop = null)
    {
        _owner.Session.Checkpoint();
        change();
        OnPropertyChanged(prop);
        _owner.Session.NotifyLayoutChanged();
    }

    public bool Enabled
    {
        get => Model.Enabled;
        set { if (value != Enabled) Edit(() => Model.Enabled = value); }
    }

    public string Kind
    {
        get => Model.When.Kind;
        set
        {
            if (value is null || value == Kind) return;
            Edit(() => Model.When = AutoWhen.Create(value));
            FillDays();
            foreach (var p in new[] { nameof(IsProcess), nameof(IsTime), nameof(IsAlert), nameof(Exe), nameof(From), nameof(To), nameof(Level) })
                OnPropertyChanged(p);
        }
    }

    public string Exe
    {
        get => Model.When.Exe ?? "";
        set
        {
            string v = LayoutScreen.NormalizeForApp(value) ?? "";
            if (v != Exe) Edit(() => Model.When.Exe = v);
            OnPropertyChanged();
        }
    }

    public string From
    {
        get => Model.When.From ?? "";
        set { if (value != From) Edit(() => Model.When.From = TimeOfDay.Normalize(value) ?? value); }
    }

    public string To
    {
        get => Model.When.To ?? "";
        set { if (value != To) Edit(() => Model.When.To = TimeOfDay.Normalize(value) ?? value); }
    }

    public string Level
    {
        get => Model.When.Level ?? AutoWhen.LevelBad;
        set { if (value is not null && value != Level) Edit(() => Model.When.Level = value); }
    }

    public string Screen
    {
        get => Model.Screen;
        set { if (value is not null && value != Screen) Edit(() => Model.Screen = value); }
    }

    private void FillDays()
    {
        Days.Clear();
        for (int d = 1; d <= 7; d++)
        {
            int day = d;
            Days.Add(new CheckItem(d.ToString(), Loc.T("Day_" + d), Model.When.Days?.Contains(day) ?? true, _ => WriteDays()));
        }
    }

    /// <summary>All seven days are stored as «no list».</summary>
    private void WriteDays()
    {
        var days = Days.Where(d => d.IsChecked).Select(d => int.Parse(d.Id)).ToList();
        Edit(() => Model.When.Days = days.Count == 7 ? null : days, nameof(Days));
    }

    private string _screensKey = "";

    /// <summary>Only when the screens really changed: replacing the list in the middle of a choice would reset it.</summary>
    public void RefreshScreens()
    {
        string key = string.Join('|', _owner.Session.Layout.Screens.Select(s => s.Id + " " + s.Name));
        if (key == _screensKey) return;
        _screensKey = key;
        OnPropertyChanged(nameof(ScreenChoices));
        OnPropertyChanged(nameof(Screen));
    }
}

// «Автоматика»: the rules of the layout in priority order.
public sealed partial class ScreensViewModel
{
    public ObservableCollection<AutoRuleItem> AutoRules { get; } = new();

    public string AutoTitle => Loc.F("Auto_TitleCount", Session.Layout.Auto?.Count ?? 0);

    private void RebuildAuto()
    {
        AutoRules.Clear();
        foreach (var r in Session.Layout.Auto ?? new List<AutoRule>()) AutoRules.Add(new AutoRuleItem(this, r));
        OnPropertyChanged(nameof(AutoTitle));
    }

    private void ShowAutoProblems()
    {
        var issues = AutoValidator.Validate(Session.Layout).ToLookup(i => i.RuleId);
        foreach (var r in AutoRules)
            r.Problem = string.Join(" ", issues[r.Model.Id].Select(i => Loc.T("AutoIssue_" + i.Kind)).Distinct());
    }

    private string DescribeAutoIssue(LayoutIssue issue) => Loc.F("Issue_Auto",
        string.Join(", ", issue.RuleIds.Select(id => AutoRules.ToList().FindIndex(r => r.Model.Id == id) + 1)));

    [RelayCommand]
    private void AddAutoRule()
    {
        var rules = Session.Layout.Auto ?? new List<AutoRule>();
        if (rules.Count >= AutoRule.MaxRules)
        {
            Message = Loc.F("Auto_Max", AutoRule.MaxRules);
            return;
        }
        Session.Checkpoint();
        Session.Layout.Auto = rules;
        int n = 1;
        while (rules.Any(r => r.Id == "a" + n)) n++;
        var rule = new AutoRule
        {
            Id = "a" + n,
            Screen = SelectedScreen?.Model.Id ?? Session.Layout.Screens.FirstOrDefault()?.Id ?? "",
            When = AutoWhen.Create(AutoWhen.KindCall),
        };
        rules.Add(rule);
        AutoRules.Add(new AutoRuleItem(this, rule));
        AutoListChanged();
    }

    [RelayCommand]
    private void DeleteAutoRule(AutoRuleItem? item)
    {
        if (item is null || Session.Layout.Auto is not { } rules) return;
        Session.Checkpoint();
        rules.Remove(item.Model);
        if (rules.Count == 0) Session.Layout.Auto = null;
        AutoRules.Remove(item);
        AutoListChanged();
    }

    [RelayCommand]
    private void AutoRuleUp(AutoRuleItem? item) => MoveAutoRule(item, -1);

    [RelayCommand]
    private void AutoRuleDown(AutoRuleItem? item) => MoveAutoRule(item, +1);

    private void MoveAutoRule(AutoRuleItem? item, int delta)
    {
        if (item is null || Session.Layout.Auto is not { } rules) return;
        int i = AutoRules.IndexOf(item), j = i + delta;
        if (i < 0 || j < 0 || j >= rules.Count) return;
        Session.Checkpoint();
        rules.RemoveAt(i);
        rules.Insert(j, item.Model);
        AutoRules.Move(i, j);
        AutoListChanged();
    }

    private void AutoListChanged()
    {
        OnPropertyChanged(nameof(AutoTitle));
        Session.NotifyLayoutChanged();
    }

    /// <summary>A deleted screen takes its rules with it (one undo step with the deletion).</summary>
    private void RemoveAutoRulesOf(string screenId)
    {
        if (Session.Layout.Auto is not { } rules || rules.RemoveAll(r => r.Screen == screenId) == 0) return;
        if (rules.Count == 0) Session.Layout.Auto = null;
        RebuildAuto();
    }
}
