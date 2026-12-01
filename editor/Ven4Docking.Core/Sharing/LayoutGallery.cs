using System.Reflection;
using System.Text;
using System.Text.Json.Nodes;

namespace Ven4Docking.Core.Sharing;

/// <summary>
/// Built-in layouts (spec 1.2 §11): embedded <c>.v4dock</c> files, read by the same strict import as any other file.
/// Screen names are Russian; <c>screensEn</c> holds the English ones in the same order.
/// </summary>
public static class LayoutGallery
{
    public static readonly IReadOnlyList<string> Ids = new[]
    {
        "classic", "pc-monitor", "apps-only", "workday", "streamer", "game", "living-room",
    };

    public static ImportPlan Load(string id, string language = "ru")
    {
        if (!Ids.Contains(id)) throw new ArgumentException("Unknown gallery layout: " + id, nameof(id));
        var root = (JsonObject)JsonNode.Parse(ReadResource(id))!;
        if (language == "en" && root["screensEn"] is JsonArray names)
        {
            var screens = (JsonArray)root["layout"]!["screens"]!;
            for (int i = 0; i < screens.Count && i < names.Count; i++) screens[i]!["name"] = names[i]!.GetValue<string>();
        }
        root.Remove("screensEn");
        var (plan, error) = LayoutImport.Parse(Encoding.UTF8.GetBytes(root.ToJsonString()));
        return plan ?? throw new InvalidDataException($"Gallery layout {id}: {error}");
    }

    internal static string ReadResource(string id)
    {
        using var s = Assembly.GetExecutingAssembly().GetManifestResourceStream($"Gallery.{id}{LayoutPackage.Extension}")
            ?? throw new InvalidDataException("No gallery resource: " + id);
        using var r = new StreamReader(s, Encoding.UTF8);
        return r.ReadToEnd();
    }
}
