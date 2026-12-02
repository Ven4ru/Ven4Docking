using System.Collections.ObjectModel;
using System.Text;
using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using Microsoft.Win32;
using Ven4Docking.Core.Models;
using Ven4Docking.Core.Sharing;
using Ven4Docking.Core.Storage;
using Ven4Docking.Editor.Services;

namespace Ven4Docking.Editor.ViewModels;

public sealed class GalleryItem
{
    public GalleryItem(string id) => Id = id;

    public string Id { get; }
    public string Title => Loc.T("Gallery_" + Id);
    public string Hint => Loc.T("GalleryHint_" + Id);
    public override string ToString() => Title;
}

/// <summary>An app or an action of an imported file with exactly what it would do. Unchecked until the user checks it.</summary>
public sealed partial class ImportItem : ObservableObject
{
    public ImportItem(string id, string title, string details)
    {
        Id = id;
        Title = title;
        Details = details;
    }

    public string Id { get; }
    public string Title { get; }
    public string Details { get; }

    [ObservableProperty] private bool _isChecked;

    public override string ToString() => Title;

    public static ImportItem For(AppEntry a) => new(a.Id, Loc.F("Import_AppTitle", NameOf(a.Title, a.Id), Loc.T("AppKind_" + a.Kind)), Describe(a));

    public static ImportItem For(ActionEntry a, IReadOnlyList<AppEntry> apps)
    {
        string details = a.Kind switch
        {
            ActionEntry.KindKeys => Loc.F("Import_Keys", a.Keys),
            ActionEntry.KindText => Loc.F("Import_Text", a.Text),
            ActionEntry.KindMic => Loc.T("Import_Mic"),
            ActionEntry.KindAudioOut => Loc.F("Import_AudioOut", a.Devices?.Count ?? 0),
            _ => string.Join("\n", (a.Steps ?? new List<MacroStep>()).Select((s, i) => $"{i + 1}. {DescribeStep(s, apps)}")),
        };
        return new ImportItem(a.Id, Loc.F("Import_ActionTitle", NameOf(a.Title, a.Id), Loc.T("ActionKind_" + a.Kind)), details);
    }

    private static string NameOf(string title, string id) => title.Length > 0 ? title : id;

    private static string Describe(AppEntry a) => string.IsNullOrEmpty(a.Args) ? a.Target : a.Target + "\n" + Loc.F("Import_Args", a.Args);

    private static string DescribeStep(MacroStep s, IReadOnlyList<AppEntry> apps) => s.Kind switch
    {
        MacroStep.KindKeys => Loc.F("Import_Keys", s.Keys),
        MacroStep.KindText => Loc.F("Import_Text", s.Text),
        MacroStep.KindWait => Loc.F("Import_Wait", s.Wait),
        _ => Loc.F("Import_Launch", apps.FirstOrDefault(x => x.Id == s.Launch) is { } app ? $"{NameOf(app.Title, app.Id)} — {Describe(app).Replace("\n", ", ")}" : s.Launch),
    };
}

// Gallery, import and export of layouts (spec 1.2 §11). While a layout is being looked at, the preview shows it
// instead of the edited one; nothing changes until «Применить».
public sealed partial class ScreensViewModel
{
    public IReadOnlyList<GalleryItem> Gallery { get; private set; } = LayoutGallery.Ids.Select(i => new GalleryItem(i)).ToList();

    [ObservableProperty] private GalleryItem? _selectedGallery;

    /// <summary>The gallery or an imported file is shown instead of the editor.</summary>
    [ObservableProperty] private bool _isPicking;

    /// <summary>The picked layout came from a file, not from the gallery.</summary>
    [ObservableProperty] private bool _isImport;

    [ObservableProperty] private bool _isExporting;

    private ImportPlan? _plan;
    private PanelLayout? _pickedLayout;

    public ObservableCollection<ImportItem> ImportApps { get; } = new();
    public ObservableCollection<ImportItem> ImportActions { get; } = new();

    public bool HasImportItems => ImportApps.Count + ImportActions.Count > 0;

    public string PickedTitle => _plan is null ? "" : IsImport ? (_plan.Name.Length > 0 ? _plan.Name : Loc.T("Import_NoName")) : SelectedGallery?.Title ?? "";

    /// <summary>«Экран 1 из 2 · Главный: Часы, Процессор…» — also readable without WebView2.</summary>
    public string PickedScreenText
    {
        get
        {
            if (_pickedLayout is null) return "";
            var s = _pickedLayout.Screens[PickedIndex];
            return Loc.F("Gallery_Screen", PickedIndex + 1, _pickedLayout.Screens.Count, s.Name,
                string.Join(", ", s.Blocks.Select(b => Loc.T("Block_" + b.Type))));
        }
    }

    public string PickedAutoText => _pickedLayout?.Auto is { Count: > 0 } a ? Loc.F("Gallery_Auto", a.Count) : "";

    public string DroppedText => _plan is null || _plan.Dropped.Count == 0 ? "" : string.Join("\n",
        _plan.Dropped.Select(d => Loc.F("ImportDrop_" + d.Kind, d.Detail)).Distinct().Take(40));

    private int PickedIndex => Math.Clamp(PreviewScreenIndex, 0, Math.Max(0, (_pickedLayout?.Screens.Count ?? 1) - 1));

    /// <summary>The theme of the file can be given to the current phone (there must be one).</summary>
    public string PickedThemeText => _plan?.Theme is { } t && CurrentPhoneId is not null ? Loc.F("Gallery_Theme", Loc.T("PanelTheme_" + t)) : "";

    [ObservableProperty] private bool _applyTheme;

    partial void OnApplyThemeChanged(bool value)
    {
        if (IsPicking) PreviewLayout?.Invoke(LayoutJson);
    }

    private string? CurrentPhoneId => Session.CurrentPhone is { IsDraft: false } p ? p.Id : null;

    [RelayCommand]
    private void OpenGallery()
    {
        IsExporting = false;
        IsImport = false;
        SelectedGallery = null;
        IsPicking = true;
        SelectedGallery = Gallery[0];
    }

    partial void OnSelectedGalleryChanged(GalleryItem? value)
    {
        if (value is not null && IsPicking && !IsImport) Show(LayoutGallery.Load(value.Id, Loc.Instance.Language));
    }

    [RelayCommand]
    private void ImportLayout()
    {
        var dlg = new OpenFileDialog { Filter = Loc.T("Import_Filter") + "|*" + LayoutPackage.Extension, CheckFileExists = true };
        if (dlg.ShowDialog() != true) return;
        try
        {
            var (plan, error) = LayoutImport.ReadFile(dlg.FileName);
            if (plan is null)
            {
                Message = Loc.T("ImportError_" + error);
                return;
            }
            IsExporting = false;
            IsImport = true;
            IsPicking = true;
            Show(plan);
            Message = "";
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            Message = e.Message;
        }
    }

    private void Show(ImportPlan plan)
    {
        _plan = plan;
        _pickedLayout = plan.SafeLayout();
        ApplyTheme = false;
        ImportApps.Clear();
        ImportActions.Clear();
        foreach (var a in plan.Apps) ImportApps.Add(ImportItem.For(a));
        foreach (var a in plan.Actions) ImportActions.Add(ImportItem.For(a, plan.Apps));
        PreviewScreenIndex = 0;
        RefreshPicked();
        PreviewLayout?.Invoke(LayoutJson);
    }

    private void RefreshPicked()
    {
        foreach (var p in new[] { nameof(PickedTitle), nameof(PickedScreenText), nameof(PickedAutoText), nameof(DroppedText), nameof(PickedThemeText), nameof(HasImportItems) })
            OnPropertyChanged(p);
        PickedPrevCommand.NotifyCanExecuteChanged();
        PickedNextCommand.NotifyCanExecuteChanged();
    }

    private bool CanPickedPrev() => _pickedLayout is not null && PickedIndex > 0;
    private bool CanPickedNext() => _pickedLayout is not null && PickedIndex < _pickedLayout.Screens.Count - 1;

    [RelayCommand(CanExecute = nameof(CanPickedPrev))]
    private void PickedPrev() => StepPicked(-1);

    [RelayCommand(CanExecute = nameof(CanPickedNext))]
    private void PickedNext() => StepPicked(+1);

    private void StepPicked(int delta)
    {
        PreviewScreenIndex = PickedIndex + delta;
        RefreshPicked();
    }

    [RelayCommand]
    private void CancelPicking()
    {
        if (!IsPicking) return;
        ClosePicking();
        PreviewScreenIndex = SelectedScreen is null ? 0 : Screens.IndexOf(SelectedScreen);
        PreviewLayout?.Invoke(LayoutJson);
    }

    private void ClosePicking()
    {
        IsPicking = false;
        IsImport = false;
        _plan = null;
        _pickedLayout = null;
        SelectedGallery = null;
        ImportApps.Clear();
        ImportActions.Clear();
        RefreshPicked();
    }

    /// <summary>One undo step: the layout, the checked apps and actions, and the theme when it was asked for.</summary>
    [RelayCommand]
    private void ApplyPicked()
    {
        if (_plan is not { } plan) return;
        var result = plan.Apply(Session.Config,
            ImportApps.Where(i => i.IsChecked).Select(i => i.Id).ToHashSet(),
            ImportActions.Where(i => i.IsChecked).Select(i => i.Id).ToHashSet());
        Session.Checkpoint();
        Session.Config.Apps.AddRange(result.NewApps);
        if (result.NewActions.Count > 0) (Session.Config.Actions ??= new List<ActionEntry>()).AddRange(result.NewActions);
        if (ApplyTheme && plan.Theme is { } theme && CurrentPhoneId is { } phoneId)
        {
            var entry = Session.Config.Phones.FirstOrDefault(p => p.Id == phoneId);
            if (entry is null) Session.Config.Phones.Add(entry = new PhoneEntry { Id = phoneId, Name = Session.CurrentPhone!.Name });
            entry.Theme = theme;
        }
        result.Layout.Version = Session.Layout.Version;
        Session.Layout = result.Layout;
        string title = PickedTitle;
        ClosePicking();
        Session.RaiseRestored();
        Session.NotifyLayoutChanged();
        Message = result.Skipped.Count == 0
            ? Loc.F("Gallery_Applied", title)
            : Loc.F("Import_Skipped", string.Join(", ", result.Skipped.Select(a => a.Title.Length > 0 ? a.Title : a.Id)));
    }

    // ---------- export ----------

    [ObservableProperty] private string _exportName = "";
    [ObservableProperty] private bool _exportActions;
    [ObservableProperty] private bool _exportQr;

    public bool ExportHasQr => LayoutExport.HasQrText(Session.Layout);

    /// <summary>What «приложения и действия» would put into the file.</summary>
    public string ExportList
    {
        get
        {
            var names = LayoutExport.UsedApps(Session.Layout, Session.Config).Select(a => a.Title)
                .Concat(LayoutExport.UsedActions(Session.Layout, Session.Config).Select(a => a.Title)).Where(t => t.Length > 0).ToList();
            return names.Count == 0 ? Loc.T("Export_NoItems") : string.Join(", ", names);
        }
    }

    [RelayCommand]
    private void OpenExport()
    {
        ExportName = SelectedScreen?.Name ?? "";
        ExportActions = false;
        ExportQr = false;
        OnPropertyChanged(nameof(ExportHasQr));
        OnPropertyChanged(nameof(ExportList));
        IsExporting = true;
    }

    [RelayCommand]
    private void CancelExport() => IsExporting = false;

    [RelayCommand]
    private void SaveExport()
    {
        string name = ExportName.Trim();
        if (name.Length == 0) name = Loc.T("Export_DefaultName");
        if (name.Length > LayoutPackage.MaxName) name = name[..LayoutPackage.MaxName];
        var dlg = new SaveFileDialog
        {
            Filter = Loc.T("Import_Filter") + "|*" + LayoutPackage.Extension,
            DefaultExt = LayoutPackage.Extension,
            FileName = EditorPaths.SafeFileName(name) + LayoutPackage.Extension,
        };
        if (dlg.ShowDialog() != true) return;
        string? theme = Session.Config.Phones.FirstOrDefault(p => p.Id == CurrentPhoneId)?.Theme;
        string json = LayoutExport.Create(Session.Layout, Session.Config,
            new ExportOptions(name) { WithActions = ExportActions, WithQrText = ExportQr, Theme = theme });
        if (Encoding.UTF8.GetByteCount(json) > LayoutPackage.MaxBytes)
        {
            Message = Loc.T("ImportError_TooBig");
            return;
        }
        try
        {
            LocalStore.WriteAtomic(dlg.FileName, json);
            IsExporting = false;
            Message = Loc.F("Export_Done", dlg.FileName);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            Message = e.Message;
        }
    }
}
