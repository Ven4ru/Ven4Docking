using System.Collections.ObjectModel;
using System.Diagnostics;
using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using Ven4Docking.Core.Admin;
using Ven4Docking.Core.Models;
using Ven4Docking.Editor.Services;

namespace Ven4Docking.Editor.ViewModels;

/// <summary>A calendar link. The link itself is never shown again: only «ссылка задана».</summary>
public sealed partial class CalendarSourceItem : ObservableObject
{
    private readonly IntegrationsViewModel _owner;

    public CalendarSourceItem(IntegrationsViewModel owner, CalendarSource model)
    {
        _owner = owner;
        Model = model;
    }

    public CalendarSource Model { get; }

    public string Name
    {
        get => Model.Name;
        set
        {
            string v = value.Trim();
            if (v.Length > CalendarSource.MaxName) v = v[..CalendarSource.MaxName];
            if (v != Model.Name)
            {
                _owner.Session.Checkpoint();
                Model.Name = v;
            }
            OnPropertyChanged();
        }
    }

    public string UrlState => Loc.T(Model.HasUrl ? "Calendar_UrlSet" : "Calendar_UrlNotSet");

    [ObservableProperty] private string _result = "";
    [ObservableProperty] private bool? _resultOk;

    /// <summary>From the input box (on leaving it): only the DPAPI ciphertext is kept, the box is emptied by the view.</summary>
    /// <returns>False when the text is not a usable link and should stay in the box.</returns>
    public bool SetUrl(string text)
    {
        if (string.IsNullOrWhiteSpace(text)) return true;
        if (CalendarSource.NormalizeUrl(text) is null)
        {
            ResultOk = false;
            Result = Loc.T("Calendar_BadUrl");
            return false;
        }
        _owner.Session.Checkpoint();
        Model.SetUrl(text);
        ResultOk = null;
        Result = "";
        OnPropertyChanged(nameof(UrlState));
        return true;
    }
}

public sealed class StatusFileItem
{
    public StatusFileItem(StatusDItem i)
    {
        Title = string.IsNullOrEmpty(i.Title) ? i.Id : i.Title;
        Level = i.State switch { "ok" => true, "bad" => false, "warn" => SetupState.Warning, _ => null };
        string state = i.State is "ok" or "warn" or "bad" or "stale" ? Loc.T("State_" + i.State) : i.State;
        Details = string.Join(" · ", new[] { i.Id, state, i.Value, i.Text }.Where(s => !string.IsNullOrEmpty(s)));
    }

    public StatusFileItem(StatusDError e)
    {
        Title = e.File;
        Level = false;
        Details = Loc.F("StatusD_Error", e.Error);
    }

    public string Title { get; }
    public string Details { get; }
    public object? Level { get; }
    public override string ToString() => Title;
}

/// <summary>«Интеграции» (spec 1.2 §3–§6): calendar links, state files, games, calls and the link for the QR blocks.</summary>
public sealed partial class IntegrationsViewModel : SectionBase
{
    public IntegrationsViewModel(EditorSession session) : base(session) { }

    public override void Rebuild()
    {
        Sources.Clear();
        foreach (var s in Session.Config.Calendar?.Sources ?? new List<CalendarSource>()) Sources.Add(new CalendarSourceItem(this, s));
        foreach (var p in new[] { nameof(BusyOnly), nameof(HasSources), nameof(GameExes), nameof(GamesAuto), nameof(CallIgnore) }) OnPropertyChanged(p);
        Message = "";
    }

    public override void Activated() => _ = LoadStatusAsync();

    private static string Explain(AdminException e) =>
        e.AgentTooOld ? Loc.T("Agent_TooOld12") : e.AgentUnreachable ? Loc.T("Agent_NeededForThis") : e.Message;

    // ---------- calendar ----------

    public ObservableCollection<CalendarSourceItem> Sources { get; } = new();

    [ObservableProperty] private string _message = "";

    public bool HasSources => Sources.Count > 0;

    public bool BusyOnly
    {
        get => Session.Config.Calendar?.BusyOnly ?? false;
        set
        {
            if (value == BusyOnly) return;
            Session.Checkpoint();
            (Session.Config.Calendar ??= new CalendarSettings()).BusyOnly = value;
            OnPropertyChanged();
        }
    }

    [RelayCommand]
    private void AddSource()
    {
        if (Sources.Count >= CalendarSettings.MaxSources)
        {
            Message = Loc.F("Calendar_Max", CalendarSettings.MaxSources);
            return;
        }
        Message = "";
        Session.Checkpoint();
        var cal = Session.Config.Calendar ??= new CalendarSettings();
        int n = 1;
        while (cal.Sources.Any(s => s.Id == "c" + n)) n++;
        var source = new CalendarSource { Id = "c" + n, Name = Loc.F("Calendar_NewName", n) };
        cal.Sources.Add(source);
        Sources.Add(new CalendarSourceItem(this, source));
        OnPropertyChanged(nameof(HasSources));
    }

    [RelayCommand]
    private void DeleteSource(CalendarSourceItem? item)
    {
        if (item is null) return;
        Session.Checkpoint();
        Session.Config.Calendar?.Sources.Remove(item.Model);
        Sources.Remove(item);
        OnPropertyChanged(nameof(HasSources));
    }

    [RelayCommand]
    private async Task TestSource(CalendarSourceItem? item)
    {
        if (item is null) return;
        if (!item.Model.HasUrl)
        {
            item.ResultOk = false;
            item.Result = Loc.T("Calendar_UrlNotSet");
            return;
        }
        item.ResultOk = null;
        item.Result = Loc.T("Calendar_Testing");
        try
        {
            var r = await Session.Admin.TestCalendarAsync(item.Model.UrlDpapi!);
            item.ResultOk = r.Ok;
            item.Result = r.Ok ? Loc.F("Calendar_Ok", r.Count ?? 0) : Loc.F("Calendar_Failed", ExplainCalendar(r.Error));
        }
        catch (AdminException e)
        {
            item.ResultOk = false;
            item.Result = Explain(e);
        }
    }

    /// <summary>The agent answers in Russian (spec 1.2 §8): the known answers are shown in the language of the editor.</summary>
    private static string ExplainCalendar(string? error) => error switch
    {
        null or "" => "?",
        _ when error.Contains("нет связи") => Loc.T("Calendar_ErrNoLink"),
        _ when error.Contains("не календарь") => Loc.T("Calendar_ErrNotCalendar"),
        _ when error.Contains("больш") => Loc.T("Calendar_ErrTooBig"),
        _ when error.Contains("перенаправ") => Loc.T("Calendar_ErrRedirect"),
        _ => error,
    };

    // ---------- state files ----------

    public ObservableCollection<StatusFileItem> StatusFiles { get; } = new();

    [ObservableProperty] private string _statusMessage = "";

    private string? _statusDir;

    /// <summary>The folder of the agent; without it — the one next to config.json.</summary>
    public string StatusDir => _statusDir ?? Path.Combine(Session.Paths.Home, "status.d");

    [RelayCommand]
    private async Task LoadStatusAsync()
    {
        if (!Session.AgentOnline)
        {
            StatusFiles.Clear();
            StatusMessage = Loc.T("StatusD_Offline");
            return;
        }
        try
        {
            var r = await Session.Admin.GetStatusDAsync();
            _statusDir = string.IsNullOrWhiteSpace(r.Dir) ? null : r.Dir;
            OnPropertyChanged(nameof(StatusDir));
            StatusFiles.Clear();
            foreach (var i in r.Items) StatusFiles.Add(new StatusFileItem(i));
            foreach (var e in r.Errors) StatusFiles.Add(new StatusFileItem(e));
            StatusMessage = StatusFiles.Count == 0 ? Loc.T("StatusD_None") : "";
        }
        catch (AdminException e)
        {
            StatusFiles.Clear();
            StatusMessage = Explain(e);
        }
    }

    [RelayCommand]
    private void OpenStatusDir()
    {
        try
        {
            Directory.CreateDirectory(StatusDir);
            Process.Start(new ProcessStartInfo("explorer.exe", $"\"{StatusDir}\"") { UseShellExecute = false });
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or ArgumentException or NotSupportedException)
        {
            StatusMessage = e.Message;
        }
    }

    // ---------- games and calls ----------

    [ObservableProperty] private string _gamesMessage = "";
    [ObservableProperty] private string _callMessage = "";

    public string GameExes
    {
        get => string.Join("\n", Session.Config.Games?.Exes ?? new List<string>());
        set
        {
            GamesMessage = SetExes(value, GameSettings.MaxExes, Session.Config.Games?.Exes, list => (Session.Config.Games ??= new GameSettings()).Exes = list);
            if (GamesMessage.Length == 0) OnPropertyChanged();
        }
    }

    public bool GamesAuto
    {
        get => Session.Config.Games?.Auto ?? true;
        set
        {
            if (value == GamesAuto) return;
            Session.Checkpoint();
            (Session.Config.Games ??= new GameSettings()).Auto = value;
            OnPropertyChanged();
        }
    }

    public string CallIgnore
    {
        get => string.Join("\n", Session.Config.Call?.Ignore ?? new List<string>());
        set
        {
            CallMessage = SetExes(value, CallSettings.MaxIgnore, Session.Config.Call?.Ignore, list => (Session.Config.Call ??= new CallSettings()).Ignore = list);
            if (CallMessage.Length == 0) OnPropertyChanged();
        }
    }

    /// <summary>Empty when the list was taken; otherwise what is wrong (the text stays in the box).</summary>
    private string SetExes(string text, int max, List<string>? current, Action<List<string>> set)
    {
        var list = ExeNames.Parse(text);
        if (list.FirstOrDefault(e => !ExeNames.IsValid(e)) is { } bad) return Loc.F("Opts_BadLine", bad);
        if (list.Count > max) return Loc.F("Opts_TooManyLines", max);
        if (list.SequenceEqual(current ?? new List<string>())) return "";
        Session.Checkpoint();
        set(list);
        return "";
    }

    // ---------- link for the QR blocks ----------

    [ObservableProperty] private string _qrText = "";
    [ObservableProperty] private string _qrMessage = "";
    [ObservableProperty] private bool? _qrOk;

    [RelayCommand]
    private Task SendQr()
    {
        string text = QrText.Trim();
        if (!QrLink.IsValid(text))
        {
            QrOk = false;
            QrMessage = Loc.F("Qr_Bad", QrLink.MaxLength);
            return Task.CompletedTask;
        }
        return SendAsync(text, QrLink.FitsCode(text) ? Loc.T("Qr_Sent") : Loc.T("Qr_SentLong"));
    }

    [RelayCommand]
    private Task ClearQr() => SendAsync("", Loc.T("Qr_Cleared"));

    private async Task SendAsync(string text, string done)
    {
        try
        {
            await Session.Admin.SendQrAsync(text);
            QrOk = true;
            QrMessage = done;
        }
        catch (AdminException e)
        {
            QrOk = false;
            QrMessage = Explain(e);
        }
    }
}
