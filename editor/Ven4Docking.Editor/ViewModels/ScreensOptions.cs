using System.Collections.ObjectModel;
using System.Text.Json;
using System.Text.Json.Nodes;
using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using Ven4Docking.Core.Admin;
using Ven4Docking.Core.Models;
using Ven4Docking.Editor.Services;

namespace Ven4Docking.Editor.ViewModels;

/// <summary>One option of the selected block with its control: a checkbox, a number, a text, a list or a choice.</summary>
public sealed partial class OptItem : ObservableObject
{
    private readonly ScreensViewModel _owner;
    private readonly BlockItem _block;
    private readonly OptField _field;

    public OptItem(ScreensViewModel owner, BlockItem block, OptField field)
    {
        _owner = owner;
        _block = block;
        _field = field;
        Title = Loc.T($"Opts_{block.Type}_{field.Key}");
        Choices = (field.Choices ?? Array.Empty<string>()).Select(c => new Choice(c, Loc.T($"Opts_{field.Key}_{c}"))).ToList();
    }

    public string Title { get; }
    public string Key => _field.Key;
    public IReadOnlyList<Choice> Choices { get; }

    public bool IsFlag => _field.Kind == OptKind.Flag;
    public bool IsNumber => _field.Kind == OptKind.Number;
    public bool IsText => _field.Kind == OptKind.Text;
    public bool IsLines => _field.Kind == OptKind.Lines;
    public bool IsChoice => _field.Kind == OptKind.Choice;

    /// <summary>Why the typed value was not taken; empty when it is fine.</summary>
    [ObservableProperty] private string _error = "";

    private JsonNode? Node => ScreensViewModel.GetOpt(_block, Key);

    public bool Flag
    {
        get => BlockOptions.ReadFlag(Node) ?? false;
        set
        {
            if (value != Flag) _owner.SetOpt(_block, Key, value);
            OnPropertyChanged();
        }
    }

    public string Number
    {
        get => BlockOptions.ReadNumber(Node)?.ToString("0.##") ?? "";
        set
        {
            if (int.TryParse(value, out int n) && n >= _field.Min && n <= _field.Max)
            {
                Error = "";
                if (BlockOptions.ReadNumber(Node) != n) _owner.SetOpt(_block, Key, n);
            }
            else Error = Loc.F("Opts_BadNumber", _field.Min, _field.Max);
            OnPropertyChanged();
        }
    }

    public string Text
    {
        get => BlockOptions.ReadText(Node) ?? "";
        set
        {
            string v = value.Trim();
            if (_field.IsValidText(v))
            {
                Error = "";
                if (v != Text) _owner.SetOpt(_block, Key, v);
            }
            else Error = Loc.T("Opts_BadText");
            OnPropertyChanged();
        }
    }

    public string Lines
    {
        get => string.Join("\n", (Node as JsonArray ?? new JsonArray()).Select(n => n?.ToString() ?? ""));
        set
        {
            var items = value.Split(new[] { '\n', '\r', ',', ';' }, StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries)
                .Distinct(StringComparer.Ordinal).ToList();
            var bad = items.Where(i => !_field.IsValidText(i)).ToList();
            if (bad.Count > 0) Error = Loc.F("Opts_BadLine", bad[0]);
            else if (items.Count > _field.MaxItems) Error = Loc.F("Opts_TooManyLines", _field.MaxItems);
            else
            {
                Error = "";
                if (string.Join("\n", items) != Lines)
                    _owner.SetOpt(_block, Key, new JsonArray(items.Select(i => (JsonNode?)JsonValue.Create(i)).ToArray()));
                OnPropertyChanged();
            }
        }
    }

    public string Choice
    {
        get => BlockOptions.ReadText(Node) is { } v && Choices.Any(c => c.Id == v) ? v : Choices.FirstOrDefault()?.Id ?? "";
        set
        {
            if (value is not null && value != Choice) _owner.SetOpt(_block, Key, value);
            OnPropertyChanged();
        }
    }
}

// Options of the selected block: controls built from BlockOptions, the id lists and the JSON text.
public sealed partial class ScreensViewModel
{
    /// <summary>Options with their own control; the id lists are <see cref="OptionChoices"/>.</summary>
    public ObservableCollection<OptItem> OptionFields { get; } = new();

    public ObservableCollection<CheckItem> OptionChoices { get; } = new();

    public string OptionChoicesTitle => SelectedBlock?.Type switch
    {
        BlockTypes.Apps => Loc.T("Opts_Apps"),
        BlockTypes.Servers => Loc.T("Opts_Servers"),
        BlockTypes.Ai => Loc.T("Opts_Sources"),
        BlockTypes.Media => Loc.T("Opts_Buttons"),
        BlockTypes.Power => Loc.T("Opts_PowerButtons"),
        BlockTypes.Keys => Loc.T("Opts_Actions"),
        _ => "",
    };

    /// <summary>A note under the options (what the block needs to work).</summary>
    public string OptionsHint => SelectedBlock?.Type switch
    {
        BlockTypes.Power => Loc.T("Opts_PowerHint"),
        BlockTypes.Keys => Loc.T("Opts_KeysHint"),
        BlockTypes.Obs => Loc.T("Opts_ObsHint"),
        BlockTypes.Notify => Loc.T("Opts_NotifyHint"),
        BlockTypes.Status => _statusIds.Length > 0 ? Loc.F("Opts_StatusNow", _statusIds) : Loc.T("Opts_StatusHint"),
        BlockTypes.Alerts => Loc.T("Opts_AlertsHint"),
        BlockTypes.Call => Loc.T("Opts_CallHint"),
        BlockTypes.Timer => Loc.T("Opts_TimerHint"),
        BlockTypes.Guest => Loc.T("Opts_GuestHint"),
        BlockTypes.Calendar => Loc.T("Opts_CalendarHint"),
        BlockTypes.Github => Loc.T("Opts_GithubHint"),
        BlockTypes.Youtube => Loc.T("Opts_YoutubeHint"),
        BlockTypes.Game => Loc.T("Opts_GameHint"),
        BlockTypes.Qr => Loc.T("Opts_QrHint"),
        _ => "",
    };

    private string _statusIds = "";

    private async Task LoadStatusIdsAsync()
    {
        if (!Session.AgentOnline) return;
        try
        {
            _statusIds = string.Join(", ", (await Session.Admin.GetStatusDAsync()).Items.Select(i => i.Id));
            OnPropertyChanged(nameof(OptionsHint));
        }
        catch (AdminException) { /* only a hint */ }
    }

    /// <summary>Blocks made by older versions have no new options: the value the panel uses then.</summary>
    internal static JsonNode? GetOpt(BlockItem block, string key) =>
        block.Model.Opts[key] ?? BlockTypes.Find(block.Type)?.CreateDefaultOpts()[key];

    /// <summary>
    /// The block is named, not taken from the selection: a text box writes its value when it loses focus, and that can
    /// happen because another block was selected.
    /// </summary>
    internal void SetOpt(BlockItem block, string key, JsonNode? value)
    {
        if (!Screens.Any(s => s.Blocks.Contains(block))) return;
        Session.Checkpoint();
        var opts = block.Model.Opts;
        opts[key] = value;
        // The panel of 1.0–1.1 reads h12, the editor has always written h24: keep both.
        if (block.Type == BlockTypes.Clock && key == "h24") opts["h12"] = BlockOptions.ReadFlag(opts["h24"]) == false;
        ShowOptsText();
        Session.NotifyLayoutChanged();
    }

    private void ShowOptsText() =>
        OptsText = SelectedBlock?.Model.Opts.ToJsonString(new JsonSerializerOptions(JsonDefaults.Options)) ?? "";

    private void LoadOptions()
    {
        OptionFields.Clear();
        OptionChoices.Clear();
        OptsError = "";
        ShowOptsText();
        var b = SelectedBlock;
        if (b is null) return;

        foreach (var f in BlockOptions.Fields(b.Type).Where(f => f.Shown && f.Kind != OptKind.Ids))
            OptionFields.Add(new OptItem(this, b, f));
        if (b.Type == BlockTypes.Status) _ = LoadStatusIdsAsync();

        (string Key, IEnumerable<(string Id, string Title)> All)? spec = b.Type switch
        {
            BlockTypes.Apps => ("apps", Session.Config.Apps.Select(a => (a.Id, a.Title))),
            BlockTypes.Servers => ("servers", Session.Config.Servers.Select(s => (s.Id, s.Name))),
            BlockTypes.Ai => ("sources", AiSettings.KnownSources.Select(s => (s, Loc.T("Ai_" + s)))),
            BlockTypes.Media => ("buttons", BlockTypes.MediaButtons.Select(s => (s, Loc.T("Media_" + s)))),
            BlockTypes.Power => ("buttons", BlockTypes.PowerButtons.Select(s => (s, Loc.T("Power_" + s)))),
            BlockTypes.Keys => ("actions", (Session.Config.Actions ?? new List<ActionEntry>())
                .Select(a => (a.Id, string.IsNullOrEmpty(a.Title) ? a.Id : a.Title))),
            _ => null,
        };
        if (spec is null) return;

        string listKey = spec.Value.Key;
        var selected = (b.Model.Opts[listKey] as JsonArray)?.Select(n => n?.ToString() ?? "").ToHashSet() ?? new HashSet<string>();
        foreach (var (id, title) in spec.Value.All)
            OptionChoices.Add(new CheckItem(id, title, selected.Contains(id), _ => WriteChoices(b, listKey)));
    }

    private void WriteChoices(BlockItem block, string key)
    {
        var arr = new JsonArray(OptionChoices.Where(c => c.IsChecked).Select(c => (JsonNode?)JsonValue.Create(c.Id)).ToArray());
        SetOpt(block, key, arr);
    }

    [RelayCommand]
    private void ApplyOpts()
    {
        if (SelectedBlock is null) return;
        try
        {
            if (JsonNode.Parse(OptsText) is not JsonObject o)
            {
                OptsError = Loc.T("Opts_NotObject");
                return;
            }
            Session.Checkpoint();
            SelectedBlock.Model.Opts = o;
            OptsError = "";
            LoadOptions();
            Session.NotifyLayoutChanged();
        }
        catch (JsonException e)
        {
            OptsError = e.Message;
        }
    }
}
