using System.IO.Compression;
using System.Security.Cryptography;
using System.Text;
using Ven4Docking.Core.Net;

namespace Ven4Docking.Core.Modules;

public enum ModuleError
{
    None,
    /// <summary>The release has no Ven4Docking-Camera-X.Y.Z.zip or no SHA256SUMS.</summary>
    NoPackage,
    /// <summary>SHA256SUMS has no line for the package.</summary>
    NoChecksum,
    /// <summary>A download (or a redirect) points outside GitHub.</summary>
    BadHost,
    Network,
    /// <summary>The package does not match SHA256SUMS.</summary>
    HashMismatch,
    /// <summary>Not a zip, unexpected entries, folders inside, a file too big.</summary>
    BadPackage,
    /// <summary>module.json is missing or invalid.</summary>
    BadManifest,
    /// <summary>A file of the package does not match its SHA-256 in module.json; nothing was installed.</summary>
    FileHashMismatch,
    /// <summary>The module needs a newer Ven4Docking (Detail = the version it needs).</summary>
    NeedsNewer,
    Disk,
    Cancelled,
    /// <summary>The user answered «Нет» to the administrator prompt.</summary>
    Declined,
    /// <summary><c>ven4docking-agent.exe --camera install|remove</c> failed.</summary>
    RegisterFailed,
    /// <summary>ven4docking-agent.exe was not found, so the camera cannot be registered.</summary>
    AgentNotFound,
}

public sealed record ModuleResult(ModuleError Error, string? Detail = null, ModuleManifest? Manifest = null)
{
    public bool Ok => Error == ModuleError.None;

    /// <summary>The monitor module's manifest (1.4); <see cref="Manifest"/> is the camera's.</summary>
    public MonitorManifest? Monitor { get; init; }
}

/// <summary>
/// Checks and lays out a camera module package (spec 1.3 §5.1): only module.json, ven4docking-vcam.dll and
/// ven4docking-camera.apk at the root of the zip; every file must match its SHA-256 in module.json. The files are
/// unpacked into a side folder first and swapped in only when everything matched, so a bad package changes nothing.
/// </summary>
public static class CameraPackage
{
    private const string NewDir = ".camera-new";
    private const string OldDir = ".camera-old";

    /// <summary>
    /// A package picked from a folder: if SHA256SUMS lies next to it, the package must be listed there and match.
    /// Without SHA256SUMS only the hashes of module.json are checked. <paramref name="checkedSums"/> says which.
    /// </summary>
    public static ModuleResult VerifyAgainstSums(string zipPath, out bool checkedSums)
    {
        checkedSums = false;
        string sumsPath = Path.Combine(Path.GetDirectoryName(Path.GetFullPath(zipPath))!, UpdateInstaller.SumsName);
        try
        {
            if (!File.Exists(sumsPath)) return new ModuleResult(ModuleError.None);
            if (new FileInfo(sumsPath).Length > UpdateInstaller.MaxSumsBytes) return new ModuleResult(ModuleError.NoChecksum, UpdateInstaller.SumsName);
            var sums = UpdateInstaller.ParseSums(File.ReadAllText(sumsPath, Encoding.UTF8));
            string name = Path.GetFileName(zipPath);
            if (!sums.TryGetValue(name, out var expected)) return new ModuleResult(ModuleError.NoChecksum, name);
            checkedSums = true;
            return HashFile(zipPath) == expected ? new ModuleResult(ModuleError.None) : new ModuleResult(ModuleError.HashMismatch, name);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            return new ModuleResult(ModuleError.Disk, e.Message);
        }
    }

    /// <summary>Reads and checks the package, then replaces <c>&lt;installRoot&gt;\modules\camera\</c> with its files.</summary>
    public static async Task<ModuleResult> InstallAsync(string zipPath, string installRoot, Version current, CancellationToken ct = default)
    {
        string modules = Path.Combine(installRoot, CameraModule.ModulesDir);
        string target = CameraModule.ModuleDir(installRoot);
        string staging = Path.Combine(modules, NewDir);
        string old = Path.Combine(modules, OldDir);
        ModuleManifest manifest;
        try
        {
            using var zip = ZipFile.OpenRead(zipPath);
            var entries = new Dictionary<string, ZipArchiveEntry>(StringComparer.Ordinal);
            foreach (var e in zip.Entries)
            {
                string name = e.FullName;
                bool allowed = name == CameraModule.ManifestName || CameraModule.PackageFiles.Contains(name);
                if (!allowed || !entries.TryAdd(name, e)) return new ModuleResult(ModuleError.BadPackage, name);
                long limit = name == CameraModule.ManifestName ? CameraModule.MaxManifestBytes : CameraModule.MaxFileBytes;
                if (e.Length > limit) return new ModuleResult(ModuleError.BadPackage, name);
            }
            if (!entries.TryGetValue(CameraModule.ManifestName, out var manifestEntry))
                return new ModuleResult(ModuleError.BadManifest, CameraModule.ManifestName);

            string manifestText;
            await using (var s = manifestEntry.Open())
            using (var reader = new StreamReader(s, Encoding.UTF8))
                manifestText = await reader.ReadToEndAsync(ct).ConfigureAwait(false);
            var parsed = ModuleManifest.Parse(manifestText, out var why);
            if (parsed is null) return new ModuleResult(ModuleError.BadManifest, why);
            manifest = parsed;
            if (manifest.NeedsNewer(current)) return new ModuleResult(ModuleError.NeedsNewer, manifest.MinVen4Docking, manifest);
            var missing = manifest.Files.Keys.FirstOrDefault(n => !entries.ContainsKey(n));
            if (missing is not null) return new ModuleResult(ModuleError.BadPackage, missing);

            Directory.CreateDirectory(modules);
            DeleteDir(staging);
            Directory.CreateDirectory(staging);
            foreach (var (name, expected) in manifest.Files)
            {
                string actual = await ExtractAsync(entries[name], Path.Combine(staging, name), ct).ConfigureAwait(false);
                if (actual != expected)
                {
                    DeleteDir(staging);
                    return new ModuleResult(ModuleError.FileHashMismatch, name, manifest);
                }
            }
            // module.json last: the agent treats its presence as «module installed»
            await File.WriteAllTextAsync(Path.Combine(staging, CameraModule.ManifestName), manifestText, new UTF8Encoding(false), ct)
                .ConfigureAwait(false);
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

        // swap: old folder aside, new one in, old one away; on failure the old module is put back
        try
        {
            DeleteDir(old);
            if (Directory.Exists(target)) Directory.Move(target, old);
            try { Directory.Move(staging, target); }
            catch (Exception) when (Directory.Exists(old) && !Directory.Exists(target))
            {
                Directory.Move(old, target);
                throw;
            }
            TryDeleteDir(old);
            return new ModuleResult(ModuleError.None, Manifest: manifest);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            TryDeleteDir(staging);
            return new ModuleResult(ModuleError.Disk, e.Message);
        }
    }

    /// <summary>Deletes <c>modules\camera\</c> (and <c>modules\</c> when it became empty).</summary>
    public static ModuleResult RemoveFiles(string installRoot)
    {
        string modules = Path.Combine(installRoot, CameraModule.ModulesDir);
        try
        {
            DeleteDir(CameraModule.ModuleDir(installRoot));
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
            if (total > CameraModule.MaxFileBytes) throw new InvalidDataException(entry.FullName);
            hash.AppendData(buf, 0, n);
            await dst.WriteAsync(buf.AsMemory(0, n), ct).ConfigureAwait(false);
        }
        return Convert.ToHexStringLower(hash.GetHashAndReset());
    }

    public static string HashFile(string path)
    {
        using var fs = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read);
        return Convert.ToHexStringLower(SHA256.HashData(fs));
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
