using System.Text.Json;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.Storage.Pickers;
using WinRT.Interop;
using Velopack;
using Velopack.Sources;

using static Gradient.InterfaceText;

namespace Gradient;

public sealed partial class MainWindow
{
    private sealed record LaunchSettings(uint memory_mib, bool fullscreen, ushort width, ushort height, string[] arguments, bool? discord_rpc = null, ulong? system_memory_mib = null, uint? recommended_memory_mib = null);
    private bool? discordPresence;
    private uint? recommendedMemoryMib;
    private sealed record ProfileLaunchSettings(
        string? memory,
        string? java,
        string? arguments = null,
        string? width = null,
        string? height = null,
        string? fullscreen = null,
        string? game_version = null,
        string? loader = null,
        string? loader_version = null);
    private sealed record JavaRuntime(uint parsed_version, string version, string path);
    private sealed record UpdateInfo(string installed, AvailableUpdate? available);
    private sealed record AvailableUpdate(string version, string download_url);
    private UpdateManager? pendingUpdateManager;
    private Velopack.UpdateInfo? pendingVelopackUpdate;

    private static string PromptedUpdateFilePath => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
        "Gradient",
        "prompted-update.txt");

    private async Task CheckUpdateOnStartupAsync()
    {
        try
        {
            var manager = new UpdateManager(new GithubSource("https://github.com/xlanyleeet/gradient-launcher", null, false));
            if (!manager.IsInstalled || closed) return;
            var update = await manager.CheckForUpdatesAsync();
            if (update is null || closed) return;
            pendingUpdateManager = manager;
            pendingVelopackUpdate = update;

            var version = update.TargetFullRelease.Version.ToString();
            UpdateNavigation.Content = Tr("Оновити до {0}", version);
            ToolTipService.SetToolTip(UpdateNavigation, Tr("Оновити до {0}", version));
            UpdateNavigation.Visibility = Visibility.Visible;

            var lastPrompted = File.Exists(PromptedUpdateFilePath)
                ? (await File.ReadAllTextAsync(PromptedUpdateFilePath)).Trim()
                : "";
            if (!string.Equals(lastPrompted, version, StringComparison.OrdinalIgnoreCase))
            {
                Directory.CreateDirectory(Path.GetDirectoryName(PromptedUpdateFilePath)!);
                await File.WriteAllTextAsync(PromptedUpdateFilePath, version);
                await PromptAndInstallPendingUpdateAsync();
            }
        }
        catch { }
    }

    private async Task PromptAndInstallPendingUpdateAsync()
    {
        if (pendingUpdateManager is not { } manager || pendingVelopackUpdate is not { } update || closed) return;
        var version = update.TargetFullRelease.Version;
        var dialog = Editor(
            Tr("Доступно оновлення Gradient"),
            Tr("Доступна версія {0}. Оновити лаунчер зараз?", version),
            Tr("Оновити"));
        dialog.CloseButtonText = Tr("Пізніше");
        if (await dialog.ShowAsync() != ContentDialogResult.Primary) return;

        UpdateNavigation.IsEnabled = false;
        await Run(async () =>
        {
            try
            {
                Status.Text = Tr("Завантажуємо {0}…", version);
                await core.Call<JsonElement>(new { method = "prepare_launcher_update" });
                await manager.DownloadUpdatesAsync(update);
                await core.StopForUpdateAsync();
                manager.ApplyUpdatesAndRestart(update.TargetFullRelease);
            }
            catch (Exception error)
            {
                Status.Text = error.Message;
                UpdateNavigation.IsEnabled = true;
            }
        }, waitForCore: true);
    }

    private async void CheckUpdate(object sender, RoutedEventArgs e)
    {
        CheckUpdateButton.IsEnabled = false;
        UpdateDownload.Visibility = Visibility.Collapsed;
        SetSettingsStatus(UpdateStatus, Tr("Перевіряємо оновлення…"));
        try
        {
            await Run(async () =>
            {
                try
                {
                    var manager = new UpdateManager(new GithubSource("https://github.com/xlanyleeet/gradient-launcher", null, false));
                    if (manager.IsInstalled)
                    {
                        await CheckInstalledUpdate(manager);
                        return;
                    }
                    var info = await core.Call<UpdateInfo>(new { method = "check_update" });
                    if (info.available is { } release)
                    {
                        SetSettingsStatus(UpdateStatus, Tr("Встановлено {0}. Доступна версія {1}.", info.installed, release.version));
                        UpdateDownload.Content = Tr("Завантажити {0}", release.version);
                        UpdateDownload.NavigateUri = new Uri(release.download_url);
                        UpdateDownload.Visibility = Visibility.Visible;
                    }
                    else
                    {
                        SetSettingsStatus(UpdateStatus, Tr("Встановлено {0}. Новішого релізу для цієї платформи немає.", info.installed));
                    }
                }
                catch (Exception error) { SetSettingsStatus(UpdateStatus, error.Message); }
            }, waitForCore: true);
        }
        finally { CheckUpdateButton.IsEnabled = true; }
    }

    private async Task CheckInstalledUpdate(UpdateManager manager)
    {
        var update = await manager.CheckForUpdatesAsync();
        if (update is null)
        {
            SetSettingsStatus(UpdateStatus, Tr("Встановлено {0}. Новішого релізу немає.", manager.CurrentVersion));
            return;
        }
        var version = update.TargetFullRelease.Version;
        SetSettingsStatus(UpdateStatus, Tr("Доступна версія {0}.", version));
        var dialog = Editor(Tr("Оновлення Gradient"), Tr("Завантажити версію {0} й перезапустити лаунчер?", version), Tr("Оновити й перезапустити"));
        if (await dialog.ShowAsync() != ContentDialogResult.Primary) return;
        await core.Call<JsonElement>(new { method = "prepare_launcher_update" });
        SetSettingsStatus(UpdateStatus, Tr("Завантажуємо {0}…", version));
        await manager.DownloadUpdatesAsync(update);
        await core.StopForUpdateAsync();
        manager.ApplyUpdatesAndRestart(update.TargetFullRelease);
    }

    private void RegisterProjectLinks(object sender, RoutedEventArgs e)
    {
        try
        {
            RegisterGradientScheme();
            Microsoft.Windows.AppLifecycle.ActivationRegistrationManager.RegisterForFileTypeActivation(
                new[] { ".mrpack" }, "", "Gradient Launcher", Array.Empty<string>(), "");
            SetSettingsStatus(IntegrationStatus, Tr("Gradient зареєстровано для посилань gradient-native:// та файлів .mrpack."));
        }
        catch (Exception error) { SetSettingsStatus(IntegrationStatus, error.Message); }
    }

    private static void RegisterGradientScheme() =>
        Microsoft.Windows.AppLifecycle.ActivationRegistrationManager.RegisterForProtocolActivation(
            "gradient-native", "", "Gradient Launcher", "");

    private async void ManageJava(object sender, RoutedEventArgs e) => await Run(async () =>
    {
        try
        {
            var runtimes = await core.Call<JavaRuntime[]>(new { method = "java_runtimes" });
            var versions = new ComboBox { Header = Tr("Версія Java"), ItemsSource = new[] { "8", "17", "21", "25" }, SelectedIndex = 2 };
            var current = new TextBlock { TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true };
            void ShowRuntime()
            {
                var path = runtimes.FirstOrDefault(runtime => runtime.parsed_version.ToString() == (string)versions.SelectedItem);
                current.Text = path is null ? Tr("Для цієї версії шлях ще не збережено.") : $"{path.version} · {path.path}";
            }
            versions.SelectionChanged += (_, _) => ShowRuntime();
            ShowRuntime();
            var content = new StackPanel { Spacing = 12 };
            content.Children.Add(versions);
            content.Children.Add(current);
            var detect = new Button { Content = Tr("Знайти встановлені") };
            var detectStatus = new TextBlock { TextWrapping = TextWrapping.Wrap, Visibility = Visibility.Collapsed };
            content.Children.Add(detect);
            content.Children.Add(detectStatus);
            var dialog = Editor(Tr("Інсталяції Java"), content, Tr("Вибрати файл"));
            dialog.SecondaryButtonText = Tr("Завантажити");
            detect.Click += async (_, _) =>
            {
                detect.IsEnabled = false;
                try
                {
                    var majorSelected = (string)versions.SelectedItem;
                    var found = await core.Call<JavaRuntime[]>(new { method = "detect_java", major = majorSelected });
                    if (found.FirstOrDefault() is not { } first)
                    {
                        detectStatus.Text = Tr("Java {0} на комп’ютері не знайдено.", majorSelected);
                        detectStatus.Visibility = Visibility.Visible;
                        return;
                    }
                    await core.Call<JsonElement>(new { method = "set_java_runtime", major = majorSelected, path = first.path });
                    runtimes = await core.Call<JavaRuntime[]>(new { method = "java_runtimes" });
                    ShowRuntime();
                    detectStatus.Text = Tr("Знайдено і збережено: {0}", first.path);
                    detectStatus.Visibility = Visibility.Visible;
                }
                catch (Exception error)
                {
                    detectStatus.Text = error.Message;
                    detectStatus.Visibility = Visibility.Visible;
                }
                finally { detect.IsEnabled = true; }
            };
            var result = await dialog.ShowAsync();
            var major = (string)versions.SelectedItem;
            if (result == ContentDialogResult.Primary)
            {
                var picker = new FileOpenPicker();
                picker.FileTypeFilter.Add(".exe");
                InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(this));
                var file = await picker.PickSingleFileAsync();
                if (file is null) return;
                await core.Call<JsonElement>(new { method = "set_java_runtime", major, path = file.Path });
            }
            else if (result == ContentDialogResult.Secondary)
            {
                SetSettingsStatus(JavaStatus, Tr("Завантажуємо Java {0}…", major));
                await core.Call<JsonElement>(new { method = "download_java_runtime", major });
            }
            else return;
            SetSettingsStatus(JavaStatus, Tr("Java {0} збережено.", major));
        }
        catch (Exception error) { SetSettingsStatus(JavaStatus, error.Message); }
    }, waitForCore: true);

    private async void EditProfileLaunchSettings(object sender, RoutedEventArgs e) => await Run(async () =>
    {
        if (SelectedProfile is not { running: false } profile) return;
        var values = await core.Call<ProfileLaunchSettings>(new { method = "profile_launch_settings", id = profile.id });
        var gameVersions = await core.Call<string[]>(new { method = "game_versions", include_snapshots = false });
        var versionItems = gameVersions.ToList();
        if (!string.IsNullOrEmpty(values.game_version) && !versionItems.Contains(values.game_version))
            versionItems.Insert(0, values.game_version);
        var gamePicker = new ComboBox { Header = "Minecraft", ItemsSource = versionItems, SelectedItem = values.game_version ?? versionItems.FirstOrDefault(), MinWidth = 220 };
        var loaders = new[] { "vanilla", "fabric", "forge", "neoforge", "quilt" };
        var loaderPicker = new ComboBox { Header = Tr("Завантажувач"), ItemsSource = loaders, SelectedItem = values.loader ?? "vanilla", MinWidth = 220 };
        var loaderVersionPicker = new ComboBox { Header = Tr("Версія завантажувача"), MinWidth = 220 };
        async Task RefreshLoaderVersions(string? preferred)
        {
            var selectedLoader = loaderPicker.SelectedItem as string ?? "vanilla";
            var selectedGame = gamePicker.SelectedItem as string ?? "";
            if (selectedLoader == "vanilla" || string.IsNullOrEmpty(selectedGame))
            {
                loaderVersionPicker.ItemsSource = new[] { Tr("Автоматично") };
                loaderVersionPicker.SelectedIndex = 0;
                loaderVersionPicker.IsEnabled = false;
                return;
            }
            loaderVersionPicker.IsEnabled = true;
            var list = await core.Call<string[]>(new { method = "loader_versions", loader = selectedLoader, game_version = selectedGame });
            var items = new List<string> { Tr("Автоматично") };
            items.AddRange(list);
            loaderVersionPicker.ItemsSource = items;
            loaderVersionPicker.SelectedItem = !string.IsNullOrEmpty(preferred) && items.Contains(preferred) ? preferred : items[0];
        }
        await RefreshLoaderVersions(values.loader_version);
        gamePicker.SelectionChanged += async (_, _) => { try { await RefreshLoaderVersions(null); } catch { } };
        loaderPicker.SelectionChanged += async (_, _) => { try { await RefreshLoaderVersions(null); } catch { } };

        var memory = new TextBox { Header = Tr("Пам’ять (МіБ)"), Text = values.memory ?? "", PlaceholderText = Tr("З налаштувань лаунчера") };
        var java = new TextBox { Header = Tr("Шлях до Java"), Text = values.java ?? "", PlaceholderText = Tr("Автоматично") };
        var arguments = new TextBox { Header = Tr("Аргументи JVM"), Text = values.arguments ?? "", PlaceholderText = Tr("З налаштувань лаунчера") };
        var widthBox = new TextBox { Header = Tr("Ширина"), Text = values.width ?? "", PlaceholderText = Tr("За замовчуванням"), Width = 140 };
        var heightBox = new TextBox { Header = Tr("Висота"), Text = values.height ?? "", PlaceholderText = Tr("За замовчуванням"), Width = 140 };
        var resRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        resRow.Children.Add(widthBox);
        resRow.Children.Add(heightBox);
        var fullscreenOptions = new[] { Tr("З налаштувань лаунчера"), Tr("Увімкнено"), Tr("Вимкнено") };
        var fullscreenPicker = new ComboBox
        {
            Header = Tr("Повноекранний режим"),
            ItemsSource = fullscreenOptions,
            SelectedIndex = values.fullscreen switch { "true" => 1, "false" => 2, _ => 0 },
            MinWidth = 220,
        };
        var form = new StackPanel { Spacing = 10 };
        form.Children.Add(gamePicker);
        form.Children.Add(loaderPicker);
        form.Children.Add(loaderVersionPicker);
        form.Children.Add(memory);
        form.Children.Add(java);
        form.Children.Add(arguments);
        form.Children.Add(resRow);
        form.Children.Add(fullscreenPicker);
        if (await Editor(Tr("Налаштування профілю"), new ScrollViewer { Content = form, MaxHeight = 460 }, Tr("Зберегти")).ShowAsync() == ContentDialogResult.Primary)
        {
            var chosenLoaderVersion = loaderVersionPicker.SelectedIndex <= 0 ? "" : (loaderVersionPicker.SelectedItem as string ?? "");
            var chosenFullscreen = fullscreenPicker.SelectedIndex switch { 1 => "true", 2 => "false", _ => "" };
            await ApplyProfileChange(new
            {
                method = "save_profile_launch_settings",
                id = profile.id,
                memory = memory.Text,
                java = java.Text,
                arguments = arguments.Text,
                width = widthBox.Text,
                height = heightBox.Text,
                fullscreen = chosenFullscreen,
                game_version = gamePicker.SelectedItem as string ?? values.game_version ?? "",
                loader = loaderPicker.SelectedItem as string ?? values.loader ?? "vanilla",
                loader_version = chosenLoaderVersion
            }, Tr("Налаштування профілю збережено."));
        }
    });

    private Task OpenSettings() => Run(async () =>
    {
        var values = await core.Call<LaunchSettings>(new { method = "launch_settings" });
        MemorySetting.Text = values.memory_mib.ToString();
        recommendedMemoryMib = values.recommended_memory_mib;
        if (values.system_memory_mib is ulong sysMib && values.recommended_memory_mib is uint recMib)
        {
            MemoryHint.Text = Tr("ОЗП системи: {0} МіБ · Рекомендовано: {1} МіБ", sysMib, recMib);
            MemoryHint.Visibility = Visibility.Visible;
            RecommendedMemoryButton.Visibility = Visibility.Visible;
        }
        else
        {
            MemoryHint.Visibility = Visibility.Collapsed;
            RecommendedMemoryButton.Visibility = Visibility.Collapsed;
        }
        FullscreenSetting.IsOn = values.fullscreen;
        WidthSetting.Text = values.width.ToString();
        HeightSetting.Text = values.height.ToString();
        ArgumentsSetting.Text = string.Join(Environment.NewLine, values.arguments);
        discordPresence = values.discord_rpc;
        DiscordPresenceSetting.IsOn = discordPresence == true;
        DiscordPresenceSetting.IsEnabled = discordPresence.HasValue;
        SetSettingsStatus(DiscordStatus, discordPresence.HasValue ? "" : Tr("Для Discord Rich Presence потрібне оновлення ядра."));
        SaveSettingsButton.IsEnabled = true;
        SetSettingsStatus(SettingsStatus, "");
        LibraryPage.Visibility = Visibility.Collapsed;
        LibraryHome.Visibility = Visibility.Collapsed;
        ProjectPage.Visibility = Visibility.Collapsed;
        BackButton.Visibility = Visibility.Visible;
        DiscoverPage.Visibility = Visibility.Collapsed;
        SkinsPage.Visibility = Visibility.Collapsed;
        SettingsPage.Visibility = Visibility.Visible;
        Navigation.SelectedItem = SettingsNavigation;
        SettingsPage.ChangeView(null, 0, null, true);
    }, waitForCore: true);

    private async void ChangeDiscordPresence(object sender, RoutedEventArgs e)
    {
        if (discordPresence is not bool previous || !DiscordPresenceSetting.IsEnabled || DiscordPresenceSetting.IsOn == previous)
            return;

        var enabled = DiscordPresenceSetting.IsOn;
        DiscordPresenceSetting.IsEnabled = false;
        SetSettingsStatus(DiscordStatus, "");
        try
        {
            await Run(async () =>
            {
                try
                {
                    await core.Call<JsonElement>(new { method = "set_discord_presence", enabled });
                    discordPresence = enabled;
                }
                catch (Exception error)
                {
                    DiscordPresenceSetting.IsOn = previous;
                    SetSettingsStatus(DiscordStatus, error.Message);
                }
            }, waitForCore: true);
        }
        finally { DiscordPresenceSetting.IsEnabled = true; }
    }

    private static void SetSettingsStatus(TextBlock status, string message)
    {
        status.Text = message;
        status.Visibility = string.IsNullOrEmpty(message) ? Visibility.Collapsed : Visibility.Visible;
    }

    private void ApplyRecommendedMemory(object sender, RoutedEventArgs e)
    {
        if (recommendedMemoryMib is uint rec)
            MemorySetting.Text = rec.ToString();
    }

    private async void SaveSettings(object sender, RoutedEventArgs e)
    {
        if (!uint.TryParse(MemorySetting.Text, out var memory) || memory == 0 ||
            !ushort.TryParse(WidthSetting.Text, out var width) || width == 0 ||
            !ushort.TryParse(HeightSetting.Text, out var height) || height == 0)
        {
            SetSettingsStatus(SettingsStatus, Tr("Введіть додатні цілі значення пам’яті та роздільної здатності."));
            return;
        }

        await Run(async () =>
        {
            SaveSettingsButton.IsEnabled = false;
            try
            {
                var arguments = ArgumentsSetting.Text.Split(new[] { "\r\n", "\r", "\n" }, StringSplitOptions.RemoveEmptyEntries);
                var values = new LaunchSettings(memory, FullscreenSetting.IsOn, width, height, arguments);
                await core.Call<JsonElement>(new { method = "save_launch_settings", values });
                SetSettingsStatus(SettingsStatus, Tr("Налаштування збережено."));
            }
            catch (Exception error) { SetSettingsStatus(SettingsStatus, error.Message); }
            finally { SaveSettingsButton.IsEnabled = true; }
        });
    }
}
