using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Velopack;

namespace Gradient;

internal static class Program
{
    [STAThread]
    private static void Main()
    {
        VelopackApp.Build().SetAutoApplyOnStartup(false).Run();
        WinRT.ComWrappersSupport.InitializeComWrappers();
        AppDomain.CurrentDomain.UnhandledException += (_, e) =>
            WriteCrashLog("AppDomain.UnhandledException", e.ExceptionObject as Exception, e.ExceptionObject?.ToString());
        TaskScheduler.UnobservedTaskException += (_, e) =>
        {
            WriteCrashLog("TaskScheduler.UnobservedTaskException", e.Exception);
            e.SetObserved();
        };
        Application.Start(initialization =>
        {
            SynchronizationContext.SetSynchronizationContext(
                new DispatcherQueueSynchronizationContext(DispatcherQueue.GetForCurrentThread()));
            try
            {
                _ = new App();
            }
            catch (Exception error)
            {
                WriteStartupError(error);
                throw;
            }
        });
    }

    private static readonly object CrashLogGate = new();

    internal static void WriteStartupError(Exception error) => WriteCrashLog("Startup", error);

    internal static void WriteCrashLog(string source, Exception? error, string? detail = null)
    {
        try
        {
            var directory = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "GradientNative");
            var logPath = Path.Combine(directory, "winui-error.log");
            var lines = new List<string> { $"[{DateTimeOffset.Now:O}] [{source}]" };
            if (!string.IsNullOrWhiteSpace(detail))
                lines.Add(detail.Trim());
            if (error is not null)
            {
                lines.Add($"HResult: 0x{error.HResult:X8}");
                lines.Add(error.ToString());
            }
            lines.Add(string.Empty);
            lock (CrashLogGate)
            {
                Directory.CreateDirectory(directory);
                if (File.Exists(logPath) && new FileInfo(logPath).Length > 512 * 1024)
                    File.Move(logPath, logPath + ".old", overwrite: true);
                File.AppendAllLines(logPath, lines);
            }
        }
        catch (IOException) { }
        catch (UnauthorizedAccessException) { }
    }
}
