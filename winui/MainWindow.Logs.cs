using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

using static Gradient.InterfaceText;

namespace Gradient;

public sealed partial class MainWindow
{
    public sealed record ArchivedLog(string filename, string log_type)
    {
        public string Label => log_type switch
        {
            "Live" => Tr("Живий лог"),
            "CrashReport" => Tr("{0} · Звіт про збій", filename),
            _ => filename
        };
    }

    private sealed record CrashDiagnosis(bool detected, string? kind, string summary, string details, string suggestion, string? mod_hint = null);
    private sealed record LogUploadResult(string url);

    private static readonly ArchivedLog liveLog = new("", "Live");
    private string? logProfileId;
    private bool fillingLogPicker;
    private ArchivedLog? displayedLog;
    private string? crashActionKind;
    private string? crashModHint;
    private string rawLog = "";
    private CancellationTokenSource? logSearchDebounceCts;

    private async void LogChanged(object sender, SelectionChangedEventArgs e)
    {
        if (ready && !fillingLogPicker && SelectedProfile is { } profile && Equals(Details.SelectedItem, LogTab))
            await Run(() => LoadLog(profile), waitForCore: true);
    }

    private async Task LoadLog(Profile profile)
    {
        var key = $"{profile.id}/{profile.running}";
        if (logProfileId != key)
        {
            var previous = logProfileId?.StartsWith(profile.id + "/", StringComparison.Ordinal) == true
                ? LogPicker.SelectedItem as ArchivedLog : null;
            var logs = await core.Call<ArchivedLog[]>(new { method = "log_history", id = profile.id });
            if (SelectedProfile?.id != profile.id || !Equals(Details.SelectedItem, LogTab)) return;
            fillingLogPicker = true;
            try
            {
                LogPicker.ItemsSource = logs.Prepend(liveLog).ToArray();
                LogPicker.SelectedItem = logs.FirstOrDefault(log => log == previous) ?? liveLog;
            }
            finally { fillingLogPicker = false; }
            LogPicker.IsEnabled = true;
            logProfileId = key;
            displayedLog = null;
        }

        var source = LogPicker.SelectedItem as ArchivedLog ?? liveLog;
        if (source != liveLog && source == displayedLog) return;
        var output = source == liveLog
            ? await core.Call<string>(new { method = "log", id = profile.id })
            : await core.Call<string>(new { method = "read_log", id = profile.id, kind = source.log_type, filename = source.filename });
        if (SelectedProfile?.id == profile.id && Equals(LogPicker.SelectedItem, source))
        {
            rawLog = (output ?? "").Replace("\r\n", "\n");
            var hasContent = !string.IsNullOrWhiteSpace(rawLog);
            RenderFilteredLog(autoScroll: source == liveLog, newSource: displayedLog != source);
            AnalyzeCrashButton.IsEnabled = hasContent;
            UploadLogButton.IsEnabled = hasContent;
            ClearLogsButton.IsEnabled = !profile.running;
            UploadedLogLink.Visibility = Visibility.Collapsed;
            CrashDoctorPanel.Visibility = Visibility.Collapsed;
            displayedLog = source;
            if (hasContent && source.log_type == "CrashReport")
                await RunCrashDoctorAsync(profile, source);
        }
    }

    private async void LogSearchChanged(object sender, TextChangedEventArgs e)
    {
        if (!ready) return;
        logSearchDebounceCts?.Cancel();
        logSearchDebounceCts?.Dispose();
        var cts = logSearchDebounceCts = new CancellationTokenSource();
        try
        {
            await Task.Delay(150, cts.Token);
            if (!closed && !cts.Token.IsCancellationRequested)
                RenderFilteredLog(autoScroll: false);
        }
        catch (OperationCanceledException) { }
    }

    private void LogLevelChanged(object sender, SelectionChangedEventArgs e)
    {
        if (ready) RenderFilteredLog(autoScroll: false);
    }

    // Підсвічуємо попередження й помилки; рядки без рівня (стек винятку) належать до попереднього.
    private void HighlightLog()
    {
        if (GameLog is null) return;
        GameLog.TextHighlighters.Clear();
        if (string.IsNullOrWhiteSpace(rawLog)) return;
        var dark = Layout.ActualTheme == ElementTheme.Dark;
        Microsoft.UI.Xaml.Documents.TextHighlighter Marker(byte r, byte g, byte b) => new()
        {
            Foreground = new Microsoft.UI.Xaml.Media.SolidColorBrush(Windows.UI.Color.FromArgb(255, r, g, b)),
            Background = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.Transparent),
        };
        var errors = dark ? Marker(255, 153, 164) : Marker(196, 43, 28);
        var warnings = dark ? Marker(252, 225, 0) : Marker(157, 93, 0);
        Microsoft.UI.Xaml.Documents.TextHighlighter? current = null;
        var text = GameLog.Text;
        for (var start = 0; start < text.Length;)
        {
            var end = text.IndexOf('\n', start);
            if (end < 0) end = text.Length;
            var line = text.AsSpan(start, end - start);
            if (line.Contains("/ERROR", StringComparison.OrdinalIgnoreCase) || line.Contains("/FATAL", StringComparison.OrdinalIgnoreCase) ||
                line.Contains("[ERROR", StringComparison.OrdinalIgnoreCase))
                current = errors;
            else if (line.Contains("/WARN", StringComparison.OrdinalIgnoreCase) || line.Contains("[WARN", StringComparison.OrdinalIgnoreCase))
                current = warnings;
            else if (line.StartsWith("["))
                current = null;
            if (current is not null && end > start)
                current.Ranges.Add(new Microsoft.UI.Xaml.Documents.TextRange { StartIndex = start, Length = end - start });
            start = end + 1;
        }
        if (errors.Ranges.Count > 0) GameLog.TextHighlighters.Add(errors);
        if (warnings.Ranges.Count > 0) GameLog.TextHighlighters.Add(warnings);
    }

    private void RenderFilteredLog(bool autoScroll = false, bool newSource = false)
    {
        if (GameLog is null || LogSearchBox is null || LogLevelPicker is null) return;
        // Хто відгорнув лог угору, той його читає: повертаємо в кінець лише тих, хто вже там.
        var follow = newSource || LogScroll.VerticalOffset >= LogScroll.ScrollableHeight - 24;
        if (string.IsNullOrWhiteSpace(rawLog))
        {
            GameLog.Text = Tr("Лог порожній.");
            HighlightLog();
            return;
        }
        var query = LogSearchBox.Text?.Trim() ?? "";
        var level = (LogLevelPicker.SelectedItem as ComboBoxItem)?.Tag as string ?? "all";
        if (string.IsNullOrEmpty(query) && level == "all")
        {
            GameLog.Text = rawLog;
        }
        else
        {
            var lines = rawLog.Split('\n').Where(line =>
            {
                if (!string.IsNullOrEmpty(query) && !line.Contains(query, StringComparison.OrdinalIgnoreCase))
                    return false;
                return level switch
                {
                    "info" => line.Contains("/INFO", StringComparison.OrdinalIgnoreCase) || line.Contains("[INFO]", StringComparison.OrdinalIgnoreCase),
                    "warn" => line.Contains("/WARN", StringComparison.OrdinalIgnoreCase) || line.Contains("[WARN", StringComparison.OrdinalIgnoreCase),
                    "error" => line.Contains("/ERROR", StringComparison.OrdinalIgnoreCase)
                        || line.Contains("/FATAL", StringComparison.OrdinalIgnoreCase)
                        || line.Contains("Exception", StringComparison.OrdinalIgnoreCase),
                    _ => true,
                };
            });
            var filtered = string.Join("\n", lines);
            GameLog.Text = string.IsNullOrWhiteSpace(filtered) ? Tr("Нічого не знайдено.") : filtered;
        }
        HighlightLog();
        if (autoScroll && follow && LogAutoScrollToggle.IsChecked == true && Equals(Details.SelectedItem, LogTab))
        {
            LogScroll.UpdateLayout();
            LogScroll.ChangeView(null, LogScroll.ScrollableHeight, null, true);
        }
    }

    private async void ClearLogsClick(object sender, RoutedEventArgs e)
    {
        try
        {
            if (SelectedProfile is not { running: false } profile) return;
            await ApplyProfileChange(new { method = "clear_logs", id = profile.id }, Tr("Логи очищено."));
            rawLog = "";
            logProfileId = null;
            displayedLog = null;
            CrashDoctorPanel.Visibility = Visibility.Collapsed;
            RenderFilteredLog(autoScroll: false);
        }
        catch (Exception ex)
        {
            Program.WriteCrashLog("ClearLogsClick", ex);
            ShowAppToast(ex.Message, InfoBarSeverity.Error);
        }
    }

    private async void AnalyzeCrashClick(object sender, RoutedEventArgs e)
    {
        if (SelectedProfile is not { } profile) return;
        var source = LogPicker.SelectedItem as ArchivedLog ?? liveLog;
        await Run(() => RunCrashDoctorAsync(profile, source), waitForCore: true);
    }

    private async Task RunCrashDoctorAsync(Profile profile, ArchivedLog source)
    {
        var diagnosis = await core.Call<CrashDiagnosis>(new
        {
            method = "analyze_crash",
            id = profile.id,
            kind = source == liveLog ? null : source.log_type,
            filename = source == liveLog ? null : source.filename
        });
        if (SelectedProfile?.id != profile.id) return;
        CrashDoctorTitle.Text = diagnosis.summary;
        CrashDoctorDetails.Text = diagnosis.details;
        CrashDoctorDetails.Visibility = string.IsNullOrWhiteSpace(diagnosis.details) ? Visibility.Collapsed : Visibility.Visible;
        CrashDoctorSuggestion.Text = diagnosis.suggestion;
        CrashDoctorSuggestion.Visibility = string.IsNullOrWhiteSpace(diagnosis.suggestion) ? Visibility.Collapsed : Visibility.Visible;
        crashActionKind = diagnosis.kind;
        crashModHint = diagnosis.mod_hint;
        if (diagnosis.kind is "memory" or "java")
        {
            CrashDoctorActionButton.Content = diagnosis.kind == "memory"
                ? Tr("Відкрити налаштування RAM")
                : Tr("Відкрити інсталяції Java");
            CrashDoctorActionButton.Visibility = Visibility.Visible;
        }
        else if (diagnosis.kind is "mod" or "dependency")
        {
            CrashDoctorActionButton.Content = Tr("Відкрити контент");
            CrashDoctorActionButton.Visibility = Visibility.Visible;
        }
        else
        {
            CrashDoctorActionButton.Visibility = Visibility.Collapsed;
        }
        CrashDoctorPanel.Visibility = Visibility.Visible;
    }

    private async void CrashDoctorActionClick(object sender, RoutedEventArgs e)
    {
        try
        {
            if (crashActionKind == "memory")
                await OpenSettings();
            else if (crashActionKind == "java")
                ManageJava(sender, e);
            else if (crashActionKind is "mod" or "dependency")
            {
                if (!string.IsNullOrWhiteSpace(crashModHint))
                    ContentSearch.Text = crashModHint;
                Details.SelectedItem = ContentTab;
            }
        }
        catch (Exception ex)
        {
            Program.WriteCrashLog("CrashDoctorActionClick", ex);
            ShowAppToast(ex.Message, InfoBarSeverity.Error);
        }
    }

    private async void UploadLogClick(object sender, RoutedEventArgs e)
    {
        if (SelectedProfile is not { } profile) return;
        var source = LogPicker.SelectedItem as ArchivedLog ?? liveLog;
        await Run(async () =>
        {
            UploadLogButton.IsEnabled = false;
            try
            {
                var result = await core.Call<LogUploadResult>(new
                {
                    method = "upload_log",
                    id = profile.id,
                    kind = source == liveLog ? null : source.log_type,
                    filename = source == liveLog ? null : source.filename
                });
                if (!Uri.TryCreate(result.url, UriKind.Absolute, out var uri) || uri.Scheme != Uri.UriSchemeHttps || uri.Host != "mclo.gs")
                    throw new InvalidOperationException(Tr("Сервер mclo.gs повернув некоректне посилання."));
                UploadedLogLink.Content = uri.AbsoluteUri;
                UploadedLogLink.NavigateUri = uri;
                UploadedLogLink.Visibility = Visibility.Visible;
                var data = new Windows.ApplicationModel.DataTransfer.DataPackage();
                data.SetText(result.url);
                Windows.ApplicationModel.DataTransfer.Clipboard.SetContent(data);
                Status.Text = Tr("Посилання на лог скопійовано: {0}", result.url);
            }
            finally { UploadLogButton.IsEnabled = true; }
        }, waitForCore: true);
    }
}
