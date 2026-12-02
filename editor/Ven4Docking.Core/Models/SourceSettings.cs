using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using Ven4Docking.Core.Security;

namespace Ven4Docking.Core.Models;

/// <summary><c>config.call</c> (spec 1.2 §4): programs that use the microphone but are not a call.</summary>
public sealed class CallSettings
{
    public const int MaxIgnore = 50;

    public List<string> Ignore { get; set; } = new();

    [JsonExtensionData]
    public Dictionary<string, JsonElement>? Extra { get; set; }
}

/// <summary><c>config.games</c>: exe names without a path, plus «узнавать по папкам магазинов».</summary>
public sealed class GameSettings
{
    public const int MaxExes = 50;

    public List<string> Exes { get; set; } = new();
    public bool Auto { get; set; } = true;

    [JsonExtensionData]
    public Dictionary<string, JsonElement>? Extra { get; set; }
}

/// <summary><c>config.calendar</c>: ICS links of the user, each one a secret under DPAPI.</summary>
public sealed class CalendarSettings
{
    public const int MaxSources = 5;

    /// <summary>«Занято» instead of the event titles.</summary>
    public bool BusyOnly { get; set; }

    public List<CalendarSource> Sources { get; set; } = new();

    [JsonExtensionData]
    public Dictionary<string, JsonElement>? Extra { get; set; }
}

public sealed class CalendarSource
{
    public const int MaxName = 64;
    public const int MaxUrl = 2048;

    public string Id { get; set; } = "";
    public string Name { get; set; } = "";

    /// <summary>DPAPI (current user) ciphertext in base64. Empty in PUT keeps the stored one (by <see cref="Id"/>).</summary>
    public string? UrlDpapi { get; set; }

    [JsonExtensionData]
    public Dictionary<string, JsonElement>? Extra { get; set; }

    [JsonIgnore] public bool HasUrl => !string.IsNullOrEmpty(UrlDpapi);

    /// <summary>webcal://… → https://…; null unless it is an absolute https link without a user name in it.</summary>
    public static string? NormalizeUrl(string? text)
    {
        string t = (text ?? "").Trim();
        if (t.StartsWith("webcal://", StringComparison.OrdinalIgnoreCase)) t = "https://" + t["webcal://".Length..];
        if (t.Length is 0 or > MaxUrl || t.Any(c => char.IsControl(c) || char.IsWhiteSpace(c))) return null;
        return Uri.TryCreate(t, UriKind.Absolute, out var u) && u.Scheme == Uri.UriSchemeHttps
            && u.Host.Length > 0 && u.UserInfo.Length == 0 ? t : null;
    }

    /// <summary>Stores the link encrypted; false (nothing changed) when it is not a usable link.</summary>
    public bool SetUrl(string? text)
    {
        if (NormalizeUrl(text) is not { } url) return false;
        UrlDpapi = Dpapi.Protect(url);
        return true;
    }
}

/// <summary>Exe name lists of the config: one name per line in the editor.</summary>
public static class ExeNames
{
    private static readonly char[] Forbidden = { '\\', '/', ':', '*', '?', '"', '<', '>', '|' };

    /// <summary>Same as <c>valid_exe_name</c> of the agent: a file name, not a path.</summary>
    public static bool IsValid(string? name)
    {
        string n = (name ?? "").Trim();
        return n.Length is > 0 and <= 260 && n.IndexOfAny(Forbidden) < 0 && !n.Any(char.IsControl);
    }

    /// <summary>Lines (or a list with commas) → names without paths and repeats.</summary>
    public static List<string> Parse(string? text) => (text ?? "")
        .Split(new[] { '\n', '\r', ',', ';' }, StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries)
        .Select(LayoutScreen.NormalizeForApp)
        .OfType<string>()
        .Distinct(StringComparer.OrdinalIgnoreCase)
        .ToList();
}

/// <summary>The link sent to the «QR» blocks (POST /admin/qr).</summary>
public static class QrLink
{
    public const int MaxLength = 512;

    /// <summary>Bytes that fit the panel's encoder: byte mode, level M, version 10.</summary>
    public const int MaxCodeBytes = 213;

    public static bool IsValid(string? text)
    {
        string t = text ?? "";
        return t.Length is > 0 and <= MaxLength && !t.Any(c => char.IsControl(c) || char.IsWhiteSpace(c))
            && Uri.TryCreate(t, UriKind.Absolute, out var u) && u.Scheme is "http" or "https" && u.Host.Length > 0;
    }

    public static bool FitsCode(string text) => Encoding.UTF8.GetByteCount(text) <= MaxCodeBytes;
}

/// <summary>Themes of the panel (spec 1.2 §9); the editor itself has its own three.</summary>
public static class PanelThemes
{
    public static readonly IReadOnlyList<string> All = new[] { "dark", "teal", "green", "light", "terminal", "neon", "paper" };

    public static bool IsKnown(string? theme) => theme is not null && All.Contains(theme);
}

/// <summary><c>phones[].saver</c>: clock, date, weather and Venchik after a while without touches.</summary>
public sealed class SaverSettings
{
    public const int MinAfter = 1, MaxAfter = 240;

    public bool Enabled { get; set; }
    public int AfterMin { get; set; } = 10;
    public bool Venchik { get; set; } = true;
    public bool Weather { get; set; } = true;

    [JsonExtensionData]
    public Dictionary<string, JsonElement>? Extra { get; set; }
}

/// <summary><c>phones[].guestHide</c>: block types hidden while the panel is in the guest mode.</summary>
public static class GuestHide
{
    public static readonly IReadOnlyList<string> Default = new[]
    {
        BlockTypes.Notify, BlockTypes.Media, BlockTypes.Servers, BlockTypes.Calendar, BlockTypes.Ai, BlockTypes.Status,
    };

    /// <summary>Every type that can be hidden: all but the guest button itself.</summary>
    public static IReadOnlyList<string> Choices { get; } =
        BlockTypes.All.Select(t => t.Id).Where(t => t != BlockTypes.Guest).ToList();
}
