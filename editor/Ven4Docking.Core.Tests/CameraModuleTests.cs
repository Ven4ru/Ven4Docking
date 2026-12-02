using System.ComponentModel;
using System.Diagnostics;
using System.IO.Compression;
using System.Net;
using System.Security.Cryptography;
using System.Text;
using Ven4Docking.Core.Adb;
using Ven4Docking.Core.Admin;
using Ven4Docking.Core.Models;
using Ven4Docking.Core.Modules;
using Ven4Docking.Core.Net;
using Ven4Docking.Core.Validation;

namespace Ven4Docking.Core.Tests;

/// <summary>Builds camera module packages in a temp folder, like build.ps1 does.</summary>
internal static class CameraPackages
{
    public static readonly byte[] Dll = Encoding.ASCII.GetBytes("MZ fake vcam dll " + new string('d', 4000));
    public static readonly byte[] Apk = Encoding.ASCII.GetBytes("PK fake camera apk " + new string('a', 6000));

    public static string Sha(byte[] b) => Convert.ToHexStringLower(SHA256.HashData(b));

    public static string Manifest(string version = "1.3.0", string min = "1.3.0", string? dllHash = null, string? apkHash = null) =>
        $$$"""{"id":"camera","version":"{{{version}}}","minVen4Docking":"{{{min}}}","files":{"ven4docking-vcam.dll":"{{{dllHash ?? Sha(Dll)}}}","ven4docking-camera.apk":"{{{apkHash ?? Sha(Apk)}}}"}}""";

    public static string Create(string dir, string? manifest = null, byte[]? dll = null, byte[]? apk = null,
        IEnumerable<(string Name, byte[] Data)>? extra = null, string name = "Ven4Docking-Camera-1.3.0.zip")
    {
        string path = Path.Combine(dir, name);
        using var zip = ZipFile.Open(path, ZipArchiveMode.Create);
        void Add(string n, byte[] data)
        {
            using var s = zip.CreateEntry(n).Open();
            s.Write(data);
        }
        Add("module.json", Encoding.UTF8.GetBytes(manifest ?? Manifest()));
        Add(CameraModule.DllName, dll ?? Dll);
        Add(CameraModule.ApkName, apk ?? Apk);
        foreach (var (n, d) in extra ?? Array.Empty<(string, byte[])>()) Add(n, d);
        return path;
    }
}

internal sealed class RecordingElevated : IElevatedRunner
{
    public List<ProcessStartInfo> Calls { get; } = new();
    public Func<ProcessStartInfo, int> Respond { get; set; } = _ => 0;

    public Task<int> RunAsync(ProcessStartInfo startInfo, CancellationToken ct)
    {
        Calls.Add(startInfo);
        return Task.FromResult(Respond(startInfo));
    }
}

public class CameraPackageNameTests
{
    [Theory]
    [InlineData("Ven4Docking-Camera-1.3.0.zip", "1.3.0")]
    [InlineData("Ven4Docking-Camera-10.20.300.zip", "10.20.300")]
    [InlineData("Ven4Docking-1.3.0.zip", null)]
    [InlineData("Ven4Docking-Camera-1.3.zip", null)]
    [InlineData("Ven4Docking-Camera-1.3.0.zip.exe", null)]
    [InlineData("..\\Ven4Docking-Camera-1.3.0.zip", null)]
    [InlineData(null, null)]
    public void Package_version_comes_only_from_the_exact_name(string? name, string? expected) =>
        Assert.Equal(expected, CameraModule.PackageVersion(name));

    [Fact]
    public void The_highest_package_of_a_release_is_taken()
    {
        var u = new Uri("https://github.com/x");
        var assets = new[]
        {
            new ReleaseAsset("Ven4Docking-Setup-1.3.0.exe", u, 1),
            new ReleaseAsset("Ven4Docking-Camera-1.3.0.zip", u, 1),
            new ReleaseAsset("Ven4Docking-Camera-1.10.0.zip", u, 1),
            new ReleaseAsset("SHA256SUMS", u, 1),
        };
        Assert.Equal("Ven4Docking-Camera-1.10.0.zip", CameraModule.FindPackage(assets)!.Name);
        Assert.Null(CameraModule.FindPackage(assets.Where(a => !a.Name.Contains("Camera")).ToList()));
    }

    [Theory]
    [InlineData(19045, false, "obs")]
    [InlineData(21999, false, "obs")]
    [InlineData(22000, true, "vcam")]
    [InlineData(26300, true, "vcam")]
    public void Windows_11_uses_the_virtual_camera(int build, bool win11, string mode)
    {
        Assert.Equal(win11, CameraModule.IsWindows11(build));
        Assert.Equal(mode, CameraModule.ExpectedMode(build));
    }

    [Fact]
    public void Module_folder_is_inside_the_ven4docking_folder_and_a_dev_run_never_uses_the_installed_one()
    {
        const string editor = @"C:\dev\editor\bin", local = @"C:\Users\u\AppData\Local", home = @"C:\tmp\home";
        var beside = CameraModule.Locate(editor, local, true, home, p => p == Path.Combine(editor, CameraModule.AgentExeName));
        Assert.Equal(editor, beside.InstallRoot);
        Assert.Equal(Path.Combine(editor, "ven4docking-agent.exe"), beside.AgentExe);
        Assert.Equal(Path.Combine(editor, "modules", "camera"), beside.ModuleDir);

        string installed = Path.Combine(local, "Programs", "Ven4Docking");
        var dev = CameraModule.Locate(editor, local, true, home, p => p.StartsWith(installed, StringComparison.Ordinal));
        Assert.Equal(Path.Combine(home, "app"), dev.InstallRoot);
        Assert.Null(dev.AgentExe);

        // a development agent pointed at VEN4DOCKING_CAMERA_MODULE: the editor uses the same folder
        var devAgent = CameraModule.Locate(editor, local, true, home, _ => false, @"C:\tmp\dev\modules\camera");
        Assert.Equal(@"C:\tmp\dev", devAgent.InstallRoot);
        Assert.Equal(Path.Combine(home, "app"), CameraModule.Locate(editor, local, true, home, _ => false, @"C:\tmp\dev\other").InstallRoot);
        Assert.Null(CameraModule.RootOfModuleDir(@"C:\tmp\camera"));
        Assert.Null(CameraModule.RootOfModuleDir(null));

        var user = CameraModule.Locate(editor, local, false, home, p => p.StartsWith(installed, StringComparison.Ordinal), @"C:\tmp\dev\modules\camera");
        Assert.Equal(installed, user.InstallRoot);
        Assert.Equal(Path.Combine(installed, "ven4docking-agent.exe"), user.AgentExe);
    }
}

public class ModuleManifestTests
{
    [Fact]
    public void Contract_example_is_parsed_and_hashes_are_lowercased()
    {
        string upper = new string('A', 64), lower = new string('b', 64);
        var m = ModuleManifest.Parse(CameraPackages.Manifest(dllHash: upper, apkHash: lower), out var error);
        Assert.Null(error);
        Assert.Equal("camera", m!.Id);
        Assert.Equal("1.3.0", m.Version);
        Assert.Equal("1.3.0", m.MinVen4Docking);
        Assert.Equal(new string('a', 64), m.Files["ven4docking-vcam.dll"]);
        Assert.Equal(lower, m.Files["ven4docking-camera.apk"]);
    }

    [Theory]
    [InlineData("""{"id":"other","version":"1.3.0","minVen4Docking":"1.3.0","files":{}}""")]
    [InlineData("""{"id":"camera","version":"1.3","minVen4Docking":"1.3.0","files":{}}""")]
    [InlineData("""{"id":"camera","version":"1.3.0","files":{}}""")]
    [InlineData("""{"id":"camera","version":"1.3.0","minVen4Docking":"1.3.0"}""")]
    [InlineData("""[1,2]""")]
    [InlineData("""not json""")]
    public void Broken_manifests_are_refused(string json)
    {
        Assert.Null(ModuleManifest.Parse(json, out var error));
        Assert.NotNull(error);
    }

    [Fact]
    public void Unknown_files_bad_hashes_and_missing_parts_are_refused()
    {
        string h = new string('c', 64);
        Assert.Null(ModuleManifest.Parse($$$"""{"id":"camera","version":"1.3.0","minVen4Docking":"1.3.0","files":{"ven4docking-vcam.dll":"{{{h}}}","ven4docking-camera.apk":"{{{h}}}","run.bat":"{{{h}}}"}}""", out _));
        Assert.Null(ModuleManifest.Parse($$$"""{"id":"camera","version":"1.3.0","minVen4Docking":"1.3.0","files":{"ven4docking-vcam.dll":"xyz","ven4docking-camera.apk":"{{{h}}}"}}""", out _));
        Assert.Null(ModuleManifest.Parse($$$"""{"id":"camera","version":"1.3.0","minVen4Docking":"1.3.0","files":{"ven4docking-vcam.dll":"{{{h}}}"}}""", out var e));
        Assert.Contains("ven4docking-camera.apk", e);
    }

    [Theory]
    [InlineData("1.3.0", "1.3.0", false)]
    [InlineData("1.3.0", "1.2.9", true)]
    [InlineData("1.3.0", "1.4.0", false)]
    [InlineData("2.0.0", "1.9.9", true)]
    public void Minimum_ven4docking_version_is_checked(string min, string current, bool needsNewer)
    {
        var m = ModuleManifest.Parse(CameraPackages.Manifest(min: min), out _)!;
        Assert.Equal(needsNewer, m.NeedsNewer(Version.Parse(current)));
    }
}

public class CameraPackageTests
{
    private static readonly Version Current = new(1, 3, 0);

    [Fact]
    public async Task Package_is_checked_and_laid_out_into_modules_camera()
    {
        using var src = new TempDir();
        using var root = new TempDir();
        string zip = CameraPackages.Create(src.Path);

        var r = await CameraPackage.InstallAsync(zip, root.Path, Current);

        Assert.True(r.Ok, r.Error + " " + r.Detail);
        string dir = Path.Combine(root.Path, "modules", "camera");
        Assert.Equal(CameraPackages.Dll, File.ReadAllBytes(Path.Combine(dir, "ven4docking-vcam.dll")));
        Assert.Equal(CameraPackages.Apk, File.ReadAllBytes(Path.Combine(dir, "ven4docking-camera.apk")));
        Assert.Equal("1.3.0", ModuleManifest.ReadInstalled(root.Path)!.Version);
        Assert.Equal(Path.Combine(dir, "ven4docking-camera.apk"), ModuleManifest.ApkPath(root.Path));
        // only the module folder, no staging leftovers
        Assert.Equal(new[] { "camera" }, Directory.GetDirectories(Path.Combine(root.Path, "modules")).Select(Path.GetFileName));
    }

    [Fact]
    public async Task A_replaced_file_is_refused_and_the_installed_module_stays()
    {
        using var src = new TempDir();
        using var root = new TempDir();
        Assert.True((await CameraPackage.InstallAsync(CameraPackages.Create(src.Path), root.Path, Current)).Ok);

        // same module.json (old hashes), but the DLL inside was swapped
        var evil = Encoding.ASCII.GetBytes("MZ something else");
        string bad = CameraPackages.Create(src.Path, CameraPackages.Manifest(version: "1.3.1"), dll: evil, name: "Ven4Docking-Camera-1.3.1.zip");
        var r = await CameraPackage.InstallAsync(bad, root.Path, Current);

        Assert.Equal(ModuleError.FileHashMismatch, r.Error);
        Assert.Equal("ven4docking-vcam.dll", r.Detail);
        Assert.Equal("1.3.0", ModuleManifest.ReadInstalled(root.Path)!.Version);
        Assert.Equal(CameraPackages.Dll, File.ReadAllBytes(Path.Combine(root.Path, "modules", "camera", "ven4docking-vcam.dll")));
        Assert.Single(Directory.GetDirectories(Path.Combine(root.Path, "modules")));
    }

    [Fact]
    public async Task An_update_replaces_the_files()
    {
        using var src = new TempDir();
        using var root = new TempDir();
        Assert.True((await CameraPackage.InstallAsync(CameraPackages.Create(src.Path), root.Path, Current)).Ok);
        var dll2 = Encoding.ASCII.GetBytes("MZ v2");
        string zip2 = CameraPackages.Create(src.Path, CameraPackages.Manifest("1.3.1", dllHash: CameraPackages.Sha(dll2)), dll: dll2,
            name: "Ven4Docking-Camera-1.3.1.zip");

        var r = await CameraPackage.InstallAsync(zip2, root.Path, Current);

        Assert.True(r.Ok);
        Assert.Equal("1.3.1", r.Manifest!.Version);
        Assert.Equal(dll2, File.ReadAllBytes(Path.Combine(root.Path, "modules", "camera", "ven4docking-vcam.dll")));
    }

    [Theory]
    [InlineData("run.bat")]
    [InlineData("sub/ven4docking-vcam.dll")]
    [InlineData("../evil.dll")]
    [InlineData("module.json")]
    public async Task Unexpected_entries_are_refused_before_anything_is_written(string entry)
    {
        using var src = new TempDir();
        using var root = new TempDir();
        string zip = CameraPackages.Create(src.Path, extra: new[] { (entry, new byte[] { 1, 2, 3 }) });

        var r = await CameraPackage.InstallAsync(zip, root.Path, Current);

        Assert.Equal(ModuleError.BadPackage, r.Error);
        Assert.False(Directory.Exists(Path.Combine(root.Path, "modules")));
        Assert.False(File.Exists(Path.Combine(root.Path, "evil.dll")));
    }

    [Fact]
    public async Task Bad_manifest_not_a_zip_and_too_new_module_are_refused()
    {
        using var src = new TempDir();
        using var root = new TempDir();
        string noId = CameraPackages.Create(src.Path, """{"id":"x"}""", name: "a.zip");
        Assert.Equal(ModuleError.BadManifest, (await CameraPackage.InstallAsync(noId, root.Path, Current)).Error);

        string junk = Path.Combine(src.Path, "junk.zip");
        File.WriteAllText(junk, "not a zip");
        Assert.Equal(ModuleError.BadPackage, (await CameraPackage.InstallAsync(junk, root.Path, Current)).Error);

        string newer = CameraPackages.Create(src.Path, CameraPackages.Manifest(min: "1.4.0"), name: "b.zip");
        var r = await CameraPackage.InstallAsync(newer, root.Path, Current);
        Assert.Equal(ModuleError.NeedsNewer, r.Error);
        Assert.Equal("1.4.0", r.Detail);
        Assert.Null(ModuleManifest.ReadInstalled(root.Path));
    }

    [Fact]
    public async Task Removing_deletes_the_module_folder_and_the_empty_modules_folder()
    {
        using var src = new TempDir();
        using var root = new TempDir();
        Assert.True((await CameraPackage.InstallAsync(CameraPackages.Create(src.Path), root.Path, Current)).Ok);

        Assert.True(CameraPackage.RemoveFiles(root.Path).Ok);
        Assert.False(Directory.Exists(Path.Combine(root.Path, "modules")));
        Assert.Null(ModuleManifest.ReadInstalled(root.Path));
        // nothing to remove is fine too
        Assert.True(CameraPackage.RemoveFiles(root.Path).Ok);
    }

    [Fact]
    public void A_picked_file_is_checked_against_sha256sums_next_to_it()
    {
        using var src = new TempDir();
        string zip = CameraPackages.Create(src.Path);
        string sums = Path.Combine(src.Path, "SHA256SUMS");

        Assert.True(CameraPackage.VerifyAgainstSums(zip, out bool checkedSums).Ok);
        Assert.False(checkedSums);

        File.WriteAllText(sums, $"{CameraPackage.HashFile(zip)}  Ven4Docking-Camera-1.3.0.zip\n{new string('e', 64)}  Ven4Docking-Setup-1.3.0.exe\n");
        Assert.True(CameraPackage.VerifyAgainstSums(zip, out checkedSums).Ok);
        Assert.True(checkedSums);

        File.WriteAllText(sums, $"{new string('0', 64)}  Ven4Docking-Camera-1.3.0.zip\n");
        Assert.Equal(ModuleError.HashMismatch, CameraPackage.VerifyAgainstSums(zip, out _).Error);

        File.WriteAllText(sums, $"{new string('0', 64)}  Ven4Docking-Setup-1.3.0.exe\n");
        Assert.Equal(ModuleError.NoChecksum, CameraPackage.VerifyAgainstSums(zip, out _).Error);
    }
}

public class CameraDownloadTests
{
    private const string Name = "Ven4Docking-Camera-1.3.0.zip";

    private static ReleaseAsset[] Assets(string host = "github.com") => new[]
    {
        new ReleaseAsset(Name, new Uri($"https://{host}/Ven4ru/Ven4Docking/releases/download/v1.3.0/{Name}"), null),
        new ReleaseAsset("SHA256SUMS", new Uri("https://github.com/Ven4ru/Ven4Docking/releases/download/v1.3.0/SHA256SUMS"), null),
    };

    private static StubHandler Serve(byte[] zip, string sums) => new((req, _) =>
    {
        var u = req.RequestUri!;
        if (u.Host == "github.com")
        {
            var r = new HttpResponseMessage(HttpStatusCode.Found);
            r.Headers.Location = new Uri($"https://release-assets.githubusercontent.com/x/{Path.GetFileName(u.AbsolutePath)}");
            return r;
        }
        if (u.AbsolutePath.EndsWith("/SHA256SUMS")) return new HttpResponseMessage(HttpStatusCode.OK) { Content = new StringContent(sums) };
        return new HttpResponseMessage(HttpStatusCode.OK) { Content = new ByteArrayContent(zip) };
    });

    [Fact]
    public async Task Package_from_github_is_checked_against_sha256sums()
    {
        using var src = new TempDir();
        using var cache = new TempDir();
        byte[] zip = File.ReadAllBytes(CameraPackages.Create(src.Path));
        var h = Serve(zip, $"{CameraPackages.Sha(zip)}  {Name}\n");
        using var installer = new UpdateInstaller(h, cache.Path);

        var r = await CameraModuleManager.DownloadAsync(installer, Assets());

        Assert.True(r.Ok, r.Error + " " + r.Detail);
        Assert.Equal(Path.Combine(cache.Path, "camera-1.3.0", Name), r.SetupPath);
        Assert.Equal(zip, File.ReadAllBytes(r.SetupPath!));
    }

    [Fact]
    public async Task A_package_not_matching_sha256sums_is_deleted()
    {
        using var src = new TempDir();
        using var cache = new TempDir();
        byte[] zip = File.ReadAllBytes(CameraPackages.Create(src.Path));
        using var installer = new UpdateInstaller(Serve(zip, $"{new string('1', 64)}  {Name}\n"), cache.Path);

        var r = await CameraModuleManager.DownloadAsync(installer, Assets());

        Assert.Equal(UpdateDownloadError.HashMismatch, r.Error);
        Assert.Equal(ModuleError.HashMismatch, CameraModuleManager.FromDownload(r.Error));
        Assert.Empty(Directory.GetFiles(Path.Combine(cache.Path, "camera-1.3.0"), "*.zip*"));
    }

    [Theory]
    [InlineData("evil.example.com")]
    [InlineData("github.com.evil.example")]
    public async Task Non_github_addresses_are_refused_without_a_request(string host)
    {
        using var cache = new TempDir();
        var h = new StubHandler((_, _) => new HttpResponseMessage(HttpStatusCode.OK));
        using var installer = new UpdateInstaller(h, cache.Path);

        var r = await CameraModuleManager.DownloadAsync(installer, Assets(host));

        Assert.Equal(UpdateDownloadError.BadHost, r.Error);
        Assert.Equal(ModuleError.BadHost, CameraModuleManager.FromDownload(r.Error));
        Assert.Empty(h.Calls);
    }

    [Fact]
    public async Task A_redirect_outside_github_is_refused()
    {
        using var cache = new TempDir();
        var h = new StubHandler((req, _) =>
        {
            var r = new HttpResponseMessage(HttpStatusCode.Found);
            r.Headers.Location = new Uri("https://evil.example.com/x.zip");
            return r;
        });
        using var installer = new UpdateInstaller(h, cache.Path);
        Assert.Equal(UpdateDownloadError.BadHost, (await CameraModuleManager.DownloadAsync(installer, Assets())).Error);
    }

    [Fact]
    public async Task A_release_without_the_module_says_so()
    {
        using var installer = new UpdateInstaller(new StubHandler((_, _) => new HttpResponseMessage(HttpStatusCode.OK)), Path.GetTempPath());
        var r = await CameraModuleManager.DownloadAsync(installer, Assets().Skip(1).ToList());
        Assert.Equal(UpdateDownloadError.NoAsset, r.Error);
        Assert.Equal(ModuleError.NoPackage, CameraModuleManager.FromDownload(r.Error));
    }
}

public class CameraModuleManagerTests
{
    private static readonly Version Current = new(1, 3, 0);

    private static (CameraModuleManager Manager, RecordingElevated Runner, List<string> Reloads) Create(string root, int build, string? agent = "agent")
    {
        var runner = new RecordingElevated();
        var reloads = new List<string>();
        string? exe = agent is null ? null : Path.Combine(root, "ven4docking-agent.exe");
        var m = new CameraModuleManager(new ModuleLocation(root, exe), build, runner, _ =>
        {
            reloads.Add("reload");
            return Task.CompletedTask;
        });
        return (m, runner, reloads);
    }

    [Fact]
    public async Task Windows_11_registers_the_camera_with_one_elevated_call_and_reloads_the_agent()
    {
        using var src = new TempDir();
        using var root = new TempDir();
        var (m, runner, reloads) = Create(root.Path, 26300);

        var r = await m.InstallAsync(CameraPackages.Create(src.Path), Current, fromUserFile: false);

        Assert.True(r.Ok, r.Error + " " + r.Detail);
        var call = Assert.Single(runner.Calls);
        Assert.Equal("--camera install", call.Arguments);
        Assert.Equal("runas", call.Verb);
        Assert.True(call.UseShellExecute);
        Assert.Equal(Path.Combine(root.Path, "ven4docking-agent.exe"), call.FileName);
        Assert.Single(reloads);
        Assert.Equal("1.3.0", m.Installed!.Version);
    }

    [Fact]
    public async Task Windows_10_needs_no_administrator_rights()
    {
        using var src = new TempDir();
        using var root = new TempDir();
        var (m, runner, reloads) = Create(root.Path, 19045);

        Assert.True((await m.InstallAsync(CameraPackages.Create(src.Path), Current, fromUserFile: true)).Ok);
        Assert.Empty(runner.Calls);
        Assert.Single(reloads);

        Assert.True((await m.RemoveAsync(vcamRegistered: false)).Ok);
        Assert.Empty(runner.Calls);
        Assert.Null(m.Installed);
    }

    [Fact]
    public async Task Declined_prompt_keeps_the_files_and_can_be_retried()
    {
        using var src = new TempDir();
        using var root = new TempDir();
        var (m, runner, _) = Create(root.Path, 22631);
        runner.Respond = _ => throw new Win32Exception(1223);

        var r = await m.InstallAsync(CameraPackages.Create(src.Path), Current, fromUserFile: false);

        Assert.Equal(ModuleError.Declined, r.Error);
        Assert.Equal("1.3.0", r.Manifest!.Version);
        Assert.NotNull(m.Installed);

        runner.Respond = _ => 0;
        var again = await m.RegisterAsync();
        Assert.True(again.Ok);
        Assert.All(runner.Calls, c => Assert.Equal("--camera install", c.Arguments));
    }

    [Fact]
    public async Task Failed_registration_reports_the_exit_code()
    {
        using var src = new TempDir();
        using var root = new TempDir();
        var (m, runner, _) = Create(root.Path, 22631);
        runner.Respond = _ => 5;
        var r = await m.InstallAsync(CameraPackages.Create(src.Path), Current, fromUserFile: false);
        Assert.Equal(ModuleError.RegisterFailed, r.Error);
        Assert.Equal("5", r.Detail);
    }

    [Fact]
    public async Task Without_the_agent_the_camera_cannot_be_registered()
    {
        using var src = new TempDir();
        using var root = new TempDir();
        var (m, runner, _) = Create(root.Path, 22631, agent: null);
        var r = await m.InstallAsync(CameraPackages.Create(src.Path), Current, fromUserFile: false);
        Assert.Equal(ModuleError.AgentNotFound, r.Error);
        Assert.Empty(runner.Calls);
    }

    [Fact]
    public async Task Removing_on_windows_11_unregisters_first_then_deletes_the_folder()
    {
        using var src = new TempDir();
        using var root = new TempDir();
        var (m, runner, reloads) = Create(root.Path, 22631);
        Assert.True((await m.InstallAsync(CameraPackages.Create(src.Path), Current, fromUserFile: false)).Ok);

        var r = await m.RemoveAsync(vcamRegistered: true);

        Assert.True(r.Ok);
        Assert.Equal(new[] { "--camera install", "--camera remove" }, runner.Calls.Select(c => c.Arguments));
        Assert.False(Directory.Exists(Path.Combine(root.Path, "modules")));
        Assert.Equal(2, reloads.Count);
    }

    [Fact]
    public async Task Declined_removal_leaves_everything_in_place()
    {
        using var src = new TempDir();
        using var root = new TempDir();
        var (m, runner, _) = Create(root.Path, 22631);
        Assert.True((await m.InstallAsync(CameraPackages.Create(src.Path), Current, fromUserFile: false)).Ok);
        runner.Respond = _ => throw new Win32Exception(1223);

        Assert.Equal(ModuleError.Declined, (await m.RemoveAsync(vcamRegistered: true)).Error);
        Assert.NotNull(m.Installed);
    }

    [Fact]
    public async Task A_picked_file_with_a_wrong_sha256sums_line_is_not_installed()
    {
        using var src = new TempDir();
        using var root = new TempDir();
        var (m, runner, reloads) = Create(root.Path, 22631);
        string zip = CameraPackages.Create(src.Path);
        File.WriteAllText(Path.Combine(src.Path, "SHA256SUMS"), $"{new string('9', 64)}  Ven4Docking-Camera-1.3.0.zip\n");

        Assert.Equal(ModuleError.HashMismatch, (await m.InstallAsync(zip, Current, fromUserFile: true)).Error);
        Assert.Null(m.Installed);
        Assert.Empty(runner.Calls);
        Assert.Empty(reloads);
    }

    [Fact]
    public async Task Agent_offline_during_reload_is_not_an_error()
    {
        using var src = new TempDir();
        using var root = new TempDir();
        var m = new CameraModuleManager(new ModuleLocation(root.Path, null), 19045, new RecordingElevated(),
            _ => throw new AdminException(null, "refused"));
        Assert.True((await m.InstallAsync(CameraPackages.Create(src.Path), Current, fromUserFile: false)).Ok);
    }
}

public class CameraAdminTests
{
    [Fact]
    public async Task Camera_status_of_the_contract_is_parsed()
    {
        var h = new StubHandler((_, _) => StubHandler.Json(HttpStatusCode.OK, """
            {"module":{"installed":true,"version":"1.3.0"},"mode":"obs","vcamRegistered":false,"state":"on","phone":"p2",
             "w":1280,"h":720,"fps":29.7,"kbps":2500,"obsUrl":"http://127.0.0.1:8765/camera/ab12.ts","error":null,"future":1}
            """));
        using var c = AdminClient.Create(18765, () => "k", h);

        var s = await c.GetCameraAsync();

        Assert.True(s.ModuleInstalled);
        Assert.Equal("1.3.0", s.Module!.Version);
        Assert.Equal(CameraStates.ModeObs, s.Mode);
        Assert.False(s.VcamRegistered);
        Assert.Equal(CameraStates.On, s.State);
        Assert.Equal("p2", s.Phone);
        Assert.Equal((1280, 720), (s.W, s.H));
        Assert.Equal(29.7, s.Fps);
        Assert.Equal(2500, s.Kbps);
        Assert.Equal("http://127.0.0.1:8765/camera/ab12.ts", s.ObsUrl);
        Assert.Null(s.Error);
        Assert.True(s.Extra!.ContainsKey("future"));
        Assert.Equal("/admin/camera", h.Calls[0].Request.RequestUri!.AbsolutePath);
        Assert.Equal("k", h.Calls[0].Request.Headers.GetValues(AdminClient.KeyHeader).Single());
    }

    [Fact]
    public async Task Agent_without_the_camera_answers_404_and_the_editor_sees_it_as_too_old()
    {
        var h = new StubHandler((_, _) => new HttpResponseMessage(HttpStatusCode.NotFound));
        using var c = AdminClient.Create(18765, () => "k", h);
        var e = await Assert.ThrowsAsync<AdminException>(() => c.GetCameraAsync());
        Assert.True(e.AgentTooOld);
        Assert.False(e.AgentUnreachable);
    }

    [Theory]
    [InlineData(null, "off")]
    [InlineData("off", "off")]
    [InlineData("asking", "asking")]
    [InlineData("on", "on")]
    [InlineData("weird", "off")]
    public void Unknown_states_count_as_off(string? state, string expected) => Assert.Equal(expected, CameraStates.Normalize(state));

    [Fact]
    public async Task Start_and_stop_send_the_contract_bodies()
    {
        var h = new StubHandler((req, body) => StubHandler.Json(HttpStatusCode.OK,
            body!.Contains("start") ? """{"ok":true,"state":"asking"}""" : """{"ok":true}"""));
        using var c = AdminClient.Create(18765, () => "k", h);

        var start = await c.StartCameraAsync("p2");
        var stop = await c.StopCameraAsync();

        Assert.True(start.Ok);
        Assert.Equal("asking", start.State);
        Assert.True(stop.Ok);
        Assert.Equal("""{"op":"start","phone":"p2"}""", h.Calls[0].Body);
        Assert.Equal("""{"op":"stop"}""", h.Calls[1].Body);
        Assert.All(h.Calls, x => Assert.Equal(HttpMethod.Post, x.Request.Method));
    }
}

public class CameraConfigTests
{
    [Fact]
    public void Camera_settings_are_written_in_the_contract_shape()
    {
        var cfg = new DockConfig { Phones = { new PhoneEntry { Id = "p2", Name = "Irbis" } } };
        CameraSettings.SetAllowed(cfg, "p2", true);
        cfg.Camera!.Quality = CameraSettings.Quality480;
        cfg.Camera.Camera = CameraSettings.Back;

        string json = JsonDefaults.Serialize(cfg, indented: false);

        Assert.Contains("""
            "camera":{"phones":["p2"],"quality":"480p15","camera":"back"}
            """.Trim(), json);
    }

    [Fact]
    public void Camera_status_carries_the_network_question()
    {
        var s = JsonDefaults.Deserialize<CameraStatus>("""
            {"module":{"installed":true,"version":"1.3.0"},"state":"off",
             "network":{"name":"Home-WiFi","category":"public","gatewayMac":"a0:b1:c2:d3:e4:f5","verdict":"ask"},
             "trustedNetworks":[{"gatewayMac":"10:20:30:40:50:60","name":"Дача"}]}
            """)!;
        Assert.Equal("Home-WiFi", s.Network!.Name);
        Assert.Equal(CameraStates.NetworkPublic, s.Network.Category);
        Assert.Equal(CameraStates.NetworkAsk, s.Network.Verdict);
        Assert.Equal("a0:b1:c2:d3:e4:f5", s.Network.GatewayMac);
        Assert.Equal("Дача", Assert.Single(s.TrustedNetworks!).Name);
        Assert.Null(s.Extra);

        // an agent before the network check: no question
        var old = JsonDefaults.Deserialize<CameraStatus>("""{"module":{"installed":true},"state":"off"}""")!;
        Assert.Null(old.Network);
    }

    [Fact]
    public void Absent_camera_stays_absent()
    {
        var cfg = JsonDefaults.Deserialize<DockConfig>("""{"version":1,"apps":[],"servers":[],"phones":[]}""")!;
        Assert.Null(cfg.Camera);
        Assert.DoesNotContain("camera", JsonDefaults.Serialize(cfg));
        CameraSettings.SetAllowed(cfg, "p1", false);
        Assert.Null(cfg.Camera);
    }

    [Fact]
    public void Allowing_and_forbidding_a_phone_keeps_everything_else()
    {
        var cfg = JsonDefaults.Deserialize<DockConfig>("""
            {"version":1,"phones":[{"id":"p1","name":"A"},{"id":"p2","name":"B"}],
             "camera":{"phones":["p1"],"quality":"480p15","camera":"0","mirror":true},"futureTop":{"x":1}}
            """)!;

        CameraSettings.SetAllowed(cfg, "p2", true);
        CameraSettings.SetAllowed(cfg, "p2", true);
        Assert.Equal(new[] { "p1", "p2" }, cfg.Camera!.Phones);
        CameraSettings.SetAllowed(cfg, "p1", false);
        Assert.Equal(new[] { "p2" }, cfg.Camera.Phones);

        var back = JsonDefaults.Deserialize<DockConfig>(JsonDefaults.Serialize(cfg))!;
        Assert.Equal("480p15", back.Camera!.Quality);
        Assert.Equal("0", back.Camera.Camera);
        Assert.True(back.Camera.Extra!["mirror"].GetBoolean());
        Assert.True(back.Extra!.ContainsKey("futureTop"));
    }

    [Fact]
    public void A_revoked_phone_is_not_offered()
    {
        var cfg = new DockConfig { Phones = { new PhoneEntry { Id = "p2" } }, Camera = new CameraSettings { Phones = { "p1", "p2", "p2" } } };
        Assert.Equal(new[] { "p2" }, cfg.Camera.KnownPhones(cfg));
    }

    [Theory]
    [InlineData("720p30", "front", true)]
    [InlineData("480p15", "back", true)]
    [InlineData("480p15", "12", true)]
    [InlineData("1080p60", "front", false)]
    [InlineData("720p30", "side", false)]
    [InlineData("720p30", "", false)]
    public void Validator_checks_quality_and_camera(string quality, string camera, bool ok)
    {
        var cfg = new DockConfig { Camera = new CameraSettings { Quality = quality, Camera = camera, Phones = { "p2" } } };
        var issues = ConfigValidator.Validate(cfg);
        Assert.Equal(ok, issues.Count == 0);
        Assert.All(issues, i => Assert.Equal(ConfigIssue.Camera, i.Section));
    }

    [Fact]
    public void Bad_phone_ids_are_refused()
    {
        var cfg = new DockConfig { Camera = new CameraSettings { Phones = { "p2", "../x" } } };
        Assert.Contains(ConfigValidator.Validate(cfg), i => i.Kind == ConfigIssueKinds.BadCamera && i.Id == "phones");
    }
}

public class CameraPhoneModuleTests
{
    private const string Serial = "emulator-5554";

    [Fact]
    public void Adb_commands_name_the_module_package()
    {
        Assert.Equal("shell pm list packages ru.ven4tools.docking.camera", CameraPhoneModule.ListQuery().ToString());
        Assert.Equal("shell dumpsys package ru.ven4tools.docking.camera", CameraPhoneModule.VersionQuery().ToString());
        Assert.Equal(@"install -r C:\m\ven4docking-camera.apk", CameraPhoneModule.Install(@"C:\m\ven4docking-camera.apk").ToString());
        Assert.Equal("uninstall ru.ven4tools.docking.camera", CameraPhoneModule.Uninstall().ToString());
    }

    [Theory]
    [InlineData("package:ru.ven4tools.docking.camera\n", true)]
    [InlineData("package:ru.ven4tools.docking.camera\r\n", true)]
    [InlineData("package:ru.ven4tools.docking\npackage:ru.ven4tools.docking.camera.beta\n", false)]
    [InlineData("", false)]
    public void Only_the_exact_package_line_counts(string output, bool installed) =>
        Assert.Equal(installed, CameraPhoneModule.ParseInstalled(output));

    [Fact]
    public async Task State_of_a_phone_is_read_over_adb()
    {
        var runner = new FakeRunner
        {
            Respond = a => a.Contains("list")
                ? new ProcessResult(0, "package:ru.ven4tools.docking.camera\n", "")
                : new ProcessResult(0, "Packages:\n  Package [ru.ven4tools.docking.camera]\n    versionName=1.3.0\n", ""),
        };
        var adb = new AdbClient("adb.exe", runner);

        var s = await CameraPhoneModule.QueryAsync(adb, Serial);

        Assert.True(s.Installed);
        Assert.Equal("1.3.0", s.Version);
        Assert.All(runner.Calls, c => Assert.Equal(new[] { "-s", Serial }, c.Args.Take(2)));
    }

    [Fact]
    public async Task A_phone_without_the_module_and_an_unauthorized_phone_differ()
    {
        var empty = new AdbClient("adb.exe", new FakeRunner { Respond = _ => new ProcessResult(0, "", "") });
        var none = await CameraPhoneModule.QueryAsync(empty, Serial);
        Assert.False(none.Installed);
        Assert.False(none.Failed);

        var denied = new AdbClient("adb.exe", new FakeRunner { Respond = _ => new ProcessResult(1, "", "error: device unauthorized.") });
        var err = await CameraPhoneModule.QueryAsync(denied, Serial);
        Assert.False(err.Installed);
        Assert.Equal(AdbErrors.Unauthorized, err.ErrorKind);
    }

    [Fact]
    public async Task Install_and_uninstall_report_success_and_known_failures()
    {
        var ok = new FakeRunner
        {
            Respond = a => a.Contains("install") || a.Contains("uninstall")
                ? new ProcessResult(0, "Performing Streamed Install\nSuccess\n", "")
                : new ProcessResult(0, "    versionName=1.3.0\n", ""),
        };
        var adb = new AdbClient("adb.exe", ok);
        var r = await CameraPhoneModule.InstallAsync(adb, Serial, @"C:\m\ven4docking-camera.apk");
        Assert.True(r.Ok);
        Assert.Equal("1.3.0", r.InstalledVersion);
        Assert.True((await CameraPhoneModule.UninstallAsync(adb, Serial)).Ok);

        var sig = new AdbClient("adb.exe", new FakeRunner
        {
            Respond = _ => new ProcessResult(1, "Performing Streamed Install\n", "adb: failed to install x.apk: Failure [INSTALL_FAILED_UPDATE_INCOMPATIBLE: ...]"),
        });
        var bad = await CameraPhoneModule.InstallAsync(sig, Serial, "x.apk");
        Assert.False(bad.Ok);
        Assert.Equal(AdbErrors.SignatureMismatch, bad.ErrorKind);

        var gone = new AdbClient("adb.exe", new FakeRunner { Respond = _ => new ProcessResult(1, "Failure [DELETE_FAILED_INTERNAL_ERROR]\n", "") });
        var u = await CameraPhoneModule.UninstallAsync(gone, Serial);
        Assert.False(u.Ok);
        Assert.Equal(AdbErrors.Other, u.ErrorKind);
    }

    [Fact]
    public async Task The_serial_guard_also_protects_module_installs()
    {
        var adb = new AdbClient("adb.exe", new FakeRunner(), serialPrefix: "emulator-");
        await Assert.ThrowsAsync<InvalidOperationException>(() => CameraPhoneModule.InstallAsync(adb, "R58N12345", "x.apk"));
    }
}

/// <summary>Every <see cref="ModuleError"/> the camera screens show has a text in both languages.</summary>
public class CameraStringsTests
{
    private static Dictionary<string, string> Read(string file) => System.Xml.Linq.XDocument
        .Load(Path.Combine(AppContext.BaseDirectory, "EditorSrc", file)).Root!
        .Elements("data").ToDictionary(e => e.Attribute("name")!.Value, e => e.Element("value")!.Value);

    [Fact]
    public void Built_camera_keys_exist()
    {
        var ru = Read("Strings.resx");
        var keys = Enum.GetNames<ModuleError>().Where(e => e != "None").Select(e => "ModuleErr_" + e)
            .Concat(CameraSettings.Qualities.Select(q => "Camera_Quality_" + q))
            .Concat(CameraSettings.Facings.Select(f => "Camera_Facing_" + f))
            .Concat(new[] { CameraStates.Off, CameraStates.Asking, CameraStates.On }.Select(s => "Camera_State_" + s))
            .Concat(new[] { "Section_Modules", "Section_Camera", "ConfigIssue_" + ConfigIssueKinds.BadCamera });
        var missing = keys.Where(k => !ru.ContainsKey(k)).ToList();
        Assert.Empty(missing);
    }

    [Fact]
    public void UpdateAsksForRightsOnlyWhenTheDllChanged()
    {
        string dir = Path.Combine(Path.GetTempPath(), "v4d-regdll-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        try
        {
            string dll = Path.Combine(dir, CameraModule.DllName);
            File.WriteAllBytes(dll, new byte[] { 1, 2, 3 });
            string hash = Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(new byte[] { 1, 2, 3 })).ToLowerInvariant();
            var same = new ModuleManifest("camera", "1.3.0", "1.3.0", new Dictionary<string, string> { [CameraModule.DllName] = hash });
            var other = same with { Files = new Dictionary<string, string> { [CameraModule.DllName] = new string('0', 64) } };
            Assert.True(CameraModuleManager.RegisteredDllMatches(same, dll));
            Assert.False(CameraModuleManager.RegisteredDllMatches(other, dll));
            Assert.False(CameraModuleManager.RegisteredDllMatches(same, Path.Combine(dir, "missing.dll")));
            Assert.False(CameraModuleManager.RegisteredDllMatches(null, dll));
        }
        finally { Directory.Delete(dir, true); }
    }

    [Theory]
    // installed here, the agent does not see it yet: «Агент пока не видит модуль» — ask again
    [InlineData(true, true, false, false, true)]
    // the agent caught up: stop asking
    [InlineData(true, true, false, true, false)]
    // removed here, the agent still sees it
    [InlineData(false, true, false, true, true)]
    [InlineData(false, true, false, false, false)]
    // agent offline or an agent without the camera (1.2): nothing to wait for
    [InlineData(true, false, false, false, false)]
    [InlineData(true, true, true, false, false)]
    public void Modules_asks_the_agent_again_until_it_catches_up(bool installedHere, bool agentOnline, bool agentWithoutCamera, bool agentSees, bool lags)
    {
        Assert.Equal(lags, CameraModule.AgentLagsBehind(installedHere, agentOnline, agentWithoutCamera, agentSees));
    }
}
