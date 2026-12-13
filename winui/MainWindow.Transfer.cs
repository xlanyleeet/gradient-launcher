using System.Text.Json;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.Storage.Pickers;
using WinRT.Interop;

using static Gradient.InterfaceText;

namespace Gradient;

public sealed partial class MainWindow
{
    public sealed record ExportCandidate(string path, bool disabled, bool defaultSelected);

    private async void ExportProfile(object sender, RoutedEventArgs e)
    {
        try
        {
            if (SelectedProfile is not { running: false } profile) return;
            ExportCandidate[]? candidates = null;
            await Run(async () =>
            {
                candidates = await core.Call<ExportCandidate[]>(new { method = "export_candidates", id = profile.id });
            }, waitForCore: true);
            if (candidates is null) return;

            var rows = new StackPanel { Spacing = 6 };
            foreach (var candidate in candidates)
                rows.Children.Add(new CheckBox { Content = candidate.path, Tag = candidate.path,
                    IsEnabled = !candidate.disabled, IsChecked = !candidate.disabled && candidate.defaultSelected });
            var dialog = Editor(Tr("Виберіть вміст модпаку"), new ScrollViewer { Content = rows, MaxHeight = 380 }, Tr("Продовжити"));
            if (await ShowDialogAsync(dialog) != ContentDialogResult.Primary) return;
            var included = rows.Children.OfType<CheckBox>().Where(item => item.IsChecked == true)
                .Select(item => (string)item.Tag).ToArray();

            var picker = new FileSavePicker { SuggestedFileName = "modpack" };
            picker.FileTypeChoices.Add(Tr("Модпак Modrinth"), new[] { ".mrpack" });
            InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(this));
            var file = await picker.PickSaveFileAsync();
            if (file is null) return;
            await Run(async () =>
            {
                await core.Call<JsonElement>(new { method = "export_profile", id = profile.id, path = file.Path, included });
                Status.Text = Tr("Модпак експортовано.");
                ShowAppToast(Tr("Модпак експортовано."));
            }, waitForCore: true);
        }
        catch (Exception error)
        {
            Program.WriteCrashLog("ExportProfile", error);
            ShowAppToast(error.Message, InfoBarSeverity.Error);
        }
    }

    private async void ImportLauncher(object sender, RoutedEventArgs e)
    {
        try
        {
            ShowLibrary();
            var launchers = new[] { "PrismLauncher", "MultiMC", "ATLauncher", "GDLauncher", "Curseforge" };
            var select = new ComboBox { Header = Tr("Лаунчер"), ItemsSource = launchers, SelectedIndex = 0 };
            if (await ShowDialogAsync(Editor(Tr("Імпорт з іншого лаунчера"), select, Tr("Вибрати папку"))) != ContentDialogResult.Primary)
                return;
            var launcher = (string)select.SelectedItem;
            var picker = new FolderPicker();
            picker.FileTypeFilter.Add("*");
            InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(this));
            var source = await picker.PickSingleFolderAsync();
            if (source is null) return;

            string[]? folders = null;
            await Run(async () =>
            {
                folders = await core.Call<string[]>(new { method = "import_sources", launcher, @base = source.Path });
            }, waitForCore: true);
            if (folders is null) return;
            if (folders.Length == 0)
            {
                ShowAppToast(Tr("У цій папці немає профілів для імпорту."), InfoBarSeverity.Informational);
                return;
            }
            var profile = new ComboBox { Header = Tr("Профіль"), ItemsSource = folders, SelectedIndex = 0 };
            if (await ShowDialogAsync(Editor(Tr("Виберіть профіль"), profile, Tr("Імпортувати"))) != ContentDialogResult.Primary)
                return;
            var folder = (string)profile.SelectedItem;
            await Run(() => ApplyProfileChange(
                new { method = "import_profile", launcher, @base = source.Path, folder },
                Tr("Імпорт додано до черги.")), waitForCore: true);
        }
        catch (Exception error)
        {
            Program.WriteCrashLog("ImportLauncher", error);
            ShowAppToast(error.Message, InfoBarSeverity.Error);
        }
    }
}
