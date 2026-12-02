using Ven4Docking.Core.Adb;

namespace Ven4Docking.Core.Modules;

/// <summary>Camera module on one phone: <c>ru.ven4tools.docking.camera</c> installed or not, and its versionName.</summary>
public sealed record PhoneModuleState(bool Installed, string? Version = null, string ErrorKind = AdbErrors.None)
{
    public bool Failed => ErrorKind != AdbErrors.None;
}

/// <summary>
/// The phone part of the camera module (spec 1.3 §3): installed and removed from the PC over adb, the same way the
/// launcher is updated (<see cref="LauncherInstaller"/>). The launcher itself never installs anything.
/// </summary>
public static class CameraPhoneModule
{
    /// <summary><c>pm list packages &lt;filter&gt;</c>: the filter is a substring, so the exact line is checked.</summary>
    public static AdbCommand ListQuery() => AdbCommand.Shell("pm", "list", "packages", CameraModule.PhonePackage);

    public static AdbCommand VersionQuery() => AdbCommand.Shell("dumpsys", "package", CameraModule.PhonePackage);

    public static AdbCommand Install(string apkPath) => WizardCommandBuilder.Install(apkPath);

    public static AdbCommand Uninstall() => new(new[] { "uninstall", CameraModule.PhonePackage });

    public static bool ParseInstalled(string output) =>
        output.Split('\n').Any(l => l.Trim() == "package:" + CameraModule.PhonePackage);

    public static async Task<PhoneModuleState> QueryAsync(AdbClient adb, string serial, CancellationToken ct = default)
    {
        var list = await adb.RunAsync(serial, ListQuery(), ct: ct).ConfigureAwait(false);
        if (!ParseInstalled(list.StdOut))
        {
            string kind = list.ExitCode == 0 ? AdbErrors.None : AdbErrors.Classify(list.Output);
            if (list.ExitCode != 0 && kind == AdbErrors.None) kind = AdbErrors.Other;
            return new PhoneModuleState(false, ErrorKind: kind);
        }
        var info = await adb.RunAsync(serial, VersionQuery(), ct: ct).ConfigureAwait(false);
        return new PhoneModuleState(true, WizardCommandBuilder.ParseVersionName(info.StdOut));
    }

    /// <summary><c>adb install -r</c> of the module APK; the version is read back.</summary>
    public static async Task<LauncherInstallResult> InstallAsync(AdbClient adb, string serial, string apkPath, CancellationToken ct = default)
    {
        var r = await adb.RunAsync(serial, Install(apkPath), AdbClient.InstallTimeout, ct).ConfigureAwait(false);
        string kind = AdbErrors.Classify(r.Output);
        if (kind != AdbErrors.None || !r.Output.Contains("Success", StringComparison.Ordinal))
            return new LauncherInstallResult(false, kind == AdbErrors.None ? AdbErrors.Other : kind, FirstLine(r.Output));
        var info = await adb.RunAsync(serial, VersionQuery(), ct: ct).ConfigureAwait(false);
        return new LauncherInstallResult(true, InstalledVersion: WizardCommandBuilder.ParseVersionName(info.StdOut));
    }

    /// <summary><c>adb uninstall ru.ven4tools.docking.camera</c>: the launcher keeps working without it.</summary>
    public static async Task<LauncherInstallResult> UninstallAsync(AdbClient adb, string serial, CancellationToken ct = default)
    {
        var r = await adb.RunAsync(serial, Uninstall(), AdbClient.InstallTimeout, ct).ConfigureAwait(false);
        if (r.Output.Contains("Success", StringComparison.Ordinal)) return new LauncherInstallResult(true);
        string kind = AdbErrors.Classify(r.Output);
        return new LauncherInstallResult(false, kind == AdbErrors.None ? AdbErrors.Other : kind, FirstLine(r.Output));
    }

    private static string FirstLine(string s)
    {
        foreach (var line in s.Split('\n'))
        {
            string t = line.Trim();
            if (t.Length > 0 && !t.StartsWith("Performing", StringComparison.Ordinal)) return t;
        }
        return s.Trim();
    }
}
