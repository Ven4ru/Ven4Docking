using System.IO.Compression;
using System.Security.Cryptography;
using System.Text;

namespace Ven4Docking.Core.Modules;

/// <summary>
/// Checks and lays out a monitor module package (spec 1.4 §4.1, SEAMS §1): only <c>module.json</c> at the root and the
/// known driver files in <c>driver/</c>; every file must match its SHA-256 in module.json. The files are unpacked into
/// a side folder first and swapped in only when everything matched, so a bad package changes nothing. The driver files
/// are kept byte for byte (the catalog signs them).
/// </summary>
public static class MonitorPackage
{
    private const string NewDir = ".monitor-new";
    private const string OldDir = ".monitor-old";

    /// <summary>Reads and checks the package, then replaces <c>&lt;installRoot&gt;\modules\monitor\</c> with its files.</summary>
    public static async Task<ModuleResult> InstallAsync(string zipPath, string installRoot, Version current, CancellationToken ct = default)
    {
        string modules = Path.Combine(installRoot, CameraModule.ModulesDir);
        string target = MonitorModule.ModuleDir(installRoot);
        string staging = Path.Combine(modules, NewDir);
        string old = Path.Combine(modules, OldDir);
        try
        {
            using var zip = ZipFile.OpenRead(zipPath);
            var entries = new Dictionary<string, ZipArchiveEntry>(StringComparer.Ordinal);
            foreach (var e in zip.Entries)
            {
                string name = e.FullName;
                // a folder entry «driver/» written by some zip tools carries nothing
                if (name == MonitorModule.DriverDir + "/" && e.Length == 0) continue;
                bool allowed = name == CameraModule.ManifestName || MonitorModule.PackageFiles.Contains(name);
                if (!allowed || !entries.TryAdd(name, e)) return new ModuleResult(ModuleError.BadPackage, name);
                long limit = name == CameraModule.ManifestName ? MonitorManifest.MaxBytes : MonitorModule.MaxFileBytes;
                if (e.Length > limit) return new ModuleResult(ModuleError.BadPackage, name);
            }
            if (!entries.TryGetValue(CameraModule.ManifestName, out var manifestEntry))
                return new ModuleResult(ModuleError.BadManifest, CameraModule.ManifestName);

            string manifestText;
            await using (var s = manifestEntry.Open())
            using (var reader = new StreamReader(s, Encoding.UTF8))
                manifestText = await reader.ReadToEndAsync(ct).ConfigureAwait(false);
            var manifest = MonitorManifest.Parse(manifestText, out var why);
            if (manifest is null) return new ModuleResult(ModuleError.BadManifest, why);
            if (manifest.NeedsNewer(current)) return new ModuleResult(ModuleError.NeedsNewer, manifest.Requires) { Monitor = manifest };
            // a file listed in module.json must be in the zip, and a file in the zip must be listed (nothing unchecked)
            var missing = manifest.Files.Keys.FirstOrDefault(n => !entries.ContainsKey(n));
            if (missing is not null) return new ModuleResult(ModuleError.BadPackage, missing);
            var unlisted = entries.Keys.FirstOrDefault(n => n != CameraModule.ManifestName && !manifest.Files.ContainsKey(n));
            if (unlisted is not null) return new ModuleResult(ModuleError.BadPackage, unlisted);

            Directory.CreateDirectory(modules);
            DeleteDir(staging);
            Directory.CreateDirectory(Path.Combine(staging, MonitorModule.DriverDir));
            foreach (var (name, expected) in manifest.Files)
            {
                string actual = await ExtractAsync(entries[name], MonitorModule.FilePath(staging, name), ct).ConfigureAwait(false);
                if (actual != expected)
                {
                    DeleteDir(staging);
                    return new ModuleResult(ModuleError.FileHashMismatch, name) { Monitor = manifest };
                }
            }
            // module.json last: the agent treats its presence as «module installed»
            await File.WriteAllTextAsync(Path.Combine(staging, CameraModule.ManifestName), manifestText, new UTF8Encoding(false), ct)
                .ConfigureAwait(false);

            // swap: old folder aside, new one in, old one away; on failure the old module is put back
            DeleteDir(old);
            if (Directory.Exists(target)) Directory.Move(target, old);
            try { Directory.Move(staging, target); }
            catch (Exception) when (Directory.Exists(old) && !Directory.Exists(target))
            {
                Directory.Move(old, target);
                throw;
            }
            TryDeleteDir(old);
            return new ModuleResult(ModuleError.None) { Monitor = manifest };
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested)
        {
            TryDeleteDir(staging);
            return new ModuleResult(ModuleError.Cancelled);
        }
        catch (InvalidDataException e)
        {
            TryDeleteDir(staging);
            return new ModuleResult(ModuleError.BadPackage, e.Message);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            TryDeleteDir(staging);
            return new ModuleResult(ModuleError.Disk, e.Message);
        }
    }

    /// <summary>Deletes <c>modules\monitor\</c> (and <c>modules\</c> when it became empty).</summary>
    public static ModuleResult RemoveFiles(string installRoot)
    {
        string modules = Path.Combine(installRoot, CameraModule.ModulesDir);
        try
        {
            DeleteDir(MonitorModule.ModuleDir(installRoot));
            DeleteDir(Path.Combine(modules, NewDir));
            DeleteDir(Path.Combine(modules, OldDir));
            if (Directory.Exists(modules) && !Directory.EnumerateFileSystemEntries(modules).Any()) Directory.Delete(modules);
            return new ModuleResult(ModuleError.None);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            return new ModuleResult(ModuleError.Disk, e.Message);
        }
    }

    /// <summary>
    /// True when the driver copy that <c>--monitor install</c> made (<paramref name="driverDir"/>, by default
    /// %ProgramData%\Ven4Docking\vdd\driver) has the INF, DLL and catalog of <paramref name="manifest"/>.
    /// </summary>
    public static bool InstalledDriverMatches(MonitorManifest? manifest, string? driverDir = null)
    {
        if (manifest is null) return false;
        string dir = driverDir ?? MonitorModule.InstalledDriverDir;
        foreach (var name in MonitorModule.DriverFiles)
        {
            if (!manifest.Files.TryGetValue(name, out var want)) return false;
            string path = Path.Combine(dir, Path.GetFileName(name));
            try
            {
                if (!File.Exists(path) || CameraPackage.HashFile(path) != want) return false;
            }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return false; }
        }
        return true;
    }

    private static async Task<string> ExtractAsync(ZipArchiveEntry entry, string path, CancellationToken ct)
    {
        using var hash = IncrementalHash.CreateHash(HashAlgorithmName.SHA256);
        await using var src = entry.Open();
        await using var dst = new FileStream(path, FileMode.CreateNew, FileAccess.Write, FileShare.None, 81920, useAsync: true);
        var buf = new byte[81920];
        long total = 0;
        int n;
        while ((n = await src.ReadAsync(buf, ct).ConfigureAwait(false)) > 0)
        {
            total += n;
            // the size in the zip directory may lie; stop at the limit anyway
            if (total > MonitorModule.MaxFileBytes) throw new InvalidDataException(entry.FullName);
            hash.AppendData(buf, 0, n);
            await dst.WriteAsync(buf.AsMemory(0, n), ct).ConfigureAwait(false);
        }
        return Convert.ToHexStringLower(hash.GetHashAndReset());
    }

    private static void DeleteDir(string dir)
    {
        if (Directory.Exists(dir)) Directory.Delete(dir, recursive: true);
    }

    private static void TryDeleteDir(string dir)
    {
        try { DeleteDir(dir); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
    }
}
