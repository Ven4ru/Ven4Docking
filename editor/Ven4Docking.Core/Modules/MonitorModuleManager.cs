using System.ComponentModel;
using System.Diagnostics;
using Ven4Docking.Core.Admin;
using Ven4Docking.Core.Net;

namespace Ven4Docking.Core.Modules;

/// <summary>
/// <c>ven4docking-agent.exe --monitor install|remove</c> run elevated (spec 1.4 §4.1, SEAMS §1–2), the same way as
/// <c>--camera install</c>: the agent copies the driver to %ProgramData%\Ven4Docking\vdd\, trusts its publisher, creates
/// the <c>Root\MttVDD</c> device and the adb firewall rule (or removes all of it). Exit code 0 = done.
/// </summary>
public static class MonitorDriverSetup
{
    public static readonly TimeSpan Timeout = TimeSpan.FromMinutes(3);

    /// <summary>How long «Удалить» / «Обновить» wait for a running monitor to be switched off before touching the driver.</summary>
    public static readonly TimeSpan StopWait = TimeSpan.FromSeconds(6);

    /// <summary>
    /// The driver must not be removed or reinstalled under a running monitor: the agent only asks its session to stop
    /// and cleans up (detaches the screen) on its own thread. Sends «stop» and waits until the agent reports no active
    /// phone, at most <paramref name="timeout"/>. true — off (or nothing was on); false — still on, or no answer.
    /// </summary>
    public static async Task<bool> StopAndWaitAsync(Func<CancellationToken, Task<string?>> active, Func<CancellationToken, Task> stop,
        TimeSpan timeout, TimeSpan poll, CancellationToken ct = default)
    {
        try
        {
            if (await active(ct).ConfigureAwait(false) is null) return true;
            await stop(ct).ConfigureAwait(false);
            var end = DateTime.UtcNow + timeout;
            while (DateTime.UtcNow < end)
            {
                await Task.Delay(poll, ct).ConfigureAwait(false);
                if (await active(ct).ConfigureAwait(false) is null) return true;
            }
        }
        catch (AdminException) { }
        return false;
    }

    public static ProcessStartInfo StartInfo(string agentExe, bool install) => new(agentExe, install ? MonitorModule.InstallArgs : MonitorModule.RemoveArgs)
    {
        UseShellExecute = true,
        Verb = "runas",
        WindowStyle = ProcessWindowStyle.Hidden,
        WorkingDirectory = Path.GetDirectoryName(agentExe) ?? "",
    };

    public static async Task<ModuleResult> RunAsync(string? agentExe, bool install, IElevatedRunner runner, CancellationToken ct = default)
    {
        if (string.IsNullOrEmpty(agentExe)) return new ModuleResult(ModuleError.AgentNotFound);
        using var cts = CancellationTokenSource.CreateLinkedTokenSource(ct);
        cts.CancelAfter(Timeout);
        try
        {
            int code = await runner.RunAsync(StartInfo(agentExe, install), cts.Token).ConfigureAwait(false);
            return code == 0 ? new ModuleResult(ModuleError.None) : new ModuleResult(ModuleError.RegisterFailed, code.ToString());
        }
        catch (Win32Exception e) when (e.NativeErrorCode == FirewallRepair.ErrorCancelled)
        {
            return new ModuleResult(ModuleError.Declined);
        }
        catch (Win32Exception e) { return new ModuleResult(ModuleError.RegisterFailed, e.Message); }
        catch (InvalidOperationException e) { return new ModuleResult(ModuleError.RegisterFailed, e.Message); }
        catch (OperationCanceledException) when (!ct.IsCancellationRequested)
        {
            return new ModuleResult(ModuleError.RegisterFailed, "timeout");
        }
    }
}

/// <summary>
/// «Модули» → «Монитор» on the PC: install / update from GitHub or a file, set the driver up (one administrator
/// prompt), remove. UI-free so the order of steps is unit-tested.
/// </summary>
public sealed class MonitorModuleManager
{
    private readonly IElevatedRunner _runner;
    private readonly Func<CancellationToken, Task>? _reload;
    private readonly string? _driverDir;

    /// <param name="reload">POST /admin/reload; failures (agent not running) are ignored: the agent reads the module at start.</param>
    /// <param name="driverDir">Where the agent keeps the installed driver (tests); default %ProgramData%\Ven4Docking\vdd\driver.</param>
    public MonitorModuleManager(ModuleLocation location, IElevatedRunner runner, Func<CancellationToken, Task>? reload = null, string? driverDir = null)
    {
        Location = location;
        _runner = runner;
        _reload = reload;
        _driverDir = driverDir;
    }

    public ModuleLocation Location { get; }

    public MonitorManifest? Installed => MonitorManifest.ReadInstalled(Location.InstallRoot);

    public string DriverDir => _driverDir ?? MonitorModule.InstalledDriverDir;

    /// <summary>The driver copy of <c>--monitor install</c> exists at all (an earlier install, maybe of another version).</summary>
    public bool DriverCopyExists => Directory.Exists(DriverDir) && Directory.EnumerateFileSystemEntries(DriverDir).Any();

    /// <summary>Downloads the module package of a GitHub release and checks it against SHA256SUMS (GitHub addresses only).</summary>
    public static async Task<UpdateDownload> DownloadAsync(UpdateInstaller installer, IReadOnlyList<ReleaseAsset> assets,
        IProgress<DownloadProgress>? progress = null, CancellationToken ct = default)
    {
        var asset = MonitorModule.FindPackage(assets);
        if (asset is null) return new UpdateDownload(UpdateDownloadError.NoAsset, Detail: MonitorModule.PackageName("X.Y.Z"));
        string version = MonitorModule.PackageVersion(asset.Name)!;
        return await installer.DownloadAssetAsync(asset.Name, "monitor-" + version, assets, progress, ct).ConfigureAwait(false);
    }

    /// <summary>
    /// Install or update from a zip. <paramref name="fromUserFile"/>: a file picked by the user, also checked against a
    /// SHA256SUMS lying next to it. Then the driver is set up with one UAC prompt — unless the agent already reports
    /// it installed (<paramref name="driverInstalled"/>) and the installed copy is this package's driver. Declining keeps
    /// the files and returns <see cref="ModuleError.Declined"/> with the manifest, so «Установить драйвер» can be offered.
    /// </summary>
    public async Task<ModuleResult> InstallAsync(string zipPath, Version current, bool fromUserFile, bool driverInstalled, CancellationToken ct = default)
    {
        if (fromUserFile)
        {
            var sums = CameraPackage.VerifyAgainstSums(zipPath, out _);
            if (!sums.Ok) return sums;
        }
        var installed = await MonitorPackage.InstallAsync(zipPath, Location.InstallRoot, current, ct).ConfigureAwait(false);
        if (!installed.Ok) return installed;

        var result = installed;
        if (!driverInstalled || !MonitorPackage.InstalledDriverMatches(installed.Monitor, DriverDir))
        {
            var setup = await MonitorDriverSetup.RunAsync(Location.AgentExe, install: true, _runner, ct).ConfigureAwait(false);
            if (!setup.Ok) result = setup with { Monitor = installed.Monitor };
        }
        await ReloadAsync(ct).ConfigureAwait(false);
        return result;
    }

    /// <summary>Sets the driver up again (after the prompt was declined, or «драйвер не отвечает»).</summary>
    public async Task<ModuleResult> InstallDriverAsync(CancellationToken ct = default)
    {
        var manifest = Installed;
        if (manifest is null) return new ModuleResult(ModuleError.BadManifest, CameraModule.ManifestName);
        var setup = await MonitorDriverSetup.RunAsync(Location.AgentExe, install: true, _runner, ct).ConfigureAwait(false);
        await ReloadAsync(ct).ConfigureAwait(false);
        return setup with { Monitor = manifest };
    }

    /// <summary>
    /// Removes the module: when a driver may be installed (<paramref name="driverPresent"/>, or its copy exists) it goes
    /// first, with one UAC prompt; declined or failed → the files stay, so nothing is left half-removed.
    /// </summary>
    public async Task<ModuleResult> RemoveAsync(bool driverPresent, CancellationToken ct = default)
    {
        if (driverPresent || DriverCopyExists)
        {
            var setup = await MonitorDriverSetup.RunAsync(Location.AgentExe, install: false, _runner, ct).ConfigureAwait(false);
            if (!setup.Ok) return setup;
        }
        var removed = MonitorPackage.RemoveFiles(Location.InstallRoot);
        await ReloadAsync(ct).ConfigureAwait(false);
        return removed;
    }

    private async Task ReloadAsync(CancellationToken ct)
    {
        if (_reload is null) return;
        try { await _reload(ct).ConfigureAwait(false); }
        catch (AdminException) { /* the agent picks the module up at its next start */ }
    }
}
