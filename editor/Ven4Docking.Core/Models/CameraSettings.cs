using System.Text.Json;
using System.Text.Json.Serialization;
using System.Text.RegularExpressions;

namespace Ven4Docking.Core.Models;

/// <summary>
/// <c>config.camera</c> (spec 1.3 §11): phones allowed to stream their camera to the PC, quality and which camera of
/// the phone. Absent → no phone may stream. Unknown fields are kept.
/// </summary>
public sealed partial class CameraSettings
{
    public const string Quality720 = "720p30";
    public const string Quality480 = "480p15";
    public const string Front = "front";
    public const string Back = "back";

    public static readonly IReadOnlyList<string> Qualities = new[] { Quality720, Quality480 };
    public static readonly IReadOnlyList<string> Facings = new[] { Front, Back };

    public List<string> Phones { get; set; } = new();
    public string Quality { get; set; } = Quality720;

    /// <summary>front | back | a camera id of the phone (digits, as Camera2 names them).</summary>
    public string Camera { get; set; } = Front;

    [JsonExtensionData]
    public Dictionary<string, JsonElement>? Extra { get; set; }

    [GeneratedRegex(@"^[0-9]{1,3}$")]
    private static partial Regex CameraIdPattern();

    public static bool IsValidQuality(string? q) => q is Quality720 or Quality480;

    public static bool IsValidCamera(string? c) => c is Front or Back || (c is not null && CameraIdPattern().IsMatch(c));

    public bool IsAllowed(string phoneId) => Phones.Contains(phoneId, StringComparer.Ordinal);

    /// <summary>
    /// Allows or forbids the camera for a phone. Creates <c>config.camera</c> on the first allowed phone; other phones,
    /// quality, camera and unknown fields stay as they were.
    /// </summary>
    public static void SetAllowed(DockConfig config, string phoneId, bool allowed)
    {
        if (string.IsNullOrEmpty(phoneId)) return;
        if (allowed)
        {
            var cam = config.Camera ??= new CameraSettings();
            if (!cam.IsAllowed(phoneId)) cam.Phones.Add(phoneId);
        }
        else
        {
            config.Camera?.Phones.RemoveAll(p => p == phoneId);
        }
    }

    /// <summary>Phones of the list that are still in <c>config.phones</c> (a revoked phone loses the permission).</summary>
    public IReadOnlyList<string> KnownPhones(DockConfig config) =>
        Phones.Where(id => config.Phones.Any(p => p.Id == id)).Distinct(StringComparer.Ordinal).ToList();
}
