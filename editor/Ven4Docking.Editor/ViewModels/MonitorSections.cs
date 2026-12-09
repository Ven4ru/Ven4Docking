using System.Windows;
using System.Windows.Threading;
using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using Microsoft.Win32;
using Ven4Docking.Core.Admin;
using Ven4Docking.Core.Models;
using Ven4Docking.Core.Modules;
using Ven4Docking.Core.Net;
using Ven4Docking.Editor.Services;

namespace Ven4Docking.Editor.ViewModels;

/// <summary>
/// «Модули» → «Монитор» (spec 1.4 §8): the module and the driver on this PC from module.json and <c>GET /admin/monitor</c>;
/// «Установить» / «Обновить» (GitHub or a file, SHA-256), «Установить драйвер» again, «Удалить». The logic lives in
/// <see cref="MonitorModuleManager"/>. On Windows 10 only «Монитор — только Windows 11» until
/// <see cref="MonitorModule.AllowWindows10"/> is switched on.
/// </summary>
public sealed partial class MonitorModuleViewModel : ObservableObject
{
    private readonly EditorSession _session;
    private readonly DispatcherTimer _lagTimer;
    private CancellationTokenSource? _cts;
    private bool _driverPending;
    private bool _refreshing;

    public MonitorModuleViewModel(EditorSession session)
    {
        _session = session;
        Location = MonitorModule.Locate(AppContext.BaseDirectory,
            Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), session.Paths.IsOverridden, session.Paths.Home,
            moduleDirOverride: Environment.GetEnvironmentVariable(MonitorModule.ModuleDirVariable));
        Installed = MonitorManifest.ReadInstalled(Location.InstallRoot);
        _lagTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(2) };
        _lagTimer.Tick += async (_, _) =>
        {
            if (_refreshing || Busy || !AgentLagsBehind) return;
            _refreshing = true;
            try { await RefreshAsync(); }
            finally { _refreshing = false; }
        };
    }

    public ModuleLocation Location { get; }
    public int WindowsBuild { get; } = CameraModule.CurrentWindowsBuild;
    public bool IsSupported => MonitorModule.IsSupported(WindowsBuild);
    public bool IsUnsupported => !IsSupported;

    /// <summary>The module was installed or removed (the «Телефоны» cards show or hide the monitor part).</summary>
    public event Action? ModuleChanged;

    [ObservableProperty] private MonitorManifest? _installed;
    [ObservableProperty] private MonitorStatus? _agentMonitor;
    [ObservableProperty] private bool _agentNoMonitor;

    [ObservableProperty]
    [NotifyCanExecuteChangedFor(nameof(InstallFromGitHubCommand), nameof(InstallFromFileCommand), nameof(RemoveCommand), nameof(InstallDriverCommand))]
    private bool _busy;

    [ObservableProperty] private double _progress;
    [ObservableProperty] private bool _progressKnown;
    [ObservableProperty] private string _message = "";
    [ObservableProperty] private bool _messageIsError;

    public bool IsInstalled => Installed is not null;
    public bool? InstalledDot => IsInstalled ? true : null;

    public bool AgentLagsBehind =>
        MonitorModule.AgentLagsBehind(IsInstalled, _session.AgentOnline, AgentNoMonitor, AgentMonitor?.Module == true);

    public string WindowsText => Loc.T(IsSupported ? "ModMon_Win11" : "ModMon_Win10Only");
    public string PcStateText => Installed is { } m ? Loc.F("ModCam_PcInstalled", m.Version) : Loc.T("ModCam_PcNotInstalled");
    public string InstallText => Loc.T(IsInstalled ? "ModCam_Update" : "ModCam_Install");
    public bool ShowInstall => IsSupported;

    public string AgentText =>
        !_session.AgentOnline ? Loc.T("ModMon_AgentOffline")
        : AgentNoMonitor ? Loc.T("ModMon_AgentNoMonitor")
        : AgentMonitor?.Module == true ? Loc.T("ModMon_AgentSees")
        : Loc.T("ModCam_AgentNotInstalled");

    public bool AgentOk => _session.AgentOnline && AgentMonitor?.Module == true;

    /// <summary>The driver line: only when the agent sees the module.</summary>
    public bool ShowDriverState => IsInstalled && AgentMonitor?.Module == true;

    public string DriverText => AgentMonitor?.Driver switch
    {
        MonitorStates.DriverInstalled => Loc.T("ModMon_DriverInstalled"),
        MonitorStates.DriverError => Loc.T("ModMon_DriverError"),
        _ => Loc.T("ModMon_DriverMissing"),
    };

    /// <summary>Installed green, error red, missing yellow-grey.</summary>
    public SetupState DriverLevel => AgentMonitor?.Driver switch
    {
        MonitorStates.DriverInstalled => SetupState.Ok,
        MonitorStates.DriverError => SetupState.Failed,
        _ => SetupState.Warning,
    };

    /// <summary>«Установить драйвер»: the prompt was declined, or the agent reports no driver or a broken one.</summary>
    public bool ShowInstallDriver => IsSupported && IsInstalled
        && (_driverPending || AgentMonitor is { Module: true } s && !s.DriverInstalled);

    partial void OnInstalledChanged(MonitorManifest? value) => NotifyAll();
    partial void OnAgentMonitorChanged(MonitorStatus? value) => NotifyAll();
    partial void OnAgentNoMonitorChanged(bool value) => NotifyAll();

    private void NotifyAll()
    {
        foreach (var p in new[]
                 {
                     nameof(IsInstalled), nameof(InstalledDot), nameof(PcStateText), nameof(InstallText), nameof(AgentText), nameof(AgentOk),
                     nameof(ShowDriverState), nameof(DriverText), nameof(DriverLevel), nameof(ShowInstallDriver), nameof(WindowsText),
                     nameof(ShowInstall), nameof(IsSupported), nameof(IsUnsupported),
                 })
            OnPropertyChanged(p);
        RemoveCommand.NotifyCanExecuteChanged();
        InstallDriverCommand.NotifyCanExecuteChanged();
        InstallFromGitHubCommand.NotifyCanExecuteChanged();
        InstallFromFileCommand.NotifyCanExecuteChanged();
    }

    public void Rebuild() => NotifyAll();

    /// <summary>«Модули» became visible; its own refresh asks the agent about the monitor too.</summary>
    public void Activated() => _lagTimer.Start();

    public void Deactivated() => _lagTimer.Stop();

    /// <summary>Reads module.json and asks the agent (404 = an agent without the monitor).</summary>
    public async Task RefreshAsync()
    {
        Installed = MonitorManifest.ReadInstalled(Location.InstallRoot);
        if (!_session.AgentOnline)
        {
            AgentMonitor = null;
            AgentNoMonitor = false;
        }
        else
        {
            try
            {
                AgentMonitor = await _session.Admin.GetMonitorAsync();
                AgentNoMonitor = false;
            }
            catch (AdminException e) when (e.AgentTooOld)
            {
                AgentMonitor = null;
                AgentNoMonitor = true;
            }
            catch (AdminException)
            {
                AgentMonitor = null;
            }
        }
        NotifyAll();
        ModuleChanged?.Invoke();
    }

    private void Say(string text, bool error = false)
    {
        Message = text;
        MessageIsError = error;
    }

    private MonitorModuleManager CreateManager() => new(Location, new ShellElevatedRunner(),
        ct => _session.AgentOnline ? _session.Admin.ReloadAsync(ct) : Task.CompletedTask);

    private bool CanInstall() => !Busy && IsSupported;

    [RelayCommand(CanExecute = nameof(CanInstall))]
    private async Task InstallFromGitHub()
    {
        Busy = true;
        _cts = new CancellationTokenSource();
        try
        {
            Say(Loc.T("ModCam_Checking"));
            var release = await new UpdateChecker(_session.Http).CheckAsync(AboutViewModel.AppVersion, _cts.Token);
            if (release.State is UpdateState.Failed or UpdateState.NoReleases)
            {
                Say(Loc.F("ModCam_NoRelease", release.Error ?? release.State.ToString()), true);
                return;
            }
            ProgressKnown = false;
            Progress = 0;
            var progress = new Progress<DownloadProgress>(p =>
            {
                ProgressKnown = p.Total is > 0;
                Progress = p.Total is > 0 ? 100.0 * p.Received / p.Total.Value : 0;
                Say(p.Total is > 0
                    ? Loc.F("ModCam_Downloading", Mb(p.Received), Mb(p.Total.Value))
                    : Loc.F("ModCam_DownloadingNoTotal", Mb(p.Received)));
            });
            UpdateDownload download;
            using (var installer = new UpdateInstaller())
                download = await MonitorModuleManager.DownloadAsync(installer, release.Assets ?? Array.Empty<ReleaseAsset>(), progress, _cts.Token);
            if (!download.Ok)
            {
                Say(ErrorText(new ModuleResult(CameraModuleManager.FromDownload(download.Error), download.Detail)), true);
                return;
            }
            await InstallZipAsync(download.SetupPath!, fromUserFile: false);
        }
        finally
        {
            _cts.Dispose();
            _cts = null;
            Progress = 0;
            ProgressKnown = false;
            Busy = false;
        }
    }

    [RelayCommand(CanExecute = nameof(CanInstall))]
    private async Task InstallFromFile()
    {
        var dlg = new OpenFileDialog { Filter = Loc.T("ModMon_FileFilter") + "|Ven4Docking-Monitor-*.zip;*.zip", CheckFileExists = true };
        if (dlg.ShowDialog() != true) return;
        Busy = true;
        try { await InstallZipAsync(dlg.FileName, fromUserFile: true); }
        finally { Busy = false; }
    }

    private async Task InstallZipAsync(string zip, bool fromUserFile)
    {
        bool checkedSums = false;
        if (fromUserFile) CameraPackage.VerifyAgainstSums(zip, out checkedSums);
        Say(Loc.T("ModMon_Installing"));
        // an update may reinstall the driver: not under a running monitor
        await StopMonitorFirstAsync();
        var r = await CreateManager().InstallAsync(zip, AboutViewModel.AppVersion, fromUserFile, AgentMonitor?.DriverInstalled == true);
        _driverPending = !r.Ok && r.Monitor is not null && r.Error is ModuleError.Declined or ModuleError.RegisterFailed or ModuleError.AgentNotFound;
        if (r.Ok)
            Say(Loc.F(fromUserFile && !checkedSums ? "ModMon_InstalledUnchecked" : "ModMon_Installed", r.Monitor!.Version));
        else
            Say(ErrorText(r), true);
        await RefreshAsync();
    }

    private bool CanInstallDriver() => !Busy && IsInstalled && IsSupported;

    [RelayCommand(CanExecute = nameof(CanInstallDriver))]
    private async Task InstallDriver()
    {
        Busy = true;
        try
        {
            Say(Loc.T("ModMon_Installing"));
            var r = await CreateManager().InstallDriverAsync();
            _driverPending = !r.Ok;
            Say(r.Ok ? Loc.T("ModMon_DriverDone") : ErrorText(r), !r.Ok);
            await RefreshAsync();
        }
        finally { Busy = false; }
    }

    /// <summary>A running monitor is switched off and its clean-up awaited (the screen leaves the desktop) before the driver is touched.</summary>
    private async Task StopMonitorFirstAsync()
    {
        if (!_session.AgentOnline || AgentMonitor?.Active is null) return;
        await MonitorDriverSetup.StopAndWaitAsync(
            async ct => (await _session.Admin.GetMonitorAsync(ct)).Active,
            async ct => await _session.Admin.StopMonitorAsync(ct),
            MonitorDriverSetup.StopWait, TimeSpan.FromMilliseconds(250));
    }

    private bool CanRemove() => !Busy && IsInstalled;

    /// <summary>«Удалить»: the monitor is turned off, the driver goes (one UAC prompt), then the folder.</summary>
    [RelayCommand(CanExecute = nameof(CanRemove))]
    private async Task Remove()
    {
        var ok = MessageBox.Show(Loc.T("ModMon_RemoveConfirm"), "Ven4Docking", MessageBoxButton.OKCancel, MessageBoxImage.Question);
        if (ok != MessageBoxResult.OK) return;
        Busy = true;
        try
        {
            Say(Loc.T("ModCam_Removing"));
            await StopMonitorFirstAsync();
            bool driverPresent = AgentMonitor is { } s ? s.Driver != MonitorStates.DriverMissing : true;
            var r = await CreateManager().RemoveAsync(driverPresent);
            if (r.Ok)
            {
                _driverPending = false;
                Say(Loc.T("ModMon_Removed"));
            }
            else Say(r.Error == ModuleError.Declined ? Loc.T("ModCam_RemoveDeclined") : ErrorText(r), true);
            await RefreshAsync();
        }
        finally { Busy = false; }
    }

    /// <summary>Texts of the monitor's own errors (the camera's ones name the camera).</summary>
    public static string ErrorText(ModuleResult r) => r.Error switch
    {
        ModuleError.NoPackage => Loc.F("ModMonErr_NoPackage", r.Detail ?? ""),
        ModuleError.BadPackage => Loc.F("ModMonErr_BadPackage", r.Detail ?? ""),
        ModuleError.Declined => Loc.T("ModMonErr_Declined"),
        ModuleError.RegisterFailed => Loc.F("ModMonErr_SetupFailed", r.Detail ?? ""),
        ModuleError.AgentNotFound => Loc.T("ModMonErr_AgentNotFound"),
        _ => ModulesViewModel.ErrorText(r),
    };

    private static string Mb(long bytes) => (bytes / 1024.0 / 1024.0).ToString("0.0");
}
