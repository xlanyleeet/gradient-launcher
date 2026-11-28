using System.Collections.Concurrent;
using System.Diagnostics;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;

using static Gradient.InterfaceText;

namespace Gradient;

internal sealed class CoreClient : IDisposable
{
    private readonly SemaphoreSlim startLock = new(1, 1);
    private readonly SemaphoreSlim writeLock = new(1, 1);
    private readonly ConcurrentDictionary<long, TaskCompletionSource<JsonElement>> pendingReplies = new();
    private readonly object stderrGate = new();
    private readonly Queue<string> stderrLines = new();
    private long nextRequestId;
    private Process? process;

    public event Action<JsonElement>? EventReceived;

    public async Task<T> Call<T>(object request)
    {
        var child = await EnsureStartedAsync();
        var id = Interlocked.Increment(ref nextRequestId);
        var node = JsonSerializer.SerializeToNode(request)?.AsObject()
            ?? throw new InvalidOperationException("Invalid core request payload.");
        var method = node["method"]?.GetValue<string>();
        node["id"] = id;

        var tcs = new TaskCompletionSource<JsonElement>(TaskCreationOptions.RunContinuationsAsynchronously);
        pendingReplies[id] = tcs;

        try
        {
            await writeLock.WaitAsync();
            try
            {
                await child.StandardInput.WriteLineAsync(node.ToJsonString());
            }
            finally
            {
                writeLock.Release();
            }
        }
        catch
        {
            pendingReplies.TryRemove(id, out _);
            ResetProcess();
            throw;
        }

        var timeout = IsLongOperation(method) ? TimeSpan.FromMinutes(10) : TimeSpan.FromSeconds(60);
        JsonElement reply;
        try
        {
            reply = await tcs.Task.WaitAsync(timeout);
        }
        catch (TimeoutException)
        {
            pendingReplies.TryRemove(id, out _);
            throw new TimeoutException(Tr("Час очікування відповіді ядра вичерпано."));
        }

        if (reply.TryGetProperty("error", out var error))
            throw new InvalidOperationException(error.GetString());
        return reply.GetProperty("ok").Deserialize<T>()!;
    }

    private static bool IsLongOperation(string? method) => method is
        "download_java_runtime" or "store_repair" or "export_debug" or
        "update_all_content" or "import" or "import_profile" or
        "update_modpack" or "export_profile" or "backup_world" or "discover";

    private async Task<Process> EnsureStartedAsync()
    {
        if (process is { HasExited: false } active)
            return active;

        await startLock.WaitAsync();
        try
        {
            if (process?.HasExited == true)
                ResetProcess();

            if (process is not null)
                return process;

#if DEBUG
            var executable = Environment.GetEnvironmentVariable("GRADIENT_CORE")
                ?? Path.Combine(AppContext.BaseDirectory, "gradient-core.exe");
#else
            var executable = Path.Combine(AppContext.BaseDirectory, "gradient-core.exe");
#endif
            var info = new ProcessStartInfo(executable)
            {
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardInput = true,
                RedirectStandardOutput = true,
                RedirectStandardError = true,
                StandardInputEncoding = new UTF8Encoding(false),
                StandardOutputEncoding = Encoding.UTF8,
                StandardErrorEncoding = Encoding.UTF8
            };
            if (!info.Environment.ContainsKey("THESEUS_DB_BACKUP_DIR"))
                info.Environment["THESEUS_DB_BACKUP_DIR"] = Path.Combine(
                    Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                    "Gradient", "Backups", "app-db");

            lock (stderrGate)
                stderrLines.Clear();

            var child = Process.Start(info) ?? throw new IOException(Tr("Не вдалося запустити ядро."));
            process = child;
            _ = Task.Run(() => DrainStderrAsync(child));

            try
            {
                var line = await child.StandardOutput.ReadLineAsync()
                    ?? throw new IOException(CoreExitedMessage());
                using var doc = JsonDocument.Parse(line);
                var protocol = doc.RootElement.GetProperty("protocol").GetInt32();
                if (protocol is not (1 or 2))
                    throw new IOException(Tr("Несумісна версія ядра."));
            }
            catch
            {
                ResetProcess();
                throw;
            }
            _ = Task.Run(() => ReadLoopAsync(child));
            return child;
        }
        finally
        {
            startLock.Release();
        }
    }

    private async Task DrainStderrAsync(Process child)
    {
        try
        {
            while (true)
            {
                var line = await child.StandardError.ReadLineAsync();
                if (line is null) break;
                if (string.IsNullOrWhiteSpace(line)) continue;
                lock (stderrGate)
                {
                    if (stderrLines.Count >= 20)
                        stderrLines.Dequeue();
                    stderrLines.Enqueue(line.Trim());
                }
            }
            PersistStderrLog();
        }
        catch { }
    }

    private void PersistStderrLog()
    {
        string content;
        lock (stderrGate)
        {
            if (stderrLines.Count == 0) return;
            content = string.Join(Environment.NewLine, stderrLines);
        }
        try
        {
            var directory = Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                "GradientNative");
            Directory.CreateDirectory(directory);
            File.WriteAllText(Path.Combine(directory, "core-stderr.log"), content);
        }
        catch (IOException) { }
        catch (UnauthorizedAccessException) { }
    }

    private string CoreExitedMessage()
    {
        string? detail = null;
        lock (stderrGate)
        {
            if (stderrLines.Count > 0)
                detail = string.Join(" ", stderrLines.TakeLast(3));
        }
        return string.IsNullOrWhiteSpace(detail)
            ? Tr("Ядро завершило роботу. Перевірте каталог даних.")
            : detail;
    }

    private async Task ReadLoopAsync(Process child)
    {
        try
        {
            while (true)
            {
                var line = await child.StandardOutput.ReadLineAsync();
                if (line is null) break;
                JsonElement element;
                using (var document = JsonDocument.Parse(line))
                    element = document.RootElement.Clone();

                if (element.TryGetProperty("event", out _))
                {
                    try { EventReceived?.Invoke(element); }
                    catch { }
                }
                else if (element.TryGetProperty("id", out var idElement) && idElement.TryGetInt64(out var id))
                {
                    if (pendingReplies.TryRemove(id, out var target))
                        target.TrySetResult(element);
                }
                else if (pendingReplies.Keys.FirstOrDefault() is var fallbackId &&
                         pendingReplies.TryRemove(fallbackId, out var fallbackTarget))
                {
                    fallbackTarget.TrySetResult(element);
                }
            }
        }
        catch (Exception error)
        {
            FailAllPendingReplies(error);
            return;
        }
        FailAllPendingReplies(new IOException(CoreExitedMessage()));
    }

    private void FailAllPendingReplies(Exception error)
    {
        foreach (var key in pendingReplies.Keys)
        {
            if (pendingReplies.TryRemove(key, out var target))
                target.TrySetException(error);
        }
    }

    public async Task StopForUpdateAsync()
    {
        await Call<JsonElement>(new { method = "prepare_launcher_update" });
        await startLock.WaitAsync();
        try
        {
            if (process is { HasExited: false } child)
            {
                try
                {
                    child.StandardInput.Close();
                    using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(15));
                    await child.WaitForExitAsync(timeout.Token);
                }
                finally { ResetProcess(); }
            }
        }
        finally { startLock.Release(); }
    }

    private void ResetProcess()
    {
        FailAllPendingReplies(new IOException(CoreExitedMessage()));
        try { process?.StandardInput.Dispose(); } catch { }
        process?.Dispose();
        process = null;
    }

    public void Dispose() => ResetProcess();
}
