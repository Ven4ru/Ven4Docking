using System.Runtime.InteropServices;
using System.Windows;
using Ven4Docking.Core.Instance;
using Ven4Docking.Core.Storage;
using Ven4Docking.Editor.Themes;
using Ven4Docking.Editor.ViewModels;

namespace Ven4Docking.Editor;

/// <summary>
/// Command line: <c>--section Phones|Screens|Apps|Buttons|Servers|Ai|Notify|Alerts|Integrations|Modules|Camera|Settings|About</c> opens a section,
/// <c>--wizard</c> opens the phone wizard (used for screenshots and by the tray menu of the agent),
/// <c>--update</c> opens «О программе» and checks for a newer release (tray menu of the agent; installing needs the button).
/// One editor per data folder: a second start brings the open window forward and passes its command line to it.
/// Environment: VEN4DOCKING_HOME (data folder), VEN4DOCKING_ADB_ONLY (adb serial prefix guard),
/// VEN4DOCKING_NO_UPDATE_CHECK=1 (no GitHub check), VEN4DOCKING_NO_WEBVIEW=1 (act as if WebView2 Runtime were missing).
/// </summary>
public partial class App : Application
{
    private SingleInstance? _instance;

    [DllImport("user32.dll")]
    private static extern bool AllowSetForegroundWindow(int processId);

    private const int AnyProcess = -1;

    protected override async void OnStartup(StartupEventArgs e)
    {
        base.OnStartup(e);
        var paths = EditorPaths.FromEnvironment();
        string name = SingleInstance.NameFor(paths.Home);
        _instance = new SingleInstance(name);
        if (!_instance.IsFirst)
        {
            // the user started us, so we may hand the foreground to the open editor
            AllowSetForegroundWindow(AnyProcess);
            if (SingleInstance.Send(name, e.Args, TimeSpan.FromSeconds(5)))
            {
                Shutdown();
                return;
            }
            // the open editor does not answer (hung?): open anyway rather than leave the user with nothing
        }

        DispatcherUnhandledException += (_, ex) =>
        {
            // Keep the editor alive (unsaved edits!) and tell the user what failed.
            MessageBox.Show(ex.Exception.Message, "Ven4Docking", MessageBoxButton.OK, MessageBoxImage.Error);
            ex.Handled = true;
        };
        ThemeManager.Apply(ThemeManager.Teal);

        var session = new EditorSession(paths);
        var vm = new MainViewModel(session);
        var window = new MainWindow { DataContext = vm };
        MainWindow = window;
        window.Show();

        // --update (tray of the agent): open «О программе» and check; installing still waits for the button.
        bool update = e.Args.Contains("--update");
        await vm.InitializeAsync(forceUpdateCheck: update);
        ApplyArgs(vm, e.Args, startup: true);
        if (_instance.IsFirst)
            _instance.Listen(args => Dispatcher.BeginInvoke(() => OnSecondStart(window, vm, args)));
    }

    /// <summary>Another start of the editor: show this window and open what it asked for.</summary>
    private static void OnSecondStart(Window window, MainViewModel vm, string[] args)
    {
        if (window.WindowState == WindowState.Minimized) window.WindowState = WindowState.Normal;
        window.Show();
        window.Activate();
        // Activate alone does not always win the foreground on Windows: a moment on top does
        window.Topmost = true;
        window.Topmost = false;
        window.Focus();
        ApplyArgs(vm, args, startup: false);
    }

    private static void ApplyArgs(MainViewModel vm, string[] args, bool startup)
    {
        string? section = Arg(args, "--section");
        if (section is not null) vm.Select(section);
        if (args.Contains("--update"))
        {
            vm.Select("About");
            if (!startup) _ = vm.About.CheckUpdatesCommand.ExecuteAsync(null);
        }
        if (args.Contains("--wizard"))
        {
            vm.Select("Phones");
            vm.Phones.OpenWizardCommand.Execute(null);
        }
    }

    private static string? Arg(string[] args, string name)
    {
        int i = Array.IndexOf(args, name);
        return i >= 0 && i + 1 < args.Length ? args[i + 1] : null;
    }

    protected override void OnExit(ExitEventArgs e)
    {
        _instance?.Dispose();
        base.OnExit(e);
    }
}
