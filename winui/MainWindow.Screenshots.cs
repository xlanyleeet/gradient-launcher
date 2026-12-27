using System.Text.Json;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Storage.Pickers;
using WinRT.Interop;

using static Gradient.InterfaceText;

namespace Gradient;

public sealed partial class MainWindow
{
    public sealed record Screenshot(string filename, string path);

    private string? screenshotProfile;
    private Screenshot[] loadedScreenshots = [];

    private void ClearScreenshots(string message)
    {
        ScreenshotGrid.Children.Clear();
        loadedScreenshots = [];
        ExportShotsButton.Visibility = Visibility.Collapsed;
        ScreenshotEmpty.Visibility = Visibility.Collapsed;
        ScreenshotEmpty.Content = null;
        ScreenshotStatus.Text = message;
        ScreenshotStatus.Visibility = Visibility.Visible;
        screenshotProfile = null;
    }

    private async Task LoadScreenshots(Profile profile)
    {
        var key = $"{profile.id}/{profile.running}";
        if (screenshotProfile == key) return;

        ClearScreenshots(Tr("Завантажуємо скриншоти…"));
        try
        {
            var rows = await core.Call<Screenshot[]>(new { method = "screenshots", id = profile.id });
            if (SelectedProfile?.id != profile.id || !Equals(Details.SelectedItem, ScreenshotsTab)) return;
            loadedScreenshots = rows;
            ScreenshotStatus.Text = "";
            ScreenshotStatus.Visibility = Visibility.Collapsed;
            ExportShotsButton.Visibility = rows.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
            if (rows.Length == 0)
            {
                ScreenshotEmpty.Content = BuildProfileEmptyState(profile, "\uE722", Tr("Скриншотів ще немає."),
                    Tr("Натисніть F2 у грі, щоб зробити знімок. Він з’явиться тут."));
                ScreenshotEmpty.Visibility = Visibility.Visible;
            }

            var paths = rows.Select(s => s.path).ToArray();
            for (var index = 0; index < rows.Length; index++)
            {
                var position = index;
                var shot = rows[position];
                if (!File.Exists(shot.path)) continue;
                var thumb = new Image
                {
                    Source = new BitmapImage(new Uri(shot.path)) { DecodePixelWidth = 480 },
                    Stretch = Stretch.UniformToFill
                };
                var cardButton = new Button
                {
                    Content = thumb,
                    Padding = new Thickness(0),
                    HorizontalAlignment = HorizontalAlignment.Stretch,
                    VerticalAlignment = VerticalAlignment.Stretch,
                    CornerRadius = new CornerRadius(10),
                    Margin = new Thickness(4)
                };
                ToolTipService.SetToolTip(cardButton, shot.filename);
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(cardButton, shot.filename);
                cardButton.Click += async (_, _) =>
                {
                    try { await ViewProjectScreenshots(paths, position, localFiles: true); }
                    catch (Exception error)
                    {
                        Program.WriteCrashLog("ViewProfileScreenshot", error);
                        ShowAppToast(error.Message, InfoBarSeverity.Error);
                    }
                };
                ScreenshotGrid.Children.Add(cardButton);
            }
            screenshotProfile = key;
        }
        catch
        {
            ScreenshotStatus.Text = Tr("Не вдалося завантажити скриншоти.");
            ScreenshotStatus.Visibility = Visibility.Visible;
            throw;
        }
    }

    private async void ExportScreenshots(object sender, RoutedEventArgs e) => await RunAction("export_screenshots", async () =>
    {
        if (SelectedProfile is not { } profile) return;
        var picker = new FileSavePicker { SuggestedFileName = "screenshots" };
        picker.FileTypeChoices.Add("ZIP", new[] { ".zip" });
        InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(this));
        var file = await picker.PickSaveFileAsync();
        if (file is null) return;
        await core.Call<JsonElement>(new { method = "export_screenshots", id = profile.id, path = file.Path });
        ScreenshotStatus.Text = Tr("Архів збережено.");
        ScreenshotStatus.Visibility = Visibility.Visible;
    });
}
