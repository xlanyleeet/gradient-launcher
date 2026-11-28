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

    private sealed record CrashDiagnosis(bool detected, string? kind, string summary, string details, string suggestion);
    private sealed record LogUploadResult(string url);

    private static readonly ArchivedLog liveLog = new("", "Live");
    private string? logProfileId;
    private ArchivedLog? displayedLog;
    private string? crashActionKind;

    private async void LogChanged(object sender, SelectionChangedEventArgs e)
    {
        if (ready && SelectedProfile is { } profile && Equals(Details.SelectedItem, LogTab))
            await Run(() => LoadLog(profile));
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
            LogPicker.ItemsSource = logs.Prepend(liveLog).ToArray();
            LogPicker.SelectedItem = logs.FirstOrDefault(log => log == previous) ?? liveLog;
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
            var hasContent = !string.IsNullOrWhiteSpace(output);
            GameLog.Text = hasContent ? output : Tr("Лог порожній.");
            AnalyzeCrashButton.IsEnabled = hasContent;
            UploadLogButton.IsEnabled = hasContent;
            UploadedLogLink.Visibility = Visibility.Collapsed;
            CrashDoctorPanel.Visibility = Visibility.Collapsed;
            displayedLog = source;
            if (hasContent && source.log_type == "CrashReport")
                await RunCrashDoctorAsync(profile, source);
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
        if (diagnosis.kind is "memory" or "java")
        {
            CrashDoctorActionButton.Content = diagnosis.kind == "memory"
                ? Tr("Відкрити налаштування RAM")
                : Tr("Відкрити інсталяції Java");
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
        if (crashActionKind == "memory")
            await OpenSettings();
        else if (crashActionKind == "java")
            ManageJava(sender, e);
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
