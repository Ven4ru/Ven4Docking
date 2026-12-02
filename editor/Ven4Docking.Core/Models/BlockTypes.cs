using System.Text.Json.Nodes;

namespace Ven4Docking.Core.Models;

/// <summary>A block type (spec §5, spec 1.1 §4, spec 1.2 §5) with its default size and options.</summary>
public sealed record BlockType(string Id, string Glyph, int DefaultW, int DefaultH, string DefaultOptsJson)
{
    public JsonObject CreateDefaultOpts() => (JsonObject)JsonNode.Parse(DefaultOptsJson)!;
}

public static class BlockTypes
{
    public const string Clock = "clock";
    public const string Weather = "weather";
    public const string Cpu = "cpu";
    public const string Gpu = "gpu";
    public const string Ram = "ram";
    public const string Disks = "disks";
    public const string Net = "net";
    public const string Ai = "ai";
    public const string Apps = "apps";
    public const string Media = "media";
    public const string Servers = "servers";
    public const string Phone = "phone";

    // 1.1
    public const string Power = "power";
    public const string Keys = "keys";
    public const string Mixer = "mixer";
    public const string Obs = "obs";
    public const string Notify = "notify";

    // 1.2
    public const string Status = "status";
    public const string System = "system";
    public const string Alerts = "alerts";
    public const string Call = "call";
    public const string Venchik = "venchik";
    public const string Timer = "timer";
    public const string Guest = "guest";
    public const string Calendar = "calendar";
    public const string Github = "github";
    public const string Youtube = "youtube";
    public const string Game = "game";
    public const string Qr = "qr";

    public static readonly IReadOnlyList<string> MediaButtons = new[] { "prev", "playpause", "next", "stop", "volup", "voldown", "mute" };
    public static readonly IReadOnlyList<string> PowerButtons = new[] { "lock", "sleep", "restart", "shutdown" };
    public static readonly IReadOnlyList<string> MixerParts = new[] { "output", "mic", "apps" };
    public static readonly IReadOnlyList<string> ObsParts = new[] { "stream", "record", "scenes", "audio", "stats" };
    public const int NotifyDefaultMax = 5;
    public const int NotifyMaxLimit = 20;

    // Glyphs: Segoe Fluent Icons / Segoe MDL2 Assets code points.
    public static readonly IReadOnlyList<BlockType> All = new[]
    {
        new BlockType(Clock,   "", 3, 2, """{"weather":true,"h24":true}"""),
        new BlockType(Weather, "", 2, 2, "{}"),
        new BlockType(Cpu,     "", 2, 2, """{"cores":true,"style":"big"}"""),
        new BlockType(Gpu,     "", 2, 2, """{"gpu":0,"style":"big"}"""),
        new BlockType(Ram,     "", 2, 1, """{"top":false,"minFree":0,"style":"big"}"""),
        new BlockType(Disks,   "", 2, 1, """{"disks":[],"minFree":0,"showFree":false}"""),
        new BlockType(Net,     "", 2, 2, "{}"),
        new BlockType(Ai,      "", 3, 2, """{"sources":[]}"""),
        new BlockType(Apps,    "", 4, 1, """{"apps":[]}"""),
        new BlockType(Media,   "", 3, 1, """{"buttons":["prev","playpause","next"],"cover":true}"""),
        new BlockType(Servers, "", 4, 2, """{"servers":[]}"""),
        new BlockType(Phone,   "", 2, 1, """{"hotTemp":45}"""),
        new BlockType(Power,   "", 4, 1, """{"buttons":["lock","sleep","restart","shutdown"]}"""),
        new BlockType(Keys,    "", 4, 1, """{"actions":[]}"""),
        new BlockType(Mixer,   "", 3, 2, """{"output":true,"mic":true,"apps":true}"""),
        new BlockType(Obs,     "", 4, 2, """{"stream":true,"record":true,"scenes":true,"audio":true,"stats":true}"""),
        new BlockType(Notify,  "", 3, 2, """{"max":5}"""),
        new BlockType(Status,   "\uE9D9", 3, 2, """{"ids":[]}"""),
        new BlockType(System,   "\uE770", 3, 1, "{}"),
        new BlockType(Alerts,   "\uE7BA", 3, 2, """{"max":5}"""),
        new BlockType(Call,     "\uE717", 4, 2, """{"mic":true,"output":true}"""),
        new BlockType(Venchik,  "\uE76E", 2, 2, """{"caption":true}"""),
        new BlockType(Timer,    "\uE916", 2, 2, """{"mode":"timer","minutes":25,"break":5}"""),
        new BlockType(Guest,    "\uE72E", 1, 1, "{}"),
        new BlockType(Calendar, "\uE787", 3, 2, """{"days":2,"max":5}"""),
        new BlockType(Github,   "\uE943", 3, 2, """{"repos":["Ven4ru/Ven4Docking"]}"""),
        new BlockType(Youtube,  "\uE714", 3, 1, """{"channel":""}"""),
        new BlockType(Game,     "\uE7FC", 3, 2, "{}"),
        new BlockType(Qr,       "\uED14", 2, 2, """{"text":""}"""),
    };

    public static BlockType? Find(string id) => All.FirstOrDefault(t => t.Id == id);
}
