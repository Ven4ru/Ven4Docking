using System.Text.Json;
using System.Text.RegularExpressions;
using Ven4Docking.Core.Net;

namespace Ven4Docking.Core.Modules;

/// <summary>
/// Names and places of the optional monitor module (spec 1.4 §4.1, §13; contract SEAMS §1): the signed Virtual Display
/// Driver files in <c>&lt;folder&gt;\modules\monitor\driver\</c> and <c>module.json</c>. Like the camera, no shortcuts and
/// no Start menu entry; the driver itself is set up by <c>ven4docking-agent.exe --monitor install</c> (administrator).
/// </summary>
public static partial class MonitorModule
{
    public const string Id = "monitor";
    public const string DriverDir = "driver";

    public const string InfName = DriverDir + "/MttVDD.inf";
    public const string DllName = DriverDir + "/MttVDD.dll";
    public const string CatName = DriverDir + "/mttvdd.cat";
    public const string SettingsName = DriverDir + "/vdd_settings.xml";
    public const string LicenseName = DriverDir + "/LICENSE";

    public const string InstallArgs = "--monitor install";
    public const string RemoveArgs = "--monitor remove";

    /// <summary>Environment variable of the agent for development runs: the module folder to use.</summary>
    public const string ModuleDirVariable = "VEN4DOCKING_MONITOR_MODULE";

    /// <summary>
    /// Windows 10 gets the module only if the driver, capture and touch work on the W10-22H2 test VM (spec 1.4 §12).
    /// Until that check passes the editor shows «Монитор — только Windows 11» there. One switch for the whole editor.
    /// </summary>
    public static bool AllowWindows10 { get; set; }

    /// <summary>The driver files the agent installs; the package must have them.</summary>
    public static readonly IReadOnlyList<string> DriverFiles = new[] { InfName, DllName, CatName };

    /// <summary>Files a package may carry besides module.json; nothing else is accepted.</summary>
    public static readonly IReadOnlyList<string> PackageFiles = new[] { InfName, DllName, CatName, SettingsName, LicenseName };

    /// <summary>Files a package must carry (the licence is welcome but not required).</summary>
    public static readonly IReadOnlyList<string> RequiredFiles = new[] { InfName, DllName, CatName, SettingsName };

    public const long MaxFileBytes = 32L * 1024 * 1024;

    public static string PackageName(string version) => $"Ven4Docking-Monitor-{version}.zip";

    [GeneratedRegex(@"^Ven4Docking-Monitor-(?<v>\d{1,5}\.\d{1,5}\.\d{1,5})\.zip$")]
    private static partial Regex PackagePattern();

    /// <summary>«Ven4Docking-Monitor-1.4.0.zip» → «1.4.0»; null for any other name.</summary>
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

    public static string ModuleDir(string installRoot) => Path.Combine(installRoot, CameraModule.ModulesDir, Id);

    /// <summary>Path of a package file (<c>driver/MttVDD.inf</c>) inside a module folder.</summary>
    public static string FilePath(string moduleDir, string name) => Path.Combine(moduleDir, name.Replace('/', Path.DirectorySeparatorChar));

    public static bool IsSupported(int windowsBuild) => CameraModule.IsWindows11(windowsBuild) || AllowWindows10;

    /// <summary>Same rule as the camera: the editor's own Ven4Docking folder, or a development folder.</summary>
    public static ModuleLocation Locate(string editorDir, string localAppData, bool homeOverridden, string home,
        Func<string, bool>? exists = null, string? moduleDirOverride = null) =>
        CameraModule.Locate(editorDir, localAppData, homeOverridden, home, exists, moduleDirOverride, Id);

    /// <summary>Where <c>--monitor install</c> copies the driver (spec 1.4 §4.1, step 1).</summary>
    public static string InstalledDriverDir =>
        Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData), "Ven4Docking", "vdd", DriverDir);

    /// <summary>See <see cref="CameraModule.AgentLagsBehind"/>.</summary>
    public static bool AgentLagsBehind(bool installedHere, bool agentOnline, bool agentWithoutMonitor, bool agentSeesModule) =>
        agentOnline && !agentWithoutMonitor && installedHere != agentSeesModule;
}

/// <summary>
/// <c>module.json</c> of the monitor module (SEAMS §1):
/// <c>{"module":"monitor","version":"1.4.0","requires":"1.4.0","files":{"driver/MttVDD.inf":"&lt;sha256&gt;",…}}</c>.
/// The camera's names <c>id</c> / <c>minVen4Docking</c> are accepted too (build.ps1 writes both forms).
/// </summary>
public sealed record MonitorManifest(string Version, string Requires, IReadOnlyDictionary<string, string> Files)
{
    public const long MaxBytes = 64 * 1024;

    /// <summary>Null with <paramref name="error"/> set when the text is not a valid monitor module manifest.</summary>
    public static MonitorManifest? Parse(string json, out string? error)
    {
        error = null;
        try
        {
            using var doc = JsonDocument.Parse(json.TrimStart('﻿'));
            var root = doc.RootElement;
            if (root.ValueKind != JsonValueKind.Object) return Fail("not an object", out error);
            string? id = Str(root, "module") ?? Str(root, "id");
            string? version = Str(root, "version");
            string? requires = Str(root, "requires") ?? Str(root, "minVen4Docking");
            if (id != MonitorModule.Id) return Fail("module", out error);
            if (version is null || !CameraModule.VersionPattern().IsMatch(version)) return Fail("version", out error);
            if (requires is null || !CameraModule.VersionPattern().IsMatch(requires)) return Fail("requires", out error);
            if (!root.TryGetProperty("files", out var files) || files.ValueKind != JsonValueKind.Object) return Fail("files", out error);

            var map = new Dictionary<string, string>(StringComparer.Ordinal);
            foreach (var f in files.EnumerateObject())
            {
                if (!MonitorModule.PackageFiles.Contains(f.Name)) return Fail("file " + f.Name, out error);
                string? hash = f.Value.ValueKind == JsonValueKind.String ? f.Value.GetString() : null;
                if (hash is null || !Regex.IsMatch(hash, "^[0-9a-fA-F]{64}$")) return Fail("sha256 " + f.Name, out error);
                map[f.Name] = hash.ToLowerInvariant();
            }
            var absent = MonitorModule.RequiredFiles.FirstOrDefault(n => !map.ContainsKey(n));
            if (absent is not null) return Fail("no " + absent, out error);
            return new MonitorManifest(version, requires, map);
        }
        catch (JsonException e) { return Fail(e.Message, out error); }
    }

    private static MonitorManifest? Fail(string why, out string? error)
    {
        error = why;
        return null;
    }

    private static string? Str(JsonElement o, string name) =>
        o.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString()?.Trim() : null;

    /// <summary>The installed module of a Ven4Docking folder; null when there is none or it is unreadable.</summary>
    public static MonitorManifest? ReadInstalled(string installRoot)
    {
        string file = Path.Combine(MonitorModule.ModuleDir(installRoot), CameraModule.ManifestName);
        try
        {
            if (!File.Exists(file) || new FileInfo(file).Length > MaxBytes) return null;
            return Parse(File.ReadAllText(file), out _);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return null; }
    }

    /// <summary>The module needs a newer Ven4Docking than <paramref name="current"/>.</summary>
    public bool NeedsNewer(System.Version current) =>
        System.Version.Parse(Requires) > new System.Version(current.Major, Math.Max(current.Minor, 0), Math.Max(current.Build, 0));
}
