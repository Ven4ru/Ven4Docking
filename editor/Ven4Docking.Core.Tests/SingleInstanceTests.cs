using Ven4Docking.Core.Instance;
using Xunit;

namespace Ven4Docking.Core.Tests;

/// <summary>1.3.1: one editor per data folder; a second start hands its command line to the open one.</summary>
public class SingleInstanceTests
{
    private static string UniqueName() => "Ven4Docking.Editor.Test." + Guid.NewGuid().ToString("N");

    /// <summary>Another process in real life: a mutex is re-entrant on the thread that owns it, so use another thread.</summary>
    private static T OnOtherThread<T>(Func<T> f)
    {
        T result = default!;
        var t = new Thread(() => result = f());
        t.Start();
        t.Join();
        return result;
    }

    [Fact]
    public void Same_folder_written_differently_is_the_same_editor()
    {
        string home = Path.Combine(Path.GetTempPath(), "V4D-Home");
        Assert.Equal(SingleInstance.NameFor(home), SingleInstance.NameFor(home.ToLowerInvariant() + "\\"));
        Assert.NotEqual(SingleInstance.NameFor(home), SingleInstance.NameFor(home + "-other"));
        Assert.StartsWith("Ven4Docking.Editor.", SingleInstance.NameFor(home));
    }

    [Fact]
    public void Second_start_hands_its_arguments_to_the_first_and_does_not_open()
    {
        string name = UniqueName();
        using var first = new SingleInstance(name);
        Assert.True(first.IsFirst);
        string[]? got = null;
        using var done = new ManualResetEventSlim();
        first.Listen(a => { got = a; done.Set(); });

        bool secondIsFirst = OnOtherThread(() =>
        {
            using var second = new SingleInstance(name);
            return second.IsFirst;
        });
        Assert.False(secondIsFirst);

        Assert.True(SingleInstance.Send(name, new[] { "--section", "Modules" }, TimeSpan.FromSeconds(5)));
        Assert.True(done.Wait(TimeSpan.FromSeconds(5)), "the first copy got the start");
        Assert.Equal(new[] { "--section", "Modules" }, got);
    }

    [Fact]
    public void A_start_without_arguments_still_reaches_the_first_copy()
    {
        string name = UniqueName();
        using var first = new SingleInstance(name);
        string[]? got = null;
        using var done = new ManualResetEventSlim();
        first.Listen(a => { got = a; done.Set(); });
        Assert.True(SingleInstance.Send(name, Array.Empty<string>(), TimeSpan.FromSeconds(5)));
        Assert.True(done.Wait(TimeSpan.FromSeconds(5)));
        Assert.Empty(got!);
    }

    [Fact]
    public void After_the_first_copy_closes_the_next_start_is_first()
    {
        string name = UniqueName();
        var first = new SingleInstance(name);
        Assert.True(first.IsFirst);
        first.Dispose();
        Assert.True(OnOtherThread(() =>
        {
            using var next = new SingleInstance(name);
            return next.IsFirst;
        }));
    }

    [Fact]
    public void Nobody_listening_send_gives_up()
    {
        var t0 = DateTime.UtcNow;
        Assert.False(SingleInstance.Send(UniqueName(), new[] { "--update" }, TimeSpan.FromMilliseconds(600)));
        Assert.True(DateTime.UtcNow - t0 < TimeSpan.FromSeconds(5));
    }

    [Fact]
    public void Arguments_survive_the_pipe()
    {
        var args = new[] { "--section", "Камера", "--wizard" };
        Assert.Equal(args, SingleInstance.Decode(SingleInstance.Encode(args)));
        Assert.Equal(new[] { "a b" }, SingleInstance.Decode(SingleInstance.Encode(new[] { "a\r\nb" })));
        Assert.Empty(SingleInstance.Decode(""));
    }
}
