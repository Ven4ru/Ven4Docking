using System.ComponentModel;
using System.IO.Compression;
using System.Net;
using System.Security.Cryptography;
using System.Text;
using Ven4Docking.Core.Admin;
using Ven4Docking.Core.Models;
using Ven4Docking.Core.Modules;
using Ven4Docking.Core.Net;

namespace Ven4Docking.Core.Tests;

/// <summary>Builds monitor module packages in a temp folder, like tools/pack-monitor.ps1 does.</summary>
internal static class MonitorPackages
{
    public static readonly byte[] Inf = Encoding.Unicode.GetBytes("; MttVDD.inf fake " + new string('i', 500));
    public static readonly byte[] Dll = Encoding.ASCII.GetBytes("MZ fake MttVDD " + new string('d', 3000));
    public static readonly byte[] Cat = Encoding.ASCII.GetBytes("0\x82 fake catalog " + new string('c', 800));
    public static readonly byte[] Settings = Encoding.UTF8.GetBytes("<vdd_settings><monitors><count>1</count></monitors></vdd_settings>");
    public static readonly byte[] License = Encoding.ASCII.GetBytes("MIT License\n\nCopyright (c) 2024 Virtual Display\n");

    public static string Sha(byte[] b) => Convert.ToHexStringLower(SHA256.HashData(b));

    public static Dictionary<string, byte[]> Files() => new()
    {
        [MonitorModule.InfName] = Inf,
        [MonitorModule.DllName] = Dll,
        [MonitorModule.CatName] = Cat,
        [MonitorModule.SettingsName] = Settings,
        [MonitorModule.LicenseName] = License,
    };

    /// <summary>The form build.ps1 writes: the 1.4 names and the camera's names side by side.</summary>
    public static string Manifest(string version = "1.4.0", string requires = "1.4.0", IDictionary<string, byte[]>? files = null)
    {
        string list = string.Join(",", (files ?? Files()).Select(f => $"\"{f.Key}\":\"{Sha(f.Value)}\""));
        return $$$"""{"module":"monitor","id":"monitor","version":"{{{version}}}","requires":"{{{requires}}}","minVen4Docking":"{{{requires}}}","files":{{{{list}}}}}""";
    }

    public static string Create(string dir, string? manifest = null, IDictionary<string, byte[]>? files = null,
        IEnumerable<(string Name, byte[] Data)>? extra = null, string name = "Ven4Docking-Monitor-1.4.0.zip", bool folderEntry = false)
    {
        string path = Path.Combine(dir, name);
        using var zip = ZipFile.Open(path, ZipArchiveMode.Create);
        void Add(string n, byte[] data)
        {
            using var s = zip.CreateEntry(n).Open();
            s.Write(data);
        }
        if (folderEntry) zip.CreateEntry("driver/");
        Add("module.json", Encoding.UTF8.GetBytes(manifest ?? Manifest()));
        foreach (var (n, d) in files ?? Files()) Add(n, d);
        foreach (var (n, d) in extra ?? Array.Empty<(string, byte[])>()) Add(n, d);
        return path;
    }

    /// <summary>A driver copy as <c>--monitor install</c> leaves it in %ProgramData%\Ven4Docking\vdd\driver.</summary>
    public static void WriteInstalledDriver(string driverDir, byte[]? dll = null)
    {
        Directory.CreateDirectory(driverDir);
        File.WriteAllBytes(Path.Combine(driverDir, "MttVDD.inf"), Inf);
        File.WriteAllBytes(Path.Combine(driverDir, "MttVDD.dll"), dll ?? Dll);
        File.WriteAllBytes(Path.Combine(driverDir, "mttvdd.cat"), Cat);
    }
}

public class MonitorPackageNameTests
{
    [Theory]
    [InlineData("Ven4Docking-Monitor-1.4.0.zip", "1.4.0")]
    [InlineData("Ven4Docking-Monitor-12.0.31.zip", "12.0.31")]
    [InlineData("Ven4Docking-Camera-1.4.0.zip", null)]
    [InlineData("Ven4Docking-Monitor-1.4.zip", null)]
    [InlineData("Ven4Docking-Monitor-1.4.0.zip.part", null)]
    [InlineData(null, null)]
    public void Package_version_comes_only_from_the_exact_name(string? name, string? expected) =>
        Assert.Equal(expected, MonitorModule.PackageVersion(name));

    [Fact]
    public void The_monitor_package_is_found_next_to_the_camera_package()
    {
        var assets = new[]
        {
            new ReleaseAsset("Ven4Docking-Camera-1.4.0.zip", new Uri("https://github.com/x/c"), null),
            new ReleaseAsset("Ven4Docking-Monitor-1.3.9.zip", new Uri("https://github.com/x/m1"), null),
            new ReleaseAsset("Ven4Docking-Monitor-1.4.0.zip", new Uri("https://github.com/x/m2"), null),
        };
        Assert.Equal("Ven4Docking-Monitor-1.4.0.zip", MonitorModule.FindPackage(assets)!.Name);
        Assert.Null(MonitorModule.FindPackage(assets.Take(1).ToList()));
    }

    [Fact]
    public void Module_folder_is_next_to_the_camera_and_a_dev_folder_is_recognised()
    {
        Assert.Equal(Path.Combine("X:\\V4D", "modules", "monitor"), MonitorModule.ModuleDir("X:\\V4D"));
        Assert.Equal(Path.Combine("X:\\m", "driver", "MttVDD.inf"), MonitorModule.FilePath("X:\\m", MonitorModule.InfName));

        var dev = MonitorModule.Locate("X:\\editor", "X:\\local", homeOverridden: true, "X:\\home", _ => false, "X:\\dev\\app\\modules\\monitor");
        Assert.Equal(Path.GetFullPath("X:\\dev\\app"), dev.InstallRoot);
        Assert.Null(dev.AgentExe);
        // the camera's folder is not the monitor's
        var other = MonitorModule.Locate("X:\\editor", "X:\\local", homeOverridden: true, "X:\\home", _ => false, "X:\\dev\\app\\modules\\camera");
        Assert.Equal(Path.Combine("X:\\home", "app"), other.InstallRoot);
        // the camera keeps its own rule
        Assert.Equal(Path.GetFullPath("X:\\dev\\app"),
            CameraModule.Locate("X:\\editor", "X:\\local", true, "X:\\home", _ => false, "X:\\dev\\app\\modules\\camera").InstallRoot);
    }

    [Theory]
    [InlineData(19045, false, false)]
    [InlineData(19045, true, true)]
    [InlineData(22000, false, true)]
    [InlineData(26300, false, true)]
    public void Windows_10_is_one_switch(int build, bool allowW10, bool supported)
    {
        bool keep = MonitorModule.AllowWindows10;
        try
        {
            MonitorModule.AllowWindows10 = allowW10;
            Assert.Equal(supported, MonitorModule.IsSupported(build));
        }
        finally { MonitorModule.AllowWindows10 = keep; }
    }
}

public class MonitorManifestTests
{
    [Fact]
    public void Contract_form_of_the_seams_and_the_build_form_are_parsed()
    {
        string sha = new string('A', 64);
        string seams = $$$"""{"module":"monitor","version":"1.4.0","requires":"1.4.0","files":{"driver/MttVDD.inf":"{{{sha}}}","driver/MttVDD.dll":"{{{sha}}}","driver/mttvdd.cat":"{{{sha}}}","driver/vdd_settings.xml":"{{{sha}}}"}}""";
        var m = MonitorManifest.Parse(seams, out var error);
        Assert.Null(error);
        Assert.Equal("1.4.0", m!.Version);
        Assert.Equal("1.4.0", m.Requires);
        Assert.Equal(new string('a', 64), m.Files[MonitorModule.InfName]);

        var built = MonitorManifest.Parse(MonitorPackages.Manifest(), out _);
        Assert.Equal(5, built!.Files.Count);

        string cameraNames = $$$"""{"id":"monitor","version":"1.4.1","minVen4Docking":"1.4.0","files":{"driver/MttVDD.inf":"{{{sha}}}","driver/MttVDD.dll":"{{{sha}}}","driver/mttvdd.cat":"{{{sha}}}","driver/vdd_settings.xml":"{{{sha}}}"}}""";
        Assert.Equal("1.4.0", MonitorManifest.Parse("\uFEFF" + cameraNames, out _)!.Requires);
    }

    [Theory]
    [InlineData("")]
    [InlineData("[]")]
    [InlineData("""{"module":"camera","version":"1.4.0","requires":"1.4.0","files":{}}""")]
    [InlineData("""{"module":"monitor","version":"1.4","requires":"1.4.0","files":{}}""")]
    [InlineData("""{"module":"monitor","version":"1.4.0","files":{}}""")]
    [InlineData("""{"module":"monitor","version":"1.4.0","requires":"1.4.0"}""")]
    public void Broken_manifests_are_refused(string json)
    {
        Assert.Null(MonitorManifest.Parse(json, out var error));
        Assert.NotNull(error);
    }

    [Fact]
    public void Unknown_files_bad_hashes_paths_outside_driver_and_missing_driver_files_are_refused()
    {
        var files = MonitorPackages.Files();
        files["driver/../evil.dll"] = new byte[] { 1 };
        Assert.Null(MonitorManifest.Parse(MonitorPackages.Manifest(files: files), out _));

        files = MonitorPackages.Files();
        files["MttVDD.dll"] = MonitorPackages.Dll;
        Assert.Null(MonitorManifest.Parse(MonitorPackages.Manifest(files: files), out _));

        files = MonitorPackages.Files();
        files.Remove(MonitorModule.CatName);
        Assert.Contains("mttvdd.cat", Assert.IsType<string>(Err(MonitorPackages.Manifest(files: files))));

        Assert.Null(MonitorManifest.Parse(MonitorPackages.Manifest().Replace(MonitorPackages.Sha(MonitorPackages.Dll), "xyz"), out _));

        // the licence may be absent
        files = MonitorPackages.Files();
        files.Remove(MonitorModule.LicenseName);
        Assert.NotNull(MonitorManifest.Parse(MonitorPackages.Manifest(files: files), out _));

        static string? Err(string json)
        {
            MonitorManifest.Parse(json, out var e);
            return e;
        }
    }

    [Theory]
    [InlineData("1.4.0", "1.4.0", false)]
    [InlineData("1.4.0", "1.3.1", true)]
    [InlineData("1.5.0", "1.4.9", true)]
    [InlineData("1.3.0", "1.4.0", false)]
    public void Required_ven4docking_version_is_checked(string requires, string current, bool needsNewer) =>
        Assert.Equal(needsNewer, MonitorManifest.Parse(MonitorPackages.Manifest(requires: requires), out _)!.NeedsNewer(Version.Parse(current)));
}

public class MonitorPackageTests
{
    private static readonly Version Current = new(1, 4, 0);

    [Fact]
    public async Task Package_is_checked_and_laid_out_into_modules_monitor_driver()
    {
        using var src = new TempDir();
        using var root = new TempDir();

        var r = await MonitorPackage.InstallAsync(MonitorPackages.Create(src.Path, folderEntry: true), root.Path, Current);

        Assert.True(r.Ok, r.Error + " " + r.Detail);
        string dir = Path.Combine(root.Path, "modules", "monitor");
        Assert.Equal(MonitorPackages.Inf, File.ReadAllBytes(Path.Combine(dir, "driver", "MttVDD.inf")));
        Assert.Equal(MonitorPackages.Dll, File.ReadAllBytes(Path.Combine(dir, "driver", "MttVDD.dll")));
        Assert.Equal(MonitorPackages.Cat, File.ReadAllBytes(Path.Combine(dir, "driver", "mttvdd.cat")));
        Assert.True(File.Exists(Path.Combine(dir, "driver", "vdd_settings.xml")));
        Assert.True(File.Exists(Path.Combine(dir, "driver", "LICENSE")));
        Assert.Equal("1.4.0", MonitorManifest.ReadInstalled(root.Path)!.Version);
        Assert.Equal("1.4.0", r.Monitor!.Version);
        // the camera's folder is not touched and the side folders are gone
        Assert.Equal(new[] { "monitor" }, Directory.GetDirectories(Path.Combine(root.Path, "modules")).Select(Path.GetFileName));
    }

    [Fact]
    public async Task A_replaced_driver_file_is_refused_and_the_installed_module_stays()
    {
        using var src = new TempDir();
        using var root = new TempDir();
        Assert.True((await MonitorPackage.InstallAsync(MonitorPackages.Create(src.Path), root.Path, Current)).Ok);

        var files = MonitorPackages.Files();
        string manifest = MonitorPackages.Manifest(version: "1.4.1", files: files);
        files[MonitorModule.DllName] = Encoding.ASCII.GetBytes("MZ evil");
        var r = await MonitorPackage.InstallAsync(MonitorPackages.Create(src.Path, manifest, files, name: "Ven4Docking-Monitor-1.4.1.zip"), root.Path, Current);

        Assert.Equal(ModuleError.FileHashMismatch, r.Error);
        Assert.Equal(MonitorModule.DllName, r.Detail);
        Assert.Equal("1.4.0", MonitorManifest.ReadInstalled(root.Path)!.Version);
        Assert.Equal(MonitorPackages.Dll, File.ReadAllBytes(Path.Combine(root.Path, "modules", "monitor", "driver", "MttVDD.dll")));
        Assert.False(Directory.Exists(Path.Combine(root.Path, "modules", ".monitor-new")));
    }

    [Theory]
    [InlineData("evil.exe")]
    [InlineData("driver/evil.sys")]
    [InlineData("../escape.txt")]
    [InlineData("driver\\MttVDD.inf")]
    public async Task Unexpected_entries_are_refused_before_anything_is_written(string entry)
    {
        using var src = new TempDir();
        using var root = new TempDir();
        var r = await MonitorPackage.InstallAsync(MonitorPackages.Create(src.Path, extra: new[] { (entry, new byte[] { 1 }) }), root.Path, Current);
        Assert.Equal(ModuleError.BadPackage, r.Error);
        Assert.False(Directory.Exists(Path.Combine(root.Path, "modules")));
    }

    [Fact]
    public async Task A_file_in_the_zip_but_not_in_module_json_is_refused()
    {
        using var src = new TempDir();
        using var root = new TempDir();
        var listed = MonitorPackages.Files();
        listed.Remove(MonitorModule.LicenseName);
        var r = await MonitorPackage.InstallAsync(MonitorPackages.Create(src.Path, MonitorPackages.Manifest(files: listed)), root.Path, Current);
        Assert.Equal(ModuleError.BadPackage, r.Error);
        Assert.Equal(MonitorModule.LicenseName, r.Detail);
    }

    [Fact]
    public async Task Bad_manifest_not_a_zip_missing_file_and_too_new_module_are_refused()
    {
        using var src = new TempDir();
        using var root = new TempDir();

        Assert.Equal(ModuleError.BadManifest,
            (await MonitorPackage.InstallAsync(MonitorPackages.Create(src.Path, """{"module":"monitor"}""", name: "a.zip"), root.Path, Current)).Error);

        string notZip = Path.Combine(src.Path, "b.zip");
        File.WriteAllText(notZip, "not a zip");
        Assert.Equal(ModuleError.BadPackage, (await MonitorPackage.InstallAsync(notZip, root.Path, Current)).Error);

        var files = MonitorPackages.Files();
        string manifest = MonitorPackages.Manifest(files: files);
        files.Remove(MonitorModule.CatName);
        var missing = await MonitorPackage.InstallAsync(MonitorPackages.Create(src.Path, manifest, files, name: "c.zip"), root.Path, Current);
        Assert.Equal((ModuleError.BadPackage, MonitorModule.CatName), (missing.Error, missing.Detail));

        var tooNew = await MonitorPackage.InstallAsync(MonitorPackages.Create(src.Path, MonitorPackages.Manifest(requires: "1.5.0"), name: "d.zip"), root.Path, Current);
        Assert.Equal((ModuleError.NeedsNewer, "1.5.0"), (tooNew.Error, tooNew.Detail));
        Assert.Null(MonitorManifest.ReadInstalled(root.Path));
    }

    [Fact]
    public async Task Removing_deletes_only_the_monitor_folder()
    {
        using var src = new TempDir();
        using var root = new TempDir();
        Assert.True((await MonitorPackage.InstallAsync(MonitorPackages.Create(src.Path), root.Path, Current)).Ok);
        string camera = Path.Combine(root.Path, "modules", "camera");
        Directory.CreateDirectory(camera);

        Assert.True(MonitorPackage.RemoveFiles(root.Path).Ok);
        Assert.False(Directory.Exists(Path.Combine(root.Path, "modules", "monitor")));
        Assert.True(Directory.Exists(camera));

        Directory.Delete(camera);
        Assert.True(MonitorPackage.RemoveFiles(root.Path).Ok);
        Assert.False(Directory.Exists(Path.Combine(root.Path, "modules")));
    }

    [Fact]
    public void A_picked_package_is_checked_against_sha256sums_next_to_it()
    {
        using var src = new TempDir();
        string zip = MonitorPackages.Create(src.Path);
        string sums = Path.Combine(src.Path, "SHA256SUMS");

        Assert.True(CameraPackage.VerifyAgainstSums(zip, out bool none).Ok);
        Assert.False(none);

        File.WriteAllText(sums, $"{CameraPackage.HashFile(zip)}  Ven4Docking-Monitor-1.4.0.zip\n");
        Assert.True(CameraPackage.VerifyAgainstSums(zip, out bool ok).Ok);
        Assert.True(ok);

        File.WriteAllText(sums, $"{new string('0', 64)}  Ven4Docking-Monitor-1.4.0.zip\n");
        Assert.Equal(ModuleError.HashMismatch, CameraPackage.VerifyAgainstSums(zip, out _).Error);
    }

    [Fact]
    public void Installed_driver_copy_is_compared_with_the_package()
    {
        using var dir = new TempDir();
        var manifest = MonitorManifest.Parse(MonitorPackages.Manifest(), out _);
        Assert.False(MonitorPackage.InstalledDriverMatches(manifest, dir.Path));
        MonitorPackages.WriteInstalledDriver(dir.Path);
        Assert.True(MonitorPackage.InstalledDriverMatches(manifest, dir.Path));
        MonitorPackages.WriteInstalledDriver(dir.Path, dll: new byte[] { 9 });
        Assert.False(MonitorPackage.InstalledDriverMatches(manifest, dir.Path));
        Assert.False(MonitorPackage.InstalledDriverMatches(null, dir.Path));
    }
}

public class MonitorDownloadTests
{
    private const string Name = "Ven4Docking-Monitor-1.4.0.zip";

    private static ReleaseAsset[] Assets(string host = "github.com") => new[]
    {
        new ReleaseAsset(Name, new Uri($"https://{host}/Ven4ru/Ven4Docking/releases/download/v1.4.0/{Name}"), null),
        new ReleaseAsset("SHA256SUMS", new Uri("https://github.com/Ven4ru/Ven4Docking/releases/download/v1.4.0/SHA256SUMS"), null),
    };

    private static StubHandler Serve(byte[] zip, string sums) => new((req, _) =>
    {
        var u = req.RequestUri!;
        if (u.AbsolutePath.EndsWith("/SHA256SUMS")) return new HttpResponseMessage(HttpStatusCode.OK) { Content = new StringContent(sums) };
        return new HttpResponseMessage(HttpStatusCode.OK) { Content = new ByteArrayContent(zip) };
    });

    [Fact]
    public async Task Package_from_github_is_checked_against_sha256sums()
    {
        using var src = new TempDir();
        using var cache = new TempDir();
        byte[] zip = File.ReadAllBytes(MonitorPackages.Create(src.Path));
        using var installer = new UpdateInstaller(Serve(zip, $"{MonitorPackages.Sha(zip)}  {Name}\n"), cache.Path);

        var r = await MonitorModuleManager.DownloadAsync(installer, Assets());

        Assert.True(r.Ok, r.Error + " " + r.Detail);
        Assert.Equal(Path.Combine(cache.Path, "monitor-1.4.0", Name), r.SetupPath);
    }

    [Fact]
    public async Task A_package_not_matching_sha256sums_is_refused()
    {
        using var src = new TempDir();
        using var cache = new TempDir();
        byte[] zip = File.ReadAllBytes(MonitorPackages.Create(src.Path));
        using var installer = new UpdateInstaller(Serve(zip, $"{new string('1', 64)}  {Name}\n"), cache.Path);

        var r = await MonitorModuleManager.DownloadAsync(installer, Assets());

        Assert.Equal(ModuleError.HashMismatch, CameraModuleManager.FromDownload(r.Error));
        Assert.Empty(Directory.GetFiles(Path.Combine(cache.Path, "monitor-1.4.0"), "*.zip*"));
    }

    [Fact]
    public async Task Non_github_addresses_and_releases_without_the_package_are_refused()
    {
        using var cache = new TempDir();
        var h = new StubHandler((_, _) => new HttpResponseMessage(HttpStatusCode.OK));
        using var installer = new UpdateInstaller(h, cache.Path);

        Assert.Equal(UpdateDownloadError.BadHost, (await MonitorModuleManager.DownloadAsync(installer, Assets("evil.example.com"))).Error);
        Assert.Equal(UpdateDownloadError.NoAsset, (await MonitorModuleManager.DownloadAsync(installer, Assets().Skip(1).ToList())).Error);
        Assert.Empty(h.Calls);
    }
}

public class MonitorModuleManagerTests
{
    private static readonly Version Current = new(1, 4, 0);

    private sealed record Setup(MonitorModuleManager Manager, RecordingElevated Runner, List<string> Reloads, string DriverDir);

    private static Setup Create(TempDir root, string? agent = "agent")
    {
        var runner = new RecordingElevated();
        var reloads = new List<string>();
        string? exe = agent is null ? null : Path.Combine(root.Path, "ven4docking-agent.exe");
        string driverDir = Path.Combine(root.Path, "programdata", "vdd", "driver");
        var m = new MonitorModuleManager(new ModuleLocation(root.Path, exe), runner, _ =>
        {
            reloads.Add("reload");
            return Task.CompletedTask;
        }, driverDir);
        return new Setup(m, runner, reloads, driverDir);
    }

    [Fact]
    public async Task Install_sets_the_driver_up_with_one_elevated_call_and_reloads_the_agent()
    {
        using var src = new TempDir();
        using var root = new TempDir();
        var s = Create(root);

        var r = await s.Manager.InstallAsync(MonitorPackages.Create(src.Path), Current, fromUserFile: false, driverInstalled: false);

        Assert.True(r.Ok, r.Error + " " + r.Detail);
        var call = Assert.Single(s.Runner.Calls);
        Assert.Equal("--monitor install", call.Arguments);
        Assert.Equal("runas", call.Verb);
        Assert.True(call.UseShellExecute);
        Assert.Equal(Path.Combine(root.Path, "ven4docking-agent.exe"), call.FileName);
        Assert.Single(s.Reloads);
        Assert.Equal("1.4.0", s.Manager.Installed!.Version);
    }

    [Fact]
    public async Task An_update_with_the_same_driver_asks_for_no_rights()
    {
        using var src = new TempDir();
        using var root = new TempDir();
        var s = Create(root);
        MonitorPackages.WriteInstalledDriver(s.DriverDir);

        var r = await s.Manager.InstallAsync(MonitorPackages.Create(src.Path), Current, fromUserFile: false, driverInstalled: true);

        Assert.True(r.Ok);
        Assert.Empty(s.Runner.Calls);
        Assert.Single(s.Reloads);

        // the agent says «missing» (or the copy differs): the driver is set up again
        Assert.True((await s.Manager.InstallAsync(MonitorPackages.Create(src.Path, name: "again.zip"), Current, false, driverInstalled: false)).Ok);
        Assert.Single(s.Runner.Calls);
        MonitorPackages.WriteInstalledDriver(s.DriverDir, dll: new byte[] { 1 });
        Assert.True((await s.Manager.InstallAsync(MonitorPackages.Create(src.Path, name: "third.zip"), Current, false, driverInstalled: true)).Ok);
        Assert.Equal(2, s.Runner.Calls.Count);
    }

    [Fact]
    public async Task Declined_prompt_keeps_the_files_and_can_be_retried()
    {
        using var src = new TempDir();
        using var root = new TempDir();
        var s = Create(root);
        s.Runner.Respond = _ => throw new Win32Exception(1223);

        var r = await s.Manager.InstallAsync(MonitorPackages.Create(src.Path), Current, fromUserFile: false, driverInstalled: false);

        Assert.Equal(ModuleError.Declined, r.Error);
        Assert.Equal("1.4.0", r.Monitor!.Version);
        Assert.NotNull(s.Manager.Installed);

        s.Runner.Respond = _ => 0;
        var again = await s.Manager.InstallDriverAsync();
        Assert.True(again.Ok);
        Assert.All(s.Runner.Calls, c => Assert.Equal("--monitor install", c.Arguments));
    }

    [Fact]
    public async Task Failed_setup_reports_the_exit_code_and_a_missing_agent_says_so()
    {
        using var src = new TempDir();
        using var root = new TempDir();
        var s = Create(root);
        s.Runner.Respond = _ => 3;
        var r = await s.Manager.InstallAsync(MonitorPackages.Create(src.Path), Current, fromUserFile: false, driverInstalled: false);
        Assert.Equal((ModuleError.RegisterFailed, "3"), (r.Error, r.Detail));

        using var root2 = new TempDir();
        var noAgent = Create(root2, agent: null);
        var r2 = await noAgent.Manager.InstallAsync(MonitorPackages.Create(src.Path, name: "b.zip"), Current, fromUserFile: false, driverInstalled: false);
        Assert.Equal(ModuleError.AgentNotFound, r2.Error);
        Assert.Empty(noAgent.Runner.Calls);
        Assert.NotNull(noAgent.Manager.Installed);
    }

    [Fact]
    public async Task Removing_takes_the_driver_away_first_then_deletes_the_folder()
    {
        using var src = new TempDir();
        using var root = new TempDir();
        var s = Create(root);
        Assert.True((await s.Manager.InstallAsync(MonitorPackages.Create(src.Path), Current, false, driverInstalled: false)).Ok);

        var r = await s.Manager.RemoveAsync(driverPresent: true);

        Assert.True(r.Ok);
        Assert.Equal(new[] { "--monitor install", "--monitor remove" }, s.Runner.Calls.Select(c => c.Arguments));
        Assert.False(Directory.Exists(Path.Combine(root.Path, "modules")));
        Assert.Equal(2, s.Reloads.Count);
    }

    [Fact]
    public async Task Without_a_driver_removing_needs_no_rights_and_a_declined_removal_keeps_everything()
    {
        using var src = new TempDir();
        using var root = new TempDir();
        var s = Create(root);
        Assert.True((await MonitorPackage.InstallAsync(MonitorPackages.Create(src.Path), root.Path, Current)).Ok);

        // a leftover driver copy counts as «driver present»
        MonitorPackages.WriteInstalledDriver(s.DriverDir);
        s.Runner.Respond = _ => throw new Win32Exception(1223);
        Assert.Equal(ModuleError.Declined, (await s.Manager.RemoveAsync(driverPresent: false)).Error);
        Assert.NotNull(s.Manager.Installed);

        Directory.Delete(s.DriverDir, true);
        Assert.True((await s.Manager.RemoveAsync(driverPresent: false)).Ok);
        Assert.Single(s.Runner.Calls);
        Assert.Null(s.Manager.Installed);
    }

    [Fact]
    public async Task A_picked_file_with_a_wrong_sha256sums_line_is_not_installed()
    {
        using var src = new TempDir();
        using var root = new TempDir();
        var s = Create(root);
        string zip = MonitorPackages.Create(src.Path);
        File.WriteAllText(Path.Combine(src.Path, "SHA256SUMS"), $"{new string('9', 64)}  Ven4Docking-Monitor-1.4.0.zip\n");

        Assert.Equal(ModuleError.HashMismatch, (await s.Manager.InstallAsync(zip, Current, fromUserFile: true, driverInstalled: false)).Error);
        Assert.Null(s.Manager.Installed);
        Assert.Empty(s.Runner.Calls);
        Assert.Empty(s.Reloads);
    }

    [Fact]
    public async Task Agent_offline_during_reload_is_not_an_error()
    {
        using var src = new TempDir();
        using var root = new TempDir();
        var runner = new RecordingElevated();
        var m = new MonitorModuleManager(new ModuleLocation(root.Path, Path.Combine(root.Path, "a.exe")), runner,
            _ => throw new AdminException(null, "refused"), Path.Combine(root.Path, "pd"));
        Assert.True((await m.InstallAsync(MonitorPackages.Create(src.Path), Current, false, driverInstalled: false)).Ok);
    }
}

public class MonitorAdminTests
{
    [Fact]
    public async Task Monitor_status_of_the_contract_is_parsed()
    {
        var h = new StubHandler((_, _) => StubHandler.Json(HttpStatusCode.OK, """
            {"module":true,"driver":"installed","active":"p1",
             "phones":[{"id":"p1","usb":true,"reason":"ok","fps":58,"encoder":"hardware","latencyMs":34},
                       {"id":"p2","usb":false,"reason":"no_usb","fps":null,"encoder":null,"latencyMs":null}],"future":1}
            """));
        using var c = AdminClient.Create(18765, () => "k", h);

        var s = await c.GetMonitorAsync();

        Assert.True(s.Module);
        Assert.True(s.DriverInstalled);
        Assert.Equal("p1", s.Active);
        Assert.Equal(2, s.Phones!.Count);
        var p1 = s.Phone("p1")!;
        Assert.Equal((true, "ok", 58, "hardware", 34), (p1.Usb, p1.Reason, p1.Fps, p1.Encoder, p1.LatencyMs));
        Assert.Null(s.Phone("p2")!.Fps);
        Assert.True(s.Extra!.ContainsKey("future"));
        Assert.Equal("/admin/monitor", h.Calls[0].Request.RequestUri!.AbsolutePath);
        Assert.Equal("k", h.Calls[0].Request.Headers.GetValues(AdminClient.KeyHeader).Single());
    }

    [Fact]
    public async Task Agent_without_the_monitor_answers_404()
    {
        var h = new StubHandler((_, _) => new HttpResponseMessage(HttpStatusCode.NotFound));
        using var c = AdminClient.Create(18765, () => "k", h);
        Assert.True((await Assert.ThrowsAsync<AdminException>(() => c.GetMonitorAsync())).AgentTooOld);
    }

    [Fact]
    public async Task Stop_and_start_send_the_contract_bodies_and_an_empty_200_is_success()
    {
        int n = 0;
        var h = new StubHandler((_, _) => n++ switch
        {
            0 => new HttpResponseMessage(HttpStatusCode.OK),
            1 => StubHandler.Json(HttpStatusCode.Conflict, """{"error":"busy"}"""),
            _ => new HttpResponseMessage(HttpStatusCode.PreconditionFailed),
        });
        using var c = AdminClient.Create(18765, () => "k", h);

        Assert.True((await c.StopMonitorAsync()).Ok);
        var busy = await c.StartMonitorAsync("p2");
        Assert.Equal((false, "busy"), (busy.Ok, busy.Error));
        var noUsb = await c.StartMonitorAsync("p2");
        Assert.Equal((false, "412"), (noUsb.Ok, noUsb.Error));

        Assert.Equal("""{"op":"stop"}""", h.Calls[0].Body);
        Assert.Equal("""{"op":"start","phone":"p2"}""", h.Calls[1].Body);
        Assert.All(h.Calls, x => Assert.Equal(HttpMethod.Post, x.Request.Method));
    }

    [Fact]
    public async Task Server_errors_of_stop_are_exceptions()
    {
        var h = new StubHandler((_, _) => new HttpResponseMessage(HttpStatusCode.InternalServerError));
        using var c = AdminClient.Create(18765, () => "k", h);
        await Assert.ThrowsAsync<AdminException>(() => c.StopMonitorAsync());
    }
}

public class MonitorPhoneStateTests
{
    private static MonitorStatus Status(string driver = "installed", string? active = null, params MonitorPhoneStatus[] phones) =>
        new() { Module = true, Driver = driver, Active = active, Phones = phones.ToList() };

    private static MonitorPhoneStatus P(string id, bool usb, string reason, int? fps = null, string? enc = null, int? lat = null) =>
        new() { Id = id, Usb = usb, Reason = reason, Fps = fps, Encoder = enc, LatencyMs = lat };

    [Fact]
    public void Module_and_driver_come_first()
    {
        Assert.Equal(MonitorPhoneKind.NoModule, MonitorStates.ForPhone(null, "p1", moduleHere: false, blocked: false).Kind);
        // no answer from the agent, or it does not see the module yet: not «драйвер не установлен»
        Assert.Equal(MonitorPhoneKind.Waiting, MonitorStates.ForPhone(null, "p1", moduleHere: true, blocked: false).Kind);
        Assert.Equal(MonitorPhoneKind.Waiting, MonitorStates.ForPhone(new MonitorStatus { Module = false }, "p1", moduleHere: true, blocked: false).Kind);
        Assert.Equal(MonitorPhoneKind.NoModule, MonitorStates.ForPhone(new MonitorStatus { Module = false }, "p1", false, false).Kind);
        Assert.Equal(MonitorPhoneKind.NoDriver, MonitorStates.ForPhone(Status("missing", null, P("p1", true, "ok")), "p1", true, false).Kind);
        Assert.Equal(MonitorPhoneKind.DriverError, MonitorStates.ForPhone(Status("error", null, P("p1", true, "ok")), "p1", true, false).Kind);
    }

    [Theory]
    [InlineData(true, "ok", MonitorPhoneKind.Cable)]
    [InlineData(false, "ok", MonitorPhoneKind.NoCable)]
    [InlineData(false, "no_usb", MonitorPhoneKind.NoCable)]
    [InlineData(true, "unauthorized", MonitorPhoneKind.Unauthorized)]
    [InlineData(false, "unauthorized", MonitorPhoneKind.Unauthorized)]
    [InlineData(true, "blocked", MonitorPhoneKind.Blocked)]
    [InlineData(true, "unknown", MonitorPhoneKind.Unknown)]
    [InlineData(true, "future-reason", MonitorPhoneKind.Unknown)]
    [InlineData(false, "unknown", MonitorPhoneKind.NoCable)]
    public void Reasons_of_the_agent(bool usb, string reason, MonitorPhoneKind kind) =>
        Assert.Equal(kind, MonitorStates.ForPhone(Status("installed", null, P("p1", usb, reason)), "p1", true, false).Kind);

    [Fact]
    public void A_phone_the_agent_does_not_list_has_no_cable_and_a_forbidden_phone_says_so()
    {
        Assert.Equal(MonitorPhoneKind.NoCable, MonitorStates.ForPhone(Status(), "p9", true, false).Kind);
        Assert.Equal(MonitorPhoneKind.Blocked, MonitorStates.ForPhone(Status("installed", null, P("p1", true, "ok")), "p1", true, blocked: true).Kind);
    }

    [Fact]
    public void The_active_phone_carries_its_numbers()
    {
        var s = MonitorStates.ForPhone(Status("installed", "p1", P("p1", true, "ok", 60, "software", 41)), "p1", true, false);
        Assert.Equal(new MonitorPhoneState(MonitorPhoneKind.Active, 60, "software", 41), s);
        Assert.False(MonitorStates.IsHardware(s.Encoder));
        Assert.Equal(MonitorPhoneKind.Cable, MonitorStates.ForPhone(Status("installed", "p1", P("p2", true, "ok")), "p2", true, false).Kind);
    }
}

public class MonitorConfigTests
{
    [Fact]
    public void Absent_section_means_everything_allowed_and_stays_absent()
    {
        var cfg = JsonDefaults.Deserialize<DockConfig>("""{"version":1,"phones":[{"id":"p1","name":"A"}]}""")!;
        Assert.True(MonitorSettings.IsAllowed(cfg, "p1"));
        Assert.Null(cfg.Monitor);
        Assert.DoesNotContain("monitor", JsonDefaults.Serialize(cfg));
        MonitorSettings.SetAllowed(cfg, "p1", true);
        MonitorSettings.SetDebugOverlay(cfg, false);
        Assert.Null(cfg.Monitor);
    }

    [Fact]
    public void Blocked_and_debug_overlay_are_written_in_the_contract_shape()
    {
        var cfg = new DockConfig();
        MonitorSettings.SetAllowed(cfg, "p1", false);
        MonitorSettings.SetAllowed(cfg, "p1", false);
        MonitorSettings.SetDebugOverlay(cfg, true);

        string json = JsonDefaults.Serialize(cfg, indented: false);
        Assert.Contains("""
            "monitor":{"blocked":["p1"],"debugOverlay":true}
            """.Trim(), json);
        Assert.False(MonitorSettings.IsAllowed(cfg, "p1"));
        Assert.True(MonitorSettings.IsAllowed(cfg, "p2"));
    }

    [Fact]
    public void Read_back_from_the_agent_shape_and_unknown_fields_are_kept()
    {
        var cfg = JsonDefaults.Deserialize<DockConfig>("""{"monitor":{"blocked":["p1","p2"],"debugOverlay":false,"future":{"x":1}}}""")!;
        Assert.False(MonitorSettings.IsAllowed(cfg, "p2"));
        Assert.False(cfg.Monitor!.DebugOverlay);

        MonitorSettings.SetAllowed(cfg, "p1", true);
        MonitorSettings.SetAllowed(cfg, "p2", true);
        // the unknown field keeps the section alive
        Assert.NotNull(cfg.Monitor);
        Assert.Empty(cfg.Monitor!.Blocked);
        Assert.Contains("\"future\":{\"x\":1}", JsonDefaults.Serialize(cfg, indented: false));
    }

    [Fact]
    public void Allowing_the_last_blocked_phone_and_clearing_the_overlay_drops_the_section()
    {
        var cfg = new DockConfig();
        MonitorSettings.SetAllowed(cfg, "p1", false);
        MonitorSettings.SetDebugOverlay(cfg, true);
        MonitorSettings.SetAllowed(cfg, "p1", true);
        Assert.NotNull(cfg.Monitor);
        MonitorSettings.SetDebugOverlay(cfg, false);
        Assert.Null(cfg.Monitor);

        MonitorSettings.SetAllowed(cfg, "", false);
        Assert.Null(cfg.Monitor);
    }
}

/// <summary>Every state «Телефоны» builds a key for has a text (both languages are compared by StringsTests).</summary>
public class MonitorStringsTests
{
    [Fact]
    public void Built_monitor_keys_exist()
    {
        var ru = System.Xml.Linq.XDocument.Load(Path.Combine(AppContext.BaseDirectory, "EditorSrc", "Strings.resx")).Root!
            .Elements("data").Select(e => e.Attribute("name")!.Value).ToHashSet();
        var keys = Enum.GetNames<MonitorPhoneKind>().Select(k => "MonPhone_" + k)
            .Concat(Enum.GetNames<ModuleError>().Where(e => e != "None").Select(e => "ModuleErr_" + e));
        var missing = keys.Where(k => !ru.Contains(k)).ToList();
        Assert.Empty(missing);
    }
}

/// <summary>1.4.1: «Удалить» / «Обновить» wait for the running monitor to be switched off before touching the driver.</summary>
public class MonitorStopBeforeDriverTests
{
    private static readonly TimeSpan Poll = TimeSpan.FromMilliseconds(5);

    [Fact]
    public async Task NothingOn_NoStopSent()
    {
        int stops = 0;
        Assert.True(await MonitorDriverSetup.StopAndWaitAsync(_ => Task.FromResult<string?>(null), _ => { stops++; return Task.CompletedTask; },
            TimeSpan.FromSeconds(1), Poll));
        Assert.Equal(0, stops);
    }

    [Fact]
    public async Task WaitsUntilTheAgentReportsItOff()
    {
        int asks = 0, stops = 0;
        // the clean-up takes a few polls: «p1» until the third answer after the stop
        var ok = await MonitorDriverSetup.StopAndWaitAsync(
            _ => Task.FromResult<string?>(++asks <= 3 ? "p1" : null), _ => { stops++; return Task.CompletedTask; }, TimeSpan.FromSeconds(2), Poll);
        Assert.True(ok);
        Assert.Equal(1, stops);
        Assert.Equal(4, asks);
    }

    [Fact]
    public async Task StillOnAfterTheTimeout_OrNoAnswer_IsFalse()
    {
        Assert.False(await MonitorDriverSetup.StopAndWaitAsync(_ => Task.FromResult<string?>("p1"), _ => Task.CompletedTask,
            TimeSpan.FromMilliseconds(60), Poll));
        Assert.False(await MonitorDriverSetup.StopAndWaitAsync(_ => throw new AdminException(null, "offline"), _ => Task.CompletedTask,
            TimeSpan.FromMilliseconds(60), Poll));
    }
}