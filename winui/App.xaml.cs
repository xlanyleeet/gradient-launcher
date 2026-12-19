using Microsoft.UI.Xaml;
using Microsoft.Windows.AppLifecycle;

namespace Gradient;

public partial class App : Application
{
    private MainWindow? window;
    private AppInstance? primaryInstance;
    public App()
    {
        InitializeComponent();
        UnhandledException += OnUnhandledException;
    }

    private static void OnUnhandledException(object sender, Microsoft.UI.Xaml.UnhandledExceptionEventArgs e)
    {
        Program.WriteCrashLog("Application.UnhandledException", e.Exception, e.Message);
        // Обробники `async void` у UI не повинні закривати лаунчер через одну
        // неперехоплену помилку: її записано в crash-лог, а застосунок працює далі.
        // Завершуємося лише при станах, після яких процес не можна вважати цілим.
        e.Handled = e.Exception is not (OutOfMemoryException or StackOverflowException
            or AccessViolationException or InvalidProgramException or BadImageFormatException);
    }

    protected override async void OnLaunched(LaunchActivatedEventArgs args)
    {
        try { await Launch(); }
        catch (Exception error)
        {
            Program.WriteStartupError(error);
            throw;
        }
    }

    private async Task Launch()
    {
        var current = AppInstance.GetCurrent();
        var activation = current.GetActivatedEventArgs();
        var primary = AppInstance.FindOrRegisterForKey("GradientLauncher");
        if (!primary.IsCurrent)
        {
            await primary.RedirectActivationToAsync(activation);
            Exit();
            return;
        }
        var mainWindow = new MainWindow();
        window = mainWindow;
        primaryInstance = primary;
        primaryInstance.Activated += (_, incoming) =>
        {
            mainWindow.DispatcherQueue.TryEnqueue(async () =>
            {
                try
                {
                    mainWindow.RestoreFromBackground();
                    await HandleActivation(mainWindow, incoming);
                }
                catch (Exception error)
                {
                    Program.WriteCrashLog("PrimaryInstance.Activated", error);
                }
            });
        };
        mainWindow.Activate();
        if (await HandleActivation(mainWindow, activation)) return;
        if (Environment.GetCommandLineArgs().Skip(1).FirstOrDefault(MainWindow.IsModpackPath) is { } path)
        {
            await mainWindow.ReceiveModpack(path);
            return;
        }
        var link = Environment.GetCommandLineArgs().Skip(1)
            .FirstOrDefault(arg => Uri.TryCreate(arg, UriKind.Absolute, out var uri)
                && uri.Scheme is "gradient-native" or "gradient" or "modrinth" or "https");
        if (link is not null)
            await mainWindow.ReceiveProjectLink(link);
    }

    private static string? ProjectLink(AppActivationArguments args) =>
        args.Kind == ExtendedActivationKind.Protocol &&
        args.Data is Windows.ApplicationModel.Activation.IProtocolActivatedEventArgs protocol
            ? protocol.Uri.AbsoluteUri : null;

    private static async Task<bool> HandleActivation(MainWindow window, AppActivationArguments args)
    {
        if (ProjectLink(args) is { } link)
        {
            await window.ReceiveProjectLink(link);
            return true;
        }
        if (args.Kind == ExtendedActivationKind.File &&
            args.Data is Windows.ApplicationModel.Activation.IFileActivatedEventArgs files)
        {
            foreach (var file in files.Files)
                await window.ReceiveModpack(file.Path);
            return true;
        }
        if (args.Kind == ExtendedActivationKind.Launch &&
            args.Data is Windows.ApplicationModel.Activation.ILaunchActivatedEventArgs launch)
        {
            foreach (var token in SplitCommandLineArguments(launch.Arguments))
            {
                if (MainWindow.IsModpackPath(token))
                {
                    await window.ReceiveModpack(token);
                    return true;
                }
                if (Uri.TryCreate(token, UriKind.Absolute, out var uri)
                    && uri.Scheme is "gradient-native" or "gradient" or "modrinth" or "https")
                {
                    await window.ReceiveProjectLink(uri.AbsoluteUri);
                    return true;
                }
            }
        }
        return false;
    }

    private static IEnumerable<string> SplitCommandLineArguments(string arguments)
    {
        if (string.IsNullOrWhiteSpace(arguments)) yield break;
        var current = new System.Text.StringBuilder();
        var inQuotes = false;
        foreach (var ch in arguments)
        {
            if (ch == '"')
            {
                inQuotes = !inQuotes;
            }
            else if (char.IsWhiteSpace(ch) && !inQuotes)
            {
                if (current.Length > 0)
                {
                    yield return current.ToString();
                    current.Clear();
                }
            }
            else
            {
                current.Append(ch);
            }
        }
        if (current.Length > 0)
            yield return current.ToString();
    }
}
