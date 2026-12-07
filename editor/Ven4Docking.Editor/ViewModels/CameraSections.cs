using System.Collections.ObjectModel;
using System.Diagnostics;
using System.IO;
using System.Windows;
using System.Windows.Threading;
using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using Microsoft.Win32;
using Ven4Docking.Core.Adb;
using Ven4Docking.Core.Admin;
using Ven4Docking.Core.Models;
using Ven4Docking.Core.Modules;
using Ven4Docking.Core.Net;
using Ven4Docking.Editor.Services;
using Ven4Docking.Editor.Views;

namespace Ven4Docking.Editor.ViewModels;

// ======================= Модули =======================

/// <summary>A phone found over adb and the state of the camera module on it.</summary>
public sealed partial class ModulePhoneRow : ObservableObject
{
    public required AdbDevice Device { get; init; }

    public string Name => Device.DisplayName;

    [ObservableProperty]
    [NotifyPropertyChangedFor(nameof(InstallText))]
    private bool _installed;

    [ObservableProperty] private string _stateText = "";

    /// <summary>true = installed, false = check failed, null = not installed.</summary>
    [ObservableProperty] private bool? _ok;

    public string InstallText => Loc.T(Installed ? "ModCam_Update" : "ModCam_Install");

    private PhoneModuleState? _last;

    public void OnLanguageChanged()
    {
        if (_last is { } s) Apply(s);
        OnPropertyChanged(nameof(InstallText));
    }

    public void Apply(PhoneModuleState s)
    {
        _last = s;
        Installed = s.Installed;
        Ok = s.Failed ? false : s.Installed ? true : null;
        StateText = s.Failed ? Loc.F("ModCam_PhoneError", Loc.T("AdbErr_" + s.ErrorKind))
            : !s.Installed ? Loc.T("ModCam_PhoneNotInstalled")
            : s.Version is { } v ? Loc.F("ModCam_PhoneInstalled", v) : Loc.T("ModCam_PhoneInstalledNoVersion");
    }
}

/// <summary>
/// «Модули» (spec 1.3 §6): the camera module on this PC (install / update from GitHub or a file, register, remove)
/// and on the phones connected over adb. The logic lives in <see cref="CameraModuleManager"/> and
/// <see cref="CameraPhoneModule"/>.
/// </summary>
public sealed partial class ModulesViewModel : SectionBase
{
    private CancellationTokenSource? _cts;
    private bool _registerPending;
    private readonly DispatcherTimer _lagTimer;
    private bool _refreshing;

    public ModulesViewModel(EditorSession session) : base(session)
    {
        Location = CameraModule.Locate(AppContext.BaseDirectory,
            Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), session.Paths.IsOverridden, session.Paths.Home,
            moduleDirOverride: Environment.GetEnvironmentVariable(CameraModule.ModuleDirVariable));
        Installed = ModuleManifest.ReadInstalled(Location.InstallRoot);
        Monitor = new MonitorModuleViewModel(session);
        // after «Установить» / «Удалить» the agent catches up within seconds: ask it again until it does
        _lagTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(2) };
        _lagTimer.Tick += async (_, _) =>
        {
            if (_refreshing || Busy || !AgentLagsBehind) return;
            _refreshing = true;
            try { await RefreshAsync(); }
            finally { _refreshing = false; }
        };
    }

    /// <summary>The module folder and the agent disagree for now (see <see cref="CameraModule.AgentLagsBehind"/>).</summary>
    public bool AgentLagsBehind =>
        CameraModule.AgentLagsBehind(IsInstalled, Session.AgentOnline, AgentNoCamera, AgentCamera?.ModuleInstalled == true);

    public ModuleLocation Location { get; }

    /// <summary>«Монитор» (1.4) on the same page.</summary>
    public MonitorModuleViewModel Monitor { get; }

    public int WindowsBuild { get; } = CameraModule.CurrentWindowsBuild;
    public bool IsWindows11 => CameraModule.IsWindows11(WindowsBuild);

    /// <summary>The module was installed or removed: the main window shows or hides «Камера».</summary>
    public event Action? ModuleChanged;

    [ObservableProperty] private ModuleManifest? _installed;
    [ObservableProperty] private CameraStatus? _agentCamera;
    [ObservableProperty] private bool _agentNoCamera;

    [ObservableProperty]
    [NotifyCanExecuteChangedFor(nameof(InstallFromGitHubCommand), nameof(InstallFromFileCommand), nameof(RemoveCommand), nameof(RegisterCommand))]
    private bool _busy;

    [ObservableProperty] private double _progress;
    [ObservableProperty] private bool _progressKnown;
    [ObservableProperty] private string _message = "";
    [ObservableProperty] private bool _messageIsError;

    public bool IsInstalled => Installed is not null;

    /// <summary>State dot: installed green, not installed grey (not an error).</summary>
    public bool? InstalledDot => IsInstalled ? true : null;
    public bool AgentOnline => Session.AgentOnline;

    public string WindowsText => Loc.T(IsWindows11 ? "ModCam_Win11" : "ModCam_Win10");
    public string PcStateText => Installed is { } m ? Loc.F("ModCam_PcInstalled", m.Version) : Loc.T("ModCam_PcNotInstalled");
    public string InstallText => Loc.T(IsInstalled ? "ModCam_Update" : "ModCam_Install");

    public string AgentText =>
        !Session.AgentOnline ? Loc.T("ModCam_AgentOffline")
        : AgentNoCamera ? Loc.T("ModCam_AgentNoCamera")
        : AgentCamera?.ModuleInstalled == true ? Loc.F("ModCam_AgentInstalled", AgentCamera.Module?.Version ?? "?")
        : Loc.T("ModCam_AgentNotInstalled");

    /// <summary>Green when the agent sees the module, yellow otherwise.</summary>
    public bool AgentOk => Session.AgentOnline && AgentCamera?.ModuleInstalled == true;

    public bool ShowVcamState => IsWindows11 && IsInstalled && AgentCamera?.ModuleInstalled == true;
    public bool VcamRegistered => AgentCamera?.VcamRegistered == true;
    public string VcamText => Loc.T(VcamRegistered ? "ModCam_VcamRegistered" : "ModCam_VcamNotRegistered");

    /// <summary>«Зарегистрировать камеру»: the prompt was declined, or the agent reports no registration.</summary>
    public bool ShowRegister => IsWindows11 && IsInstalled && (_registerPending || AgentCamera is { ModuleInstalled: true, VcamRegistered: false });

    public ObservableCollection<ModulePhoneRow> PhoneRows { get; } = new();
    public bool HasPhoneRows => PhoneRows.Count > 0;

    [ObservableProperty]
    [NotifyCanExecuteChangedFor(nameof(FindPhonesCommand), nameof(InstallPhoneCommand), nameof(RemovePhoneCommand))]
    private bool _phonesBusy;

    [ObservableProperty] private string _phoneMessage = "";
    [ObservableProperty] private bool _phoneMessageIsError;
    [ObservableProperty] private double _adbDownloadProgress;

    partial void OnInstalledChanged(ModuleManifest? value) => NotifyAll();
    partial void OnAgentCameraChanged(CameraStatus? value) => NotifyAll();
    partial void OnAgentNoCameraChanged(bool value) => NotifyAll();

    private void NotifyAll()
    {
        foreach (var p in new[]
                 {
                     nameof(IsInstalled), nameof(InstalledDot), nameof(PcStateText), nameof(InstallText), nameof(AgentText), nameof(AgentOk), nameof(AgentOnline),
                     nameof(ShowVcamState), nameof(VcamRegistered), nameof(VcamText), nameof(ShowRegister), nameof(WindowsText),
                 })
            OnPropertyChanged(p);
        RemoveCommand.NotifyCanExecuteChanged();
        RegisterCommand.NotifyCanExecuteChanged();
    }

    public override void Rebuild()
    {
        NotifyAll();
        foreach (var r in PhoneRows) r.OnLanguageChanged();
        Monitor.Rebuild();
    }

    public override void Activated()
    {
        _lagTimer.Start();
        Monitor.Activated();
        _ = RefreshAsync();
    }

    public override void Deactivated()
    {
        _lagTimer.Stop();
        Monitor.Deactivated();
    }

    /// <summary>Reads module.json of the Ven4Docking folder and asks the agent (404 = an agent without the camera).</summary>
    public async Task RefreshAsync()
    {
        Installed = ModuleManifest.ReadInstalled(Location.InstallRoot);
        if (!Session.AgentOnline)
        {
            AgentCamera = null;
            AgentNoCamera = false;
        }
        else
        {
            try
            {
                AgentCamera = await Session.Admin.GetCameraAsync();
                AgentNoCamera = false;
            }
            catch (AdminException e) when (e.AgentTooOld)
            {
                AgentCamera = null;
                AgentNoCamera = true;
            }
            catch (AdminException)
            {
                AgentCamera = null;
            }
        }
        NotifyAll();
        ModuleChanged?.Invoke();
        await Monitor.RefreshAsync();
    }

    private void Say(string text, bool error = false)
    {
        Message = text;
        MessageIsError = error;
    }

    private CameraModuleManager CreateManager() => new(Location, WindowsBuild, new ShellElevatedRunner(),
        ct => Session.AgentOnline ? Session.Admin.ReloadAsync(ct) : Task.CompletedTask);

    private bool CanInstall() => !Busy;

    /// <summary>«Установить» / «Обновить»: the package of the latest GitHub release (only GitHub addresses, SHA256SUMS).</summary>
    [RelayCommand(CanExecute = nameof(CanInstall))]
    private async Task InstallFromGitHub()
    {
        Busy = true;
        _cts = new CancellationTokenSource();
        try
        {
            Say(Loc.T("ModCam_Checking"));
            var release = await new UpdateChecker(Session.Http).CheckAsync(AboutViewModel.AppVersion, _cts.Token);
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
                download = await CameraModuleManager.DownloadAsync(installer, release.Assets ?? Array.Empty<ReleaseAsset>(), progress, _cts.Token);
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

    /// <summary>«Из файла…»: a package the user already has (checked against SHA256SUMS next to it, if any).</summary>
    [RelayCommand(CanExecute = nameof(CanInstall))]
    private async Task InstallFromFile()
    {
        var dlg = new OpenFileDialog { Filter = Loc.T("ModCam_FileFilter") + "|Ven4Docking-Camera-*.zip;*.zip", CheckFileExists = true };
        if (dlg.ShowDialog() != true) return;
        Busy = true;
        try { await InstallZipAsync(dlg.FileName, fromUserFile: true); }
        finally { Busy = false; }
    }

    private async Task InstallZipAsync(string zip, bool fromUserFile)
    {
        bool checkedSums = false;
        if (fromUserFile) CameraPackage.VerifyAgainstSums(zip, out checkedSums);
        Say(Loc.T(IsWindows11 ? "ModCam_Registering" : "ModCam_Installing"));
        var r = await CreateManager().InstallAsync(zip, AboutViewModel.AppVersion, fromUserFile);
        _registerPending = !r.Ok && r.Manifest is not null && r.Error is ModuleError.Declined or ModuleError.RegisterFailed or ModuleError.AgentNotFound;
        if (r.Ok)
            Say(Loc.F(fromUserFile && !checkedSums ? "ModCam_InstalledUnchecked" : "ModCam_Installed", r.Manifest!.Version));
        else
            Say(ErrorText(r), true);
        await RefreshAsync();
    }

    private bool CanRegister() => !Busy && IsInstalled;

    [RelayCommand(CanExecute = nameof(CanRegister))]
    private async Task Register()
    {
        Busy = true;
        try
        {
            Say(Loc.T("ModCam_Registering"));
            var r = await CreateManager().RegisterAsync();
            _registerPending = !r.Ok;
            if (r.Ok) Say(Loc.T("ModCam_Registered"));
            else Say(ErrorText(r), true);
            await RefreshAsync();
        }
        finally { Busy = false; }
    }

    private bool CanRemove() => !Busy && IsInstalled;

    /// <summary>«Удалить»: the camera is turned off, the registration goes (UAC on Windows 11), then the folder.</summary>
    [RelayCommand(CanExecute = nameof(CanRemove))]
    private async Task Remove()
    {
        var ok = MessageBox.Show(Loc.T("ModCam_RemoveConfirm"), "Ven4Docking", MessageBoxButton.OKCancel, MessageBoxImage.Question);
        if (ok != MessageBoxResult.OK) return;
        Busy = true;
        try
        {
            Say(Loc.T("ModCam_Removing"));
            if (Session.AgentOnline && AgentCamera is { } cam && CameraStates.Normalize(cam.State) != CameraStates.Off)
            {
                try { await Session.Admin.StopCameraAsync(); }
                catch (AdminException) { }
            }
            var r = await CreateManager().RemoveAsync(AgentCamera?.VcamRegistered == true);
            if (r.Ok)
            {
                _registerPending = false;
                Say(Loc.T("ModCam_Removed"));
            }
            else Say(r.Error == ModuleError.Declined ? Loc.T("ModCam_RemoveDeclined") : ErrorText(r), true);
            await RefreshAsync();
        }
        finally { Busy = false; }
    }

    public static string ErrorText(ModuleResult r) => Loc.F("ModuleErr_" + r.Error, r.Detail ?? "");

    private static string Mb(long bytes) => (bytes / 1024.0 / 1024.0).ToString("0.0");

    // ---------- phones over adb ----------

    private bool CanUsePhones() => !PhonesBusy;

    [RelayCommand(CanExecute = nameof(CanUsePhones))]
    private async Task FindPhones()
    {
        PhonesBusy = true;
        try
        {
            var adb = await EnsureAdbAsync();
            if (adb is null) return;
            SayPhone(Loc.T("ModCam_PhonesSearching"));
            var devices = (await adb.DevicesAsync()).Where(d => adb.IsAllowed(d.Serial)).ToList();
            PhoneRows.Clear();
            foreach (var d in devices.Where(d => d.IsReady)) PhoneRows.Add(new ModulePhoneRow { Device = d });
            OnPropertyChanged(nameof(HasPhoneRows));
            if (PhoneRows.Count == 0)
            {
                SayPhone(Loc.T(devices.Any(d => d.IsUnauthorized) ? "ModCam_PhonesUnauthorized" : "ModCam_PhonesNone"), true);
                return;
            }
            SayPhone("");
            foreach (var row in PhoneRows) row.Apply(await CameraPhoneModule.QueryAsync(adb, row.Device.Serial));
        }
        catch (Exception e) when (e is InvalidOperationException or System.ComponentModel.Win32Exception)
        {
            SayPhone(Loc.F("ModCam_PhoneFailed", e.Message, ""), true);
        }
        finally { PhonesBusy = false; }
    }

    [RelayCommand(CanExecute = nameof(CanUsePhones))]
    private async Task InstallPhone(ModulePhoneRow? row)
    {
        if (row is null) return;
        string? apk = ModuleManifest.ApkPath(Location.InstallRoot);
        if (apk is null)
        {
            SayPhone(Loc.T("ModCam_PhoneNoApk"), true);
            return;
        }
        PhonesBusy = true;
        try
        {
            var adb = AdbClient.FromEnvironment(Session.Paths.AdbExe);
            SayPhone(Loc.F("ModCam_PhoneInstalling", row.Name));
            var r = await CameraPhoneModule.InstallAsync(adb, row.Device.Serial, apk);
            if (r.Ok) SayPhone(Loc.F("ModCam_PhoneDone", r.InstalledVersion ?? "", row.Name));
            else SayPhone(Loc.F("ModCam_PhoneFailed", Loc.T("AdbErr_" + r.ErrorKind), string.IsNullOrEmpty(r.Detail) ? "" : $"({r.Detail})"), true);
            row.Apply(await CameraPhoneModule.QueryAsync(adb, row.Device.Serial));
        }
        catch (Exception e) when (e is InvalidOperationException or System.ComponentModel.Win32Exception)
        {
            SayPhone(Loc.F("ModCam_PhoneFailed", e.Message, ""), true);
        }
        finally { PhonesBusy = false; }
    }

    [RelayCommand(CanExecute = nameof(CanUsePhones))]
    private async Task RemovePhone(ModulePhoneRow? row)
    {
        if (row is null) return;
        var ok = MessageBox.Show(Loc.F("ModCam_PhoneRemoveConfirm", row.Name), "Ven4Docking", MessageBoxButton.OKCancel, MessageBoxImage.Question);
        if (ok != MessageBoxResult.OK) return;
        PhonesBusy = true;
        try
        {
            var adb = AdbClient.FromEnvironment(Session.Paths.AdbExe);
            SayPhone(Loc.F("ModCam_PhoneRemoving", row.Name));
            var r = await CameraPhoneModule.UninstallAsync(adb, row.Device.Serial);
            if (r.Ok) SayPhone(Loc.F("ModCam_PhoneRemoved", row.Name));
            else SayPhone(Loc.F("ModCam_PhoneFailed", Loc.T("AdbErr_" + r.ErrorKind), string.IsNullOrEmpty(r.Detail) ? "" : $"({r.Detail})"), true);
            row.Apply(await CameraPhoneModule.QueryAsync(adb, row.Device.Serial));
        }
        catch (Exception e) when (e is InvalidOperationException or System.ComponentModel.Win32Exception)
        {
            SayPhone(Loc.F("ModCam_PhoneFailed", e.Message, ""), true);
        }
        finally { PhonesBusy = false; }
    }

    private void SayPhone(string text, bool error = false)
    {
        PhoneMessage = text;
        PhoneMessageIsError = error;
    }

    /// <summary>platform-tools as in «Телефоны»: downloaded from dl.google.com only with consent.</summary>
    private async Task<AdbClient?> EnsureAdbAsync()
    {
        var adb = AdbClient.FromEnvironment(Session.Paths.AdbExe);
        if (adb.IsAvailable) return adb;
        var answer = MessageBox.Show(Loc.F("Adb_Consent_Text", Session.Paths.PlatformToolsDir), Loc.T("Adb_Consent_Title"),
            MessageBoxButton.YesNo, MessageBoxImage.Question, MessageBoxResult.No);
        if (answer != MessageBoxResult.Yes)
        {
            SayPhone(Loc.T("Adb_Declined"), true);
            return null;
        }
        try
        {
            SayPhone(Loc.T("Adb_Downloading"));
            var progress = new Progress<double>(p => AdbDownloadProgress = p * 100);
            using var http = new HttpClient { Timeout = TimeSpan.FromMinutes(5) };
            await new PlatformToolsDownloader(http).DownloadAsync(Session.Paths.PlatformToolsDir, progress);
        }
        catch (Exception e) when (e is HttpRequestException or IOException or InvalidDataException or TaskCanceledException)
        {
            SayPhone(Loc.F("Adb_DownloadFailed", e.Message), true);
            return null;
        }
        finally { AdbDownloadProgress = 0; }
        adb = AdbClient.FromEnvironment(Session.Paths.AdbExe);
        return adb.IsAvailable ? adb : null;
    }
}

// ======================= Камера =======================

/// <summary>A paired phone with the «разрешить камеру этому телефону» switch (config.camera.phones).</summary>
public sealed partial class CameraPhoneItem : ObservableObject
{
    private readonly CameraViewModel _owner;

    public CameraPhoneItem(CameraViewModel owner, string id, string name)
    {
        _owner = owner;
        Id = id;
        Name = name;
    }

    public string Id { get; }
    public string Name { get; }

    public bool Allowed
    {
        get => _owner.Session.Config.Camera?.IsAllowed(Id) == true;
        set
        {
            if (value == Allowed) return;
            _owner.Session.Checkpoint();
            CameraSettings.SetAllowed(_owner.Session.Config, Id, value);
            OnPropertyChanged();
            _owner.AllowedChanged();
        }
    }
}

/// <summary>
/// «Камера» (spec 1.3 §6), visible when the module is installed: state from <c>GET /admin/camera</c>, «Включить»
/// (the phone asks «Включить камеру для ПК?»), «Выключить», which phone, which camera, quality, «Проверить», and the
/// OBS steps on Windows 10.
/// </summary>
public sealed partial class CameraViewModel : SectionBase
{
    private readonly ModulesViewModel _modules;
    private readonly DispatcherTimer _timer;
    private bool _building;

    public CameraViewModel(EditorSession session, ModulesViewModel modules) : base(session)
    {
        _modules = modules;
        _timer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(2) };
        _timer.Tick += async (_, _) => await RefreshAsync();
        session.PropertyChanged += (_, e) =>
        {
            if (e.PropertyName == nameof(EditorSession.IsDirty)) OnPropertyChanged(nameof(ShowSaveFirst));
            if (e.PropertyName == nameof(EditorSession.AgentOnline)) NotifyState();
        };
    }

    public ObservableCollection<CameraPhoneItem> Phones { get; } = new();
    public ObservableCollection<Choice> AllowedPhones { get; } = new();

    [ObservableProperty]
    [NotifyCanExecuteChangedFor(nameof(StartCommand))]
    private Choice? _selectedPhone;

    [ObservableProperty] private CameraStatus? _status;
    [ObservableProperty] private bool _unavailable;

    [ObservableProperty]
    [NotifyCanExecuteChangedFor(nameof(StartCommand), nameof(StopCommand), nameof(TestCommand), nameof(TrustNetworkCommand), nameof(ForgetNetworkCommand))]
    private bool _busy;

    [ObservableProperty] private string _message = "";
    [ObservableProperty] private bool _messageIsError;

    public bool AgentOnline => Session.AgentOnline;
    public bool ModuleInstalled => _modules.IsInstalled || Status?.ModuleInstalled == true;
    public bool ShowControls => ModuleInstalled && AgentOnline && !Unavailable;
    public bool HasPhones => Phones.Count > 0;
    public bool HasAllowedPhones => AllowedPhones.Count > 0;
    public bool ShowSaveFirst => Session.IsDirty;

    public string State => CameraStates.Normalize(Status?.State);
    public bool IsOff => State == CameraStates.Off;
    public bool IsAsking => State == CameraStates.Asking;
    public bool IsOn => State == CameraStates.On;

    /// <summary>Colour of the state dot: streaming green, waiting for the phone yellow, an error red, off grey.</summary>
    public SetupState StateLevel =>
        ErrorText.Length > 0 ? SetupState.Failed : IsOn ? SetupState.Ok : IsAsking ? SetupState.Warning : SetupState.Pending;

    public string StateText => Loc.T("Camera_State_" + State);

    public string DetailsText
    {
        get
        {
            if (IsAsking) return Loc.T("Camera_ConfirmHint");
            if (!IsOn || Status is null) return "";
            string details = Status.W is int w && Status.H is int h
                ? Loc.F("Camera_OnDetails", w, h, (Status.Fps ?? 0).ToString("0.#"), Status.Kbps ?? 0)
                : "";
            string phone = Status.Phone is { } p ? Loc.F("Camera_OnPhone", PhoneName(p)) : "";
            return string.Join(" · ", new[] { phone, details }.Where(s => s.Length > 0));
        }
    }

    public string ErrorText => Status?.Error is { Length: > 0 } e ? Loc.F("Camera_Error", e) : "";

    public string StartText => Loc.T(IsAsking ? "Camera_ConfirmOnPhone" : "Camera_Start");

    /// <summary>Mode reported by the agent; before the first answer the one this Windows should have.</summary>
    public string Mode => Status?.Mode is CameraStates.ModeVcam or CameraStates.ModeObs
        ? Status.Mode
        : CameraModule.ExpectedMode(_modules.WindowsBuild);

    public bool IsVcam => Mode == CameraStates.ModeVcam;
    public bool IsObs => Mode == CameraStates.ModeObs;
    public string? ObsUrl => Status?.ObsUrl is { Length: > 0 } u ? u : null;
    public string ObsUrlText => ObsUrl ?? Loc.T("Camera_ObsUrlNone");

    // ---- the network (spec 1.3 §8, variant 1) ----

    private CameraNetwork? Net => Status?.Network;
    private string NetName => Net?.Name is { Length: > 0 } n ? n : Loc.T("Camera_NetworkNoName");

    /// <summary>A public network nobody confirmed: «Это ваша сеть? Запомнить».</summary>
    public bool NetworkAsk => ShowControls && Net?.Verdict == CameraStates.NetworkAsk && Net.GatewayMac is { Length: > 0 };
    public bool NetworkClosed => ShowControls && Net?.Verdict == CameraStates.NetworkClosed;

    /// <summary>A public network the person confirmed earlier: said, with «Забыть».</summary>
    public bool NetworkTrusted => ShowControls && Net is { Verdict: CameraStates.NetworkOpen, Category: CameraStates.NetworkPublic, GatewayMac: { Length: > 0 } mac }
                                  && Status?.TrustedNetworks?.Any(t => string.Equals(t.GatewayMac, mac, StringComparison.OrdinalIgnoreCase)) == true;

    public string NetworkAskText => Loc.F("Camera_NetworkAsk", NetName);
    public string NetworkClosedText => Loc.F("Camera_NetworkClosed", NetName);
    public string NetworkTrustedText => Loc.F("Camera_NetworkTrusted", NetName);

    private bool CanTrustNetwork() => !Busy && NetworkAsk;

    [RelayCommand(CanExecute = nameof(CanTrustNetwork))]
    private async Task TrustNetwork()
    {
        if (Net?.GatewayMac is not { Length: > 0 } mac) return;
        Busy = true;
        try
        {
            var r = await Session.Admin.TrustNetworkAsync(mac);
            Say(r.Ok ? Loc.F("Camera_NetworkRemembered", NetName) : Loc.F("Camera_OpFailed", r.Error ?? "?"), !r.Ok);
            await RefreshAsync();
        }
        catch (AdminException e) { Say(Loc.F("Camera_OpFailed", e.Message), true); }
        finally { Busy = false; }
    }

    private bool CanForgetNetwork() => !Busy && NetworkTrusted && IsOff;

    [RelayCommand(CanExecute = nameof(CanForgetNetwork))]
    private async Task ForgetNetwork()
    {
        if (Net?.GatewayMac is not { Length: > 0 } mac) return;
        Busy = true;
        try
        {
            var r = await Session.Admin.ForgetNetworkAsync(mac);
            Say(r.Ok ? "" : Loc.F("Camera_OpFailed", r.Error ?? "?"), !r.Ok);
            await RefreshAsync();
        }
        catch (AdminException e) { Say(Loc.F("Camera_OpFailed", e.Message), true); }
        finally { Busy = false; }
    }

    public string NoticeText =>
        !ModuleInstalled ? Loc.T("Camera_NoModule")
        : !AgentOnline ? Loc.T("Agent_NeededForThis")
        : Unavailable ? Loc.T("Camera_Unavailable")
        : "";

    public IReadOnlyList<Choice> Facings => CameraSettings.Facings.Select(f => new Choice(f, Loc.T("Camera_Facing_" + f))).ToList();
    public IReadOnlyList<Choice> Qualities => CameraSettings.Qualities.Select(q => new Choice(q, Loc.T("Camera_Quality_" + q))).ToList();

    /// <summary>front | back; a camera id written by hand in config.json is kept and shown as is.</summary>
    public string Facing
    {
        get => Session.Config.Camera?.Camera ?? CameraSettings.Front;
        set
        {
            if (_building || value is null || value == Facing) return;
            Session.Checkpoint();
            (Session.Config.Camera ??= new CameraSettings()).Camera = value;
            OnPropertyChanged();
        }
    }

    public string Quality
    {
        get => Session.Config.Camera?.Quality ?? CameraSettings.Quality720;
        set
        {
            if (_building || value is null || value == Quality) return;
            Session.Checkpoint();
            (Session.Config.Camera ??= new CameraSettings()).Quality = value;
            OnPropertyChanged();
        }
    }

    partial void OnStatusChanged(CameraStatus? value) => NotifyState();
    partial void OnUnavailableChanged(bool value) => NotifyState();

    private void NotifyState()
    {
        foreach (var p in new[]
                 {
                     nameof(AgentOnline), nameof(ModuleInstalled), nameof(ShowControls), nameof(State), nameof(IsOff), nameof(IsAsking),
                     nameof(IsOn), nameof(StateLevel), nameof(StateText), nameof(DetailsText), nameof(ErrorText), nameof(StartText),
                     nameof(Mode), nameof(IsVcam), nameof(IsObs), nameof(ObsUrl), nameof(ObsUrlText), nameof(NoticeText),
                     nameof(NetworkAsk), nameof(NetworkClosed), nameof(NetworkTrusted), nameof(NetworkAskText), nameof(NetworkClosedText),
                     nameof(NetworkTrustedText),
                 })
            OnPropertyChanged(p);
        TrustNetworkCommand.NotifyCanExecuteChanged();
        ForgetNetworkCommand.NotifyCanExecuteChanged();
        StartCommand.NotifyCanExecuteChanged();
        StopCommand.NotifyCanExecuteChanged();
        TestCommand.NotifyCanExecuteChanged();
        CopyObsUrlCommand.NotifyCanExecuteChanged();
    }

    public override void Rebuild()
    {
        _building = true;
        try
        {
            Phones.Clear();
            foreach (var p in Session.Phones.Where(p => !p.IsDraft)) Phones.Add(new CameraPhoneItem(this, p.Id, p.Name));
            OnPropertyChanged(nameof(HasPhones));
            AllowedChanged();
            OnPropertyChanged(nameof(Facings));
            OnPropertyChanged(nameof(Qualities));
            OnPropertyChanged(nameof(Facing));
            OnPropertyChanged(nameof(Quality));
            OnPropertyChanged(nameof(ShowSaveFirst));
            NotifyState();
        }
        finally { _building = false; }
    }

    /// <summary>The phone choice offers only phones with the camera allowed.</summary>
    public void AllowedChanged()
    {
        string? keep = SelectedPhone?.Id ?? Status?.Phone;
        AllowedPhones.Clear();
        foreach (var p in Phones.Where(p => p.Allowed)) AllowedPhones.Add(new Choice(p.Id, p.Name));
        SelectedPhone = AllowedPhones.FirstOrDefault(c => c.Id == keep) ?? AllowedPhones.FirstOrDefault();
        OnPropertyChanged(nameof(HasAllowedPhones));
    }

    private string PhoneName(string id) => Phones.FirstOrDefault(p => p.Id == id)?.Name ?? id;

    public override void Activated()
    {
        Rebuild();
        _timer.Start();
        _ = RefreshAsync();
    }

    public override void Deactivated() => _timer.Stop();

    public async Task RefreshAsync()
    {
        if (!Session.AgentOnline)
        {
            Status = null;
            Unavailable = false;
            return;
        }
        try
        {
            Status = await Session.Admin.GetCameraAsync();
            Unavailable = false;
        }
        catch (AdminException e) when (e.AgentTooOld)
        {
            // an agent without the camera answers 404: «модуль недоступен», nothing else breaks
            Status = null;
            Unavailable = true;
        }
        catch (AdminException)
        {
            Status = null;
        }
    }

    private void Say(string text, bool error = false)
    {
        Message = text;
        MessageIsError = error;
    }

    private bool CanStart() => !Busy && ShowControls && IsOff && SelectedPhone is not null && !NetworkAsk && !NetworkClosed;

    /// <summary>«Включить»: the agent asks the phone; nothing streams until a person says «Да» there.</summary>
    [RelayCommand(CanExecute = nameof(CanStart))]
    private async Task Start()
    {
        if (SelectedPhone is not { } phone) return;
        Busy = true;
        try
        {
            var r = await Session.Admin.StartCameraAsync(phone.Id);
            if (r.Ok) Say(Loc.T("Camera_ConfirmHint"));
            else Say(Loc.F("Camera_OpFailed", r.Error ?? "?"), true);
            await RefreshAsync();
        }
        catch (AdminException e) { Say(Loc.F("Camera_OpFailed", e.Message), true); }
        finally { Busy = false; }
    }

    private bool CanStop() => !Busy && ShowControls && !IsOff;

    [RelayCommand(CanExecute = nameof(CanStop))]
    private async Task Stop()
    {
        Busy = true;
        try
        {
            var r = await Session.Admin.StopCameraAsync();
            Say(r.Ok ? "" : Loc.F("Camera_OpFailed", r.Error ?? "?"), !r.Ok);
            await RefreshAsync();
        }
        catch (AdminException e) { Say(Loc.F("Camera_OpFailed", e.Message), true); }
        finally { Busy = false; }
    }

    private bool CanTest() => !Busy && ModuleInstalled && IsVcam;

    /// <summary>«Проверить» (Windows 11): 5 s of the «Ven4Docking» camera; without it the Windows Camera app opens.</summary>
    [RelayCommand(CanExecute = nameof(CanTest))]
    private async Task Test()
    {
        Busy = true;
        try
        {
            Say("");
            bool shown = await CameraPreviewWindow.TryShowAsync(Application.Current.MainWindow, TimeSpan.FromSeconds(5));
            if (!shown)
            {
                Process.Start(new ProcessStartInfo("microsoft.windows.camera:") { UseShellExecute = true });
                Say(Loc.T("Camera_TestOpenedApp"));
            }
        }
        catch (Exception e) when (e is System.ComponentModel.Win32Exception or InvalidOperationException)
        {
            Say(Loc.F("Camera_OpFailed", e.Message), true);
        }
        finally { Busy = false; }
    }

    private bool CanCopyObsUrl() => ObsUrl is not null;

    [RelayCommand(CanExecute = nameof(CanCopyObsUrl))]
    private void CopyObsUrl()
    {
        if (ObsUrl is not { } url) return;
        try
        {
            Clipboard.SetText(url);
            Say(Loc.T("Camera_Copied"));
        }
        catch (System.Runtime.InteropServices.COMException e) { Say(Loc.F("Camera_OpFailed", e.Message), true); }
    }
}
