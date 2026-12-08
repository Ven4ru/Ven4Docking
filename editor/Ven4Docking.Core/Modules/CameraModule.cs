using System.Text.Json;
using System.Text.RegularExpressions;
using Ven4Docking.Core.Models;
using Ven4Docking.Core.Net;

namespace Ven4Docking.Core.Modules;

/// <summary>
/// Names and places of the optional camera module (spec 1.3 §5.1, §11). The module lives inside the Ven4Docking folder
/// (<c>&lt;folder&gt;\modules\camera\</c>): no shortcuts, no Start menu entry, no entry in «Programs and Features».
/// </summary>
public static partial class CameraModule
{
    public const string Id = "camera";
    public const string ModulesDir = "modules";
    public const string ManifestName = "module.json";
    public const string DllName = "ven4docking-vcam.dll";
    public const string ApkName = "ven4docking-camera.apk";
    public const string AgentExeName = "ven4docking-agent.exe";

    /// <summary>The phone part: a separate APK without a launcher icon, same signing key as the launcher.</summary>
    public const string PhonePackage = "ru.ven4tools.docking.camera";

    public const string InstallArgs = "--camera install";
    public const string RemoveArgs = "--camera remove";

    /// <summary>MFCreateVirtualCamera exists from Windows 11 (build 22000); Windows 10 uses the OBS path.</summary>
    public const int Windows11Build = 22000;

    /// <summary>Files a package carries besides module.json; nothing else is accepted.</summary>
    public static readonly IReadOnlyList<string> PackageFiles = new[] { DllName, ApkName };

    public const long MaxManifestBytes = 64 * 1024;
    public const long MaxFileBytes = 200L * 1024 * 1024;

    public static string PackageName(string version) => $"Ven4Docking-Camera-{version}.zip";

    [GeneratedRegex(@"^Ven4Docking-Camera-(?<v>\d{1,5}\.\d{1,5}\.\d{1,5})\.zip$")]
    private static partial Regex PackagePattern();

    [GeneratedRegex(@"^\d{1,5}\.\d{1,5}\.\d{1,5}$")]
    internal static partial Regex VersionPattern();

    /// <summary>«Ven4Docking-Camera-1.3.0.zip» → «1.3.0»; null for any other name.</summary>
    public static string? PackageVersion(string? fileName)
    {
        var m = PackagePattern().Match(fileName ?? "");
        return m.Success ? m.Groups["v"].Value : null;
    }

    /// <summary>The module package of a release (the highest version if there are several).</summary>
    public static ReleaseAsset? FindPackage(IReadOnlyList<ReleaseAsset> assets) =>
        assets.Where(a => PackageVersion(a.Name) is not null)
            .OrderByDescending(a => Version.Parse(PackageVersion(a.Name)!))
            .FirstOrDefault();

    public static string ModuleDir(string installRoot) => Path.Combine(installRoot, ModulesDir, Id);

    public static bool IsWindows11(int build) => build >= Windows11Build;

    /// <summary>
    /// The agent has not caught up with the module folder yet (it reads module.json again only every few seconds):
    /// installed here but not seen by the agent, or removed here but still seen. «Модули» asks the agent again until
    /// they agree. Not while the agent is offline or has no camera at all (an older agent).
    /// </summary>
    public static bool AgentLagsBehind(bool installedHere, bool agentOnline, bool agentWithoutCamera, bool agentSeesModule) =>
        agentOnline && !agentWithoutCamera && installedHere != agentSeesModule;

    /// <summary>Windows build of this PC (the editor runs on 10/11, so the major version is always 10).</summary>
    public static int CurrentWindowsBuild => Environment.OSVersion.Version.Build;

    /// <summary>What the agent should report for this Windows: vcam on 11, obs on 10.</summary>
    public static string ExpectedMode(int build) => IsWindows11(build) ? CameraStates.ModeVcam : CameraStates.ModeObs;

    /// <summary>
    /// The Ven4Docking folder the module goes into and the agent that registers it. An agent next to the editor wins
    /// (installed copy, portable zip). A development run (<c>VEN4DOCKING_HOME</c> set) never touches the installed
    /// program: it uses <c>&lt;home&gt;\app</c>, or the folder of <c>VEN4DOCKING_CAMERA_MODULE</c> (…\modules\camera) that a
    /// development agent is pointed at.
    /// </summary>
    public static ModuleLocation Locate(string editorDir, string localAppData, bool homeOverridden, string home,
        Func<string, bool>? exists = null, string? moduleDirOverride = null, string moduleId = Id)
    {
        exists ??= File.Exists;
        string besideEditor = Path.Combine(editorDir, AgentExeName);
        if (exists(besideEditor)) return new ModuleLocation(editorDir, besideEditor);
        string root = homeOverridden ? Path.Combine(home, "app") : Path.Combine(localAppData, "Programs", "Ven4Docking");
        if (homeOverridden && RootOfModuleDir(moduleDirOverride, moduleId) is { } devRoot) root = devRoot;
        string agent = Path.Combine(root, AgentExeName);
        return new ModuleLocation(root, exists(agent) ? agent : null);
    }

    /// <summary>Environment variable of the agent for development runs: the module folder to use.</summary>
    public const string ModuleDirVariable = "VEN4DOCKING_CAMERA_MODULE";

    /// <summary>«X:\dev\app\modules\camera» → «X:\dev\app»; null for anything that is not a …\modules\camera folder.</summary>
    public static string? RootOfModuleDir(string? moduleDir, string moduleId = Id)
    {
        if (string.IsNullOrWhiteSpace(moduleDir)) return null;
        var dir = new DirectoryInfo(Path.GetFullPath(moduleDir.Trim()));
        return dir.Name.Equals(moduleId, StringComparison.OrdinalIgnoreCase)
            && dir.Parent is { } modules && modules.Name.Equals(ModulesDir, StringComparison.OrdinalIgnoreCase)
            && modules.Parent is { } root
            ? root.FullName
            : null;
    }
}

/// <param name="InstallRoot">The Ven4Docking folder (modules\camera goes inside).</param>
/// <param name="AgentExe">ven4docking-agent.exe there; null when not found (the elevated step cannot run).</param>
public sealed record ModuleLocation(string InstallRoot, string? AgentExe)
{
    public string ModuleDir => CameraModule.ModuleDir(InstallRoot);
}

/// <summary>
/// <c>module.json</c>: <c>{"id":"camera","version":"1.3.0","minVen4Docking":"1.3.0","files":{"ven4docking-vcam.dll":"&lt;sha256&gt;",…}}</c>.
/// </summary>
public sealed record ModuleManifest(string Id, string Version, string MinVen4Docking, IReadOnlyDictionary<string, string> Files)
{
    /// <summary>Null with <paramref name="error"/> set when the text is not a valid camera module manifest.</summary>
    public static ModuleManifest? Parse(string json, out string? error)
    {
        error = null;
        try
        {
            using var doc = JsonDocument.Parse(json);
            var root = doc.RootElement;
            if (root.ValueKind != JsonValueKind.Object) return Fail("not an object", out error);
            string? id = Str(root, "id");
            string? version = Str(root, "version");
            string? min = Str(root, "minVen4Docking");
            if (id != CameraModule.Id) return Fail("id", out error);
            if (version is null || !CameraModule.VersionPattern().IsMatch(version)) return Fail("version", out error);
            if (min is null || !CameraModule.VersionPattern().IsMatch(min)) return Fail("minVen4Docking", out error);
            if (!root.TryGetProperty("files", out var files) || files.ValueKind != JsonValueKind.Object) return Fail("files", out error);

            var map = new Dictionary<string, string>(StringComparer.Ordinal);
            foreach (var f in files.EnumerateObject())
            {
                if (!CameraModule.PackageFiles.Contains(f.Name)) return Fail("file " + f.Name, out error);
                string? hash = f.Value.ValueKind == JsonValueKind.String ? f.Value.GetString() : null;
                if (hash is null || !Regex.IsMatch(hash, "^[0-9a-fA-F]{64}$")) return Fail("sha256 " + f.Name, out error);
                map[f.Name] = hash.ToLowerInvariant();
            }
            var absent = CameraModule.PackageFiles.FirstOrDefault(n => !map.ContainsKey(n));
            if (absent is not null) return Fail("no " + absent, out error);
            return new ModuleManifest(id, version, min, map);
        }
        catch (JsonException e) { return Fail(e.Message, out error); }
    }

    private static ModuleManifest? Fail(string why, out string? error)
    {
        error = why;
        return null;
    }

    private static string? Str(JsonElement o, string name) =>
        o.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString()?.Trim() : null;

    /// <summary>The installed module of a Ven4Docking folder; null when there is none or it is unreadable.</summary>
    public static ModuleManifest? ReadInstalled(string installRoot)
    {
        string file = Path.Combine(CameraModule.ModuleDir(installRoot), CameraModule.ManifestName);
        try
        {
            if (!File.Exists(file) || new FileInfo(file).Length > CameraModule.MaxManifestBytes) return null;
            return Parse(File.ReadAllText(file), out _);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return null; }
    }

    /// <summary>The module needs a newer Ven4Docking than <paramref name="current"/>.</summary>
    public bool NeedsNewer(System.Version current) =>
        System.Version.Parse(MinVen4Docking) > new System.Version(current.Major, Math.Max(current.Minor, 0), Math.Max(current.Build, 0));

    /// <summary>The phone APK of the installed module; null when it is missing.</summary>
    public static string? ApkPath(string installRoot)
    {
        string p = Path.Combine(CameraModule.ModuleDir(installRoot), CameraModule.ApkName);
        return File.Exists(p) ? p : null;
    }
}
