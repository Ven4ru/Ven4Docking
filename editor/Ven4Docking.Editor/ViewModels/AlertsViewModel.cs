using System.Collections.ObjectModel;
using System.Globalization;
using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using Ven4Docking.Core.Admin;
using Ven4Docking.Core.Models;
using Ven4Docking.Core.Validation;
using Ven4Docking.Editor.Services;

namespace Ven4Docking.Editor.ViewModels;

public sealed partial class AlertRuleItem : ObservableObject
{
    private readonly AlertsViewModel _owner;

    public AlertRuleItem(AlertsViewModel owner, AlertRule model)
    {
        _owner = owner;
        Model = model;
        Check();
    }

    public AlertRule Model { get; }

    public IReadOnlyList<Choice> Kinds { get; } = AlertRule.Kinds.Select(k => new Choice(k, Loc.T("AlertKind_" + k))).ToList();

    /// <summary>What the rule can watch; the stored target stays in the list even when it is not there now.</summary>
    public IReadOnlyList<Choice> Targets
    {
        get
        {
            var list = _owner.TargetsOf(Model.Kind).ToList();
            if (list.All(c => c.Id != Model.Target)) list.Add(new Choice(Model.Target, Model.Target));
            return list;
        }
    }

    public bool HasTarget => Model.Kind != AlertRule.KindRam;
    public bool HasThreshold => Model.HasThreshold;
    public string Unit => Model.Kind == AlertRule.KindTemp ? "°C" : "%";

    [ObservableProperty] private string _problem = "";

    private void Edit(Action change, [System.Runtime.CompilerServices.CallerMemberName] string? prop = null)
    {
        _owner.BeginEdit();
        change();
        OnPropertyChanged(prop);
        Check();
    }

    private void Check() => Problem = string.Join(" ", ConfigValidator.CheckRule(Model).Select(k => Loc.T("ConfigIssue_" + k)));

    public bool Enabled
    {
        get => Model.Enabled;
        set { if (value != Enabled) Edit(() => Model.Enabled = value); }
    }

    public string Kind
    {
        get => Model.Kind;
        set
        {
            if (value is null || value == Kind) return;
            Edit(() => Model.ResetFor(value));
            foreach (var p in new[] { nameof(Targets), nameof(Target), nameof(HasTarget), nameof(HasThreshold), nameof(Unit), nameof(Above), nameof(Hyst), nameof(ForSec) })
                OnPropertyChanged(p);
        }
    }

    public string Target
    {
        get => Model.Target;
        set { if (value is not null && value != Target) Edit(() => Model.Target = value); }
    }

    public string Above
    {
        get => Show(Model.Above);
        set => SetNumber(value, Model.Above, v => Model.Above = v);
    }

    public string Hyst
    {
        get => Show(Model.Hyst);
        set => SetNumber(value, Model.Hyst, v => Model.Hyst = v);
    }

    public string ForSec
    {
        get => Model.ForSec.ToString();
        set => SetNumber(value, Model.ForSec, v => Model.ForSec = (int)Math.Clamp(v, -1, 100_000));
    }

    private static string Show(double? v) => v?.ToString("0.##", CultureInfo.CurrentCulture) ?? "";

    private void SetNumber(string text, double? current, Action<double> set, [System.Runtime.CompilerServices.CallerMemberName] string? prop = null)
    {
        if (double.TryParse(text.Replace(',', '.'), NumberStyles.Float, CultureInfo.InvariantCulture, out double v) && double.IsFinite(v) && v != current)
            Edit(() => set(v), prop);
        OnPropertyChanged(prop);
    }

    public void RefreshTargets()
    {
        OnPropertyChanged(nameof(Targets));
        OnPropertyChanged(nameof(Target));
    }
}

/// <summary>An alert of the agent right now (GET /admin/alerts).</summary>
public sealed class AlertNowItem
{
    public AlertNowItem(AlertItem a)
    {
        IsBad = a.Level == "bad";
        Title = string.IsNullOrEmpty(a.Name) ? a.Target ?? a.Id : a.Name;
        var parts = new List<string> { Loc.T("AlertKind_" + (AlertRule.Kinds.Contains(a.Kind) ? a.Kind : AlertRule.KindStatus)) };
        if (a.Value is { } v) parts.Add(a.Limit is { } l ? $"{v:0.#} > {l:0.#}" : $"{v:0.#}");
        if (!string.IsNullOrEmpty(a.Text)) parts.Add(a.Text);
        if (a.Since is { } s and > 0 and < 253_402_300_799) parts.Add(Loc.F("Alerts_Since", DateTimeOffset.FromUnixTimeMilliseconds((long)(s * 1000)).ToLocalTime().ToString("g")));
        if (a.Acked) parts.Add(Loc.T("Alerts_Acked"));
        Details = string.Join(" · ", parts);
    }

    public bool IsBad { get; }

    /// <summary>For the state colour: red for «bad», yellow for «warn».</summary>
    public object Level => IsBad ? false : SetupState.Warning;

    public string Title { get; }
    public string Details { get; }
    public override string ToString() => Title;
}

/// <summary>«Тревоги» (spec 1.2 §4, §7): on/off, flash, sound, quiet hours and the rules.</summary>
public sealed partial class AlertsViewModel : SectionBase
{
    private IReadOnlyList<StatusDItem> _statusItems = Array.Empty<StatusDItem>();

    public AlertsViewModel(EditorSession session) : base(session) { }

    public ObservableCollection<AlertRuleItem> Rules { get; } = new();
    public ObservableCollection<AlertNowItem> Now { get; } = new();

    [ObservableProperty] private string _message = "";
    [ObservableProperty] private string _nowMessage = "";

    public bool HasRules => Rules.Count > 0;

    private AlertSettings Settings => Session.Config.Alerts ?? new AlertSettings();

    /// <summary>
    /// Undo step + the settings in the config. The first edit writes the defaults out, so the shown rules are attached
    /// to the config before the change.
    /// </summary>
    public AlertSettings BeginEdit()
    {
        Session.Checkpoint();
        return Session.Config.Alerts ??= new AlertSettings { Rules = Rules.Select(r => r.Model).ToList() };
    }

    private void Edit(Action<AlertSettings> change, [System.Runtime.CompilerServices.CallerMemberName] string? prop = null)
    {
        change(BeginEdit());
        OnPropertyChanged(prop);
    }

    public bool Enabled { get => Settings.Enabled; set => Edit(a => a.Enabled = value); }
    public bool Flash { get => Settings.Flash; set => Edit(a => a.Flash = value); }
    public bool Sound { get => Settings.Sound; set => Edit(a => a.Sound = value); }

    public bool QuietOn
    {
        get => Settings.Quiet is not null;
        set
        {
            if (value == QuietOn) return;
            Edit(a => a.Quiet = value ? new QuietHours() : null);
            OnPropertyChanged(nameof(QuietFrom));
            OnPropertyChanged(nameof(QuietTo));
        }
    }

    public string QuietFrom
    {
        get => (Settings.Quiet ?? new QuietHours()).From;
        set => SetQuiet(value, QuietFrom, (q, v) => q.From = v);
    }

    public string QuietTo
    {
        get => (Settings.Quiet ?? new QuietHours()).To;
        set => SetQuiet(value, QuietTo, (q, v) => q.To = v);
    }

    private void SetQuiet(string text, string current, Action<QuietHours, string> set, [System.Runtime.CompilerServices.CallerMemberName] string? prop = null)
    {
        if (TimeOfDay.Normalize(text) is { } v)
        {
            Message = "";
            if (v != current) Edit(a => set(a.Quiet ??= new QuietHours(), v), prop);
        }
        else Message = Loc.T("ConfigIssue_badTime");
        OnPropertyChanged(prop);
    }

    public IEnumerable<Choice> TargetsOf(string kind)
    {
        switch (kind)
        {
            case AlertRule.KindTemp:
                yield return new Choice("cpu", Loc.T("Block_cpu"));
                yield return new Choice("gpu", Loc.T("Block_gpu"));
                break;
            case AlertRule.KindDisk:
                yield return new Choice(AlertRule.AnyTarget, Loc.T("AlertTarget_disk"));
                foreach (var d in Environment.GetLogicalDrives()) yield return new Choice(d[..2], d[..2]);
                break;
            case AlertRule.KindServer:
                yield return new Choice(AlertRule.AnyTarget, Loc.T("AlertTarget_server"));
                foreach (var s in Session.Config.Servers) yield return new Choice(s.Id, string.IsNullOrEmpty(s.Name) ? s.Id : s.Name);
                break;
            case AlertRule.KindStatus:
                yield return new Choice(AlertRule.AnyTarget, Loc.T("AlertTarget_status"));
                foreach (var i in _statusItems) yield return new Choice(i.Id, string.IsNullOrEmpty(i.Title) ? i.Id : i.Title);
                break;
        }
    }

    public override void Rebuild()
    {
        Rules.Clear();
        foreach (var r in Settings.Rules) Rules.Add(new AlertRuleItem(this, r));
        foreach (var p in new[] { nameof(Enabled), nameof(Flash), nameof(Sound), nameof(QuietOn), nameof(QuietFrom), nameof(QuietTo), nameof(HasRules) })
            OnPropertyChanged(p);
        Message = "";
    }

    public override void Activated()
    {
        foreach (var r in Rules) r.RefreshTargets();
        _ = LoadNowAsync();
    }

    [RelayCommand]
    private async Task LoadNowAsync()
    {
        if (!Session.AgentOnline)
        {
            Now.Clear();
            NowMessage = Loc.T("Agent_NeededForThis");
            return;
        }
        try
        {
            var alerts = await Session.Admin.GetAlertsAsync();
            Now.Clear();
            foreach (var a in alerts.Items) Now.Add(new AlertNowItem(a));
            NowMessage = Now.Count == 0 ? Loc.T("Alerts_NowNone") : "";
            _statusItems = (await Session.Admin.GetStatusDAsync()).Items;
            foreach (var r in Rules.Where(r => r.Kind == AlertRule.KindStatus)) r.RefreshTargets();
        }
        catch (AdminException e)
        {
            NowMessage = e.AgentTooOld ? Loc.T("Agent_TooOld12") : e.AgentUnreachable ? Loc.T("Agent_NeededForThis") : e.Message;
        }
    }

    [RelayCommand]
    private void AddRule()
    {
        if (Rules.Count >= AlertSettings.MaxRules)
        {
            Message = Loc.F("Alerts_Max", AlertSettings.MaxRules);
            return;
        }
        var a = BeginEdit();
        int n = 1;
        while (a.Rules.Any(r => r.Id == "r" + n)) n++;
        var rule = new AlertRule { Id = "r" + n };
        rule.ResetFor(AlertRule.KindDisk);
        a.Rules.Add(rule);
        Rules.Add(new AlertRuleItem(this, rule));
        OnPropertyChanged(nameof(HasRules));
    }

    [RelayCommand]
    private void DeleteRule(AlertRuleItem? item)
    {
        if (item is null) return;
        BeginEdit().Rules.Remove(item.Model);
        Rules.Remove(item);
        OnPropertyChanged(nameof(HasRules));
    }

    /// <summary>Back to the rules of the agent: the field leaves config.json.</summary>
    [RelayCommand]
    private void ResetDefaults()
    {
        if (Session.Config.Alerts is null) return;
        Session.Checkpoint();
        Session.Config.Alerts = null;
        Rebuild();
    }
}
