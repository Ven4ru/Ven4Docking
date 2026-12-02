using System.IO.Pipes;
using System.Security.Cryptography;
using System.Text;

namespace Ven4Docking.Core.Instance;

/// <summary>
/// One editor per data folder. The first copy holds a named mutex and listens on a pipe of the current user; a second
/// copy (a shortcut clicked again, the agent's tray menu) hands its command line to the first one and exits, and the
/// first one brings its window forward and opens what was asked (<c>--section</c>, <c>--update</c>, <c>--wizard</c>).
/// A different <c>VEN4DOCKING_HOME</c> is a different editor (tests, a second agent).
/// </summary>
public sealed class SingleInstance : IDisposable
{
    private readonly Mutex _mutex;
    private readonly string _pipe;
    private readonly CancellationTokenSource _cts = new();
    private bool _owned;

    public SingleInstance(string name)
    {
        _pipe = name;
        _mutex = new Mutex(true, @"Local\" + name, out bool created);
        _owned = created;
        if (!created)
        {
            // the first copy closed between its start and ours: the mutex is ours now
            try { _owned = _mutex.WaitOne(0); }
            catch (AbandonedMutexException) { _owned = true; }
        }
    }

    /// <summary>This is the only editor for its data folder.</summary>
    public bool IsFirst => _owned;

    /// <summary>The name for a data folder: the same folder written differently is the same editor.</summary>
    public static string NameFor(string home)
    {
        string full = Path.GetFullPath(home).TrimEnd('\\', '/').ToLowerInvariant();
        byte[] h = SHA256.HashData(Encoding.UTF8.GetBytes(full));
        return "Ven4Docking.Editor." + Convert.ToHexString(h, 0, 8);
    }

    /// <summary>First copy: <paramref name="onArgs"/> gets the command line of every later start (on a pool thread).</summary>
    public void Listen(Action<string[]> onArgs)
    {
        if (!_owned) throw new InvalidOperationException("not the first instance");
        var ct = _cts.Token;
        _ = Task.Run(async () =>
        {
            while (!ct.IsCancellationRequested)
            {
                try
                {
                    await using var server = new NamedPipeServerStream(_pipe, PipeDirection.In, 1, PipeTransmissionMode.Byte,
                        PipeOptions.Asynchronous | PipeOptions.CurrentUserOnly);
                    await server.WaitForConnectionAsync(ct).ConfigureAwait(false);
                    using var reader = new StreamReader(server, Encoding.UTF8);
                    string text = await reader.ReadToEndAsync(ct).ConfigureAwait(false);
                    onArgs(Decode(text));
                }
                catch (OperationCanceledException) { return; }
                catch (IOException) { /* a client went away mid-message: wait for the next one */ }
            }
        }, ct);
    }

    /// <summary>Second copy: hands <paramref name="args"/> to the first one; false when it does not answer in time.</summary>
    public static bool Send(string name, IReadOnlyList<string> args, TimeSpan timeout)
    {
        var until = DateTime.UtcNow + timeout;
        while (true)
        {
            try
            {
                using var client = new NamedPipeClientStream(".", name, PipeDirection.Out, PipeOptions.CurrentUserOnly);
                int left = (int)Math.Max(1, (until - DateTime.UtcNow).TotalMilliseconds);
                client.Connect(Math.Min(left, 1000));
                byte[] data = Encoding.UTF8.GetBytes(Encode(args));
                client.Write(data, 0, data.Length);
                client.Flush();
                return true;
            }
            catch (Exception e) when (e is TimeoutException or IOException)
            {
                // the first copy is still starting (its pipe is not open yet) or serves another start
                if (DateTime.UtcNow >= until) return false;
                Thread.Sleep(100);
            }
        }
    }

    /// <summary>One argument per line; an argument never holds a line break in our command lines, drop any.</summary>
    public static string Encode(IReadOnlyList<string> args) => string.Join("\n", args.Select(a => a.Replace("\r", "").Replace("\n", " ")));

    public static string[] Decode(string text) => text.Length == 0 ? Array.Empty<string>() : text.Split('\n');

    public void Dispose()
    {
        _cts.Cancel();
        if (_owned)
        {
            try { _mutex.ReleaseMutex(); }
            catch (ApplicationException) { /* released by another thread: nothing to do */ }
            _owned = false;
        }
        _mutex.Dispose();
        _cts.Dispose();
    }
}
