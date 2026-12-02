using System.ComponentModel;
using System.Diagnostics;
using Ven4Docking.Core.Admin;
using Ven4Docking.Core.Net;

namespace Ven4Docking.Core.Modules;

/// <summary>
/// <c>ven4docking-agent.exe --camera install|remove</c> run elevated (spec 1.3 §5.2, §11), the same way as
/// <see cref="FirewallRepair"/>: the agent copies the DLL to %ProgramData%\Ven4Docking\vcam\ and writes (or deletes)
/// the CLSID in HKLM. Exit code 0 = done.
/// </summary>
public static class CameraRegistration
{
    public static readonly TimeSpan Timeout = TimeSpan.FromMinutes(2);

    public static ProcessStartInfo StartInfo(string agentExe, bool install) => new(agentExe, install ? CameraModule.InstallArgs : CameraModule.RemoveArgs)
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
/// «Модули» → «Камера» on the PC: install / update from GitHub or a file, register the virtual camera on Windows 11
/// (one administrator prompt), remove. UI-free so the order of steps is unit-tested.
/// </summary>
public sealed class CameraModuleManager
{
    private readonly IElevatedRunner _runner;
    private readonly Func<CancellationToken, Task>? _reload;

    /// <param name="reload">POST /admin/reload; failures (agent not running) are ignored: the agent reads the module at start.</param>
    public CameraModuleManager(ModuleLocation location, int windowsBuild, IElevatedRunner runner, Func<CancellationToken, Task>? reload = null)
    {
        Location = location;
        WindowsBuild = windowsBuild;
        _runner = runner;
        _reload = reload;
    }

    public ModuleLocation Location { get; }
    public int WindowsBuild { get; }
    public bool UsesVirtualCamera => CameraModule.IsWindows11(WindowsBuild);

    public ModuleManifest? Installed => ModuleManifest.ReadInstalled(Location.InstallRoot);

    /// <summary>
    /// Downloads the module package of a GitHub release and checks it against SHA256SUMS (GitHub addresses only).
    /// On success <see cref="UpdateDownload.SetupPath"/> is the verified zip.
    /// </summary>
    public static async Task<UpdateDownload> DownloadAsync(UpdateInstaller installer, IReadOnlyList<ReleaseAsset> assets,
        IProgress<DownloadProgress>? progress = null, CancellationToken ct = default)
    {
        var asset = CameraModule.FindPackage(assets);
        if (asset is null) return new UpdateDownload(UpdateDownloadError.NoAsset, Detail: CameraModule.PackageName("X.Y.Z"));
        string version = CameraModule.PackageVersion(asset.Name)!;
        return await installer.DownloadAssetAsync(asset.Name, "camera-" + version, assets, progress, ct).ConfigureAwait(false);
    }

    public static ModuleError FromDownload(UpdateDownloadError e) => e switch
    {
        UpdateDownloadError.None => ModuleError.None,
        UpdateDownloadError.NoAsset => ModuleError.NoPackage,
        UpdateDownloadError.NoChecksum => ModuleError.NoChecksum,
        UpdateDownloadError.BadHost => ModuleError.BadHost,
        UpdateDownloadError.HashMismatch => ModuleError.HashMismatch,
        UpdateDownloadError.Disk => ModuleError.Disk,
        UpdateDownloadError.Cancelled => ModuleError.Cancelled,
        _ => ModuleError.Network,
    };

    /// <summary>
    /// Install or update from a zip. <paramref name="fromUserFile"/>: a file picked by the user, also checked against a
    /// SHA256SUMS lying next to it (a downloaded package was already checked by <see cref="DownloadAsync"/>).
    /// On Windows 11 the virtual camera is then registered (one UAC prompt); declining keeps the files and returns
    /// <see cref="ModuleError.Declined"/> with the manifest, so «Зарегистрировать» can be offered.
    /// </summary>
    public async Task<ModuleResult> InstallAsync(string zipPath, Version current, bool fromUserFile, CancellationToken ct = default)
    {
        if (fromUserFile)
        {
            var sums = CameraPackage.VerifyAgainstSums(zipPath, out _);
            if (!sums.Ok) return sums;
        }
        var installed = await CameraPackage.InstallAsync(zipPath, Location.InstallRoot, current, ct).ConfigureAwait(false);
        if (!installed.Ok) return installed;

        var result = installed;
        // an update asks for administrator rights only when the camera DLL itself changed
        if (UsesVirtualCamera && !RegisteredDllMatches(installed.Manifest))
        {
            var reg = await CameraRegistration.RunAsync(Location.AgentExe, install: true, _runner, ct).ConfigureAwait(false);
            if (!reg.Ok) result = reg with { Manifest = installed.Manifest };
        }
        await ReloadAsync(ct).ConfigureAwait(false);
        return result;
    }

    /// <summary>Copy of the DLL that Frame Server loads (written by <c>--camera install</c>).</summary>
    public static string RegisteredDllPath =>
        Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData), "Ven4Docking", "vcam", CameraModule.DllName);

    /// <summary>True when the registered DLL is already the one of <paramref name="manifest"/> (same SHA-256).</summary>
    public static bool RegisteredDllMatches(ModuleManifest? manifest, string? dllPath = null)
    {
        if (manifest is null || !manifest.Files.TryGetValue(CameraModule.DllName, out var want)) return false;
        string path = dllPath ?? RegisteredDllPath;
        if (!File.Exists(path)) return false;
        try
        {
            using var f = File.OpenRead(path);
            return string.Equals(Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(f)), want, StringComparison.OrdinalIgnoreCase);
        }
        catch (IOException) { return false; }
        catch (UnauthorizedAccessException) { return false; }
    }

    /// <summary>Registers the virtual camera again (after the prompt was declined or the agent was missing).</summary>
    public async Task<ModuleResult> RegisterAsync(CancellationToken ct = default)
    {
        var manifest = Installed;
        if (manifest is null) return new ModuleResult(ModuleError.BadManifest, CameraModule.ManifestName);
        var reg = await CameraRegistration.RunAsync(Location.AgentExe, install: true, _runner, ct).ConfigureAwait(false);
        await ReloadAsync(ct).ConfigureAwait(false);
        return reg with { Manifest = manifest };
    }

    /// <summary>
    /// Removes the module: on Windows 11 (or whenever the agent reports a registered camera) the DLL and the CLSID go
    /// first, with one UAC prompt; declined or failed → the files stay, so nothing is left half-removed.
    /// </summary>
    public async Task<ModuleResult> RemoveAsync(bool vcamRegistered, CancellationToken ct = default)
    {
        if (UsesVirtualCamera || vcamRegistered)
        {
            var reg = await CameraRegistration.RunAsync(Location.AgentExe, install: false, _runner, ct).ConfigureAwait(false);
            if (!reg.Ok) return reg;
        }
        var removed = CameraPackage.RemoveFiles(Location.InstallRoot);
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
