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
    private bool installingUpdate;
    private string? currentDataDirectory;

    private static string PromptedUpdateFilePath => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
        "Gradient",
        "prompted-update.txt");

    private void ShowUpdateBanner(string version)
    {
        UpdateNavigation.Content = Tr("Оновити до {0}", version);
        ToolTipService.SetToolTip(UpdateNavigation, Tr("Оновити до {0}", version));
        UpdateNavigation.Visibility = Visibility.Visible;
        UpdateBanner.Severity = InfoBarSeverity.Informational;
        UpdateBanner.Title = Tr("Доступно оновлення Gradient");
        UpdateBanner.Message = Tr("Доступна версія {0}.", version);
        UpdateBanner.IsClosable = true;
        UpdateBannerButton.Visibility = Visibility.Visible;
        UpdateBannerButton.IsEnabled = true;
        UpdateBanner.Visibility = Visibility.Visible;
        UpdateBanner.IsOpen = true;
    }

    private void UpdateBannerClosed(InfoBar sender, InfoBarClosedEventArgs args)
    {
        UpdateBanner.Visibility = Visibility.Collapsed;
    }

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
                ShowUpdateBanner(version);
            }
        }
        catch { }
    }

    private async Task PromptAndInstallPendingUpdateAsync()
    {
        if (pendingUpdateManager is null || pendingVelopackUpdate is not { } update || closed) return;
        if (!UpdateBanner.IsOpen)
        {
            ShowUpdateBanner(update.TargetFullRelease.Version.ToString());
            return;
        }
        await InstallPendingUpdateAsync();
    }

    private async void InstallPendingUpdateClick(object sender, RoutedEventArgs e) =>
        await InstallPendingUpdateAsync();

    private async Task InstallPendingUpdateAsync()
    {
        if (installingUpdate || pendingUpdateManager is not { } manager || pendingVelopackUpdate is not { } update || closed) return;
        var version = update.TargetFullRelease.Version;
        installingUpdate = true;
        UpdateNavigation.IsEnabled = false;
        UpdateBannerButton.Visibility = Visibility.Collapsed;
        UpdateBannerButton.IsEnabled = false;
        UpdateBanner.IsClosable = false;
        UpdateBanner.Severity = InfoBarSeverity.Informational;
        UpdateBanner.Title = Tr("Оновлення Gradient");
        UpdateBanner.Message = Tr("Завантажуємо {0}…", version);
        UpdateBanner.Visibility = Visibility.Visible;
        UpdateBanner.IsOpen = true;
        await Run(async () =>
        {
            try
            {
                Status.Text = "";
                await core.Call<JsonElement>(new { method = "prepare_launcher_update" });
                await manager.DownloadUpdatesAsync(update);
                await core.StopForUpdateAsync();
                manager.ApplyUpdatesAndRestart(update.TargetFullRelease);
            }
            catch (Exception error)
            {
                // Без цього ядро лишається в режимі оновлення й відхиляє запуск гри та встановлення.
                try { await core.Call<JsonElement>(new { method = "cancel_launcher_update" }); }
                catch (Exception cancelError) { Program.WriteCrashLog("CancelLauncherUpdate", cancelError); }
                installingUpdate = false;
                UpdateNavigation.IsEnabled = true;
                UpdateBannerButton.Visibility = Visibility.Visible;
                UpdateBannerButton.IsEnabled = true;
                UpdateBanner.IsClosable = true;
                UpdateBanner.Severity = InfoBarSeverity.Error;
                UpdateBanner.Message = error.Message;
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
                        if (Uri.TryCreate(release.download_url, UriKind.Absolute, out var downloadUri)
                            && downloadUri.Scheme == Uri.UriSchemeHttps
                            && (downloadUri.Host.Equals("github.com", StringComparison.OrdinalIgnoreCase)
                                || downloadUri.Host.EndsWith(".github.com", StringComparison.OrdinalIgnoreCase)))
                        {
                            UpdateDownload.Content = Tr("Завантажити {0}", release.version);
                            UpdateDownload.NavigateUri = downloadUri;
                            UpdateDownload.Visibility = Visibility.Visible;
                        }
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
        pendingUpdateManager = manager;
        pendingVelopackUpdate = update;
        var version = update.TargetFullRelease.Version.ToString();
        SetSettingsStatus(UpdateStatus, Tr("Доступна версія {0}.", version));
        ShowUpdateBanner(version);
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

    private async void ManageJava(object sender, RoutedEventArgs e)
    {
        try
        {
            JavaRuntime[]? runtimes = null;
            await Run(async () =>
            {
                runtimes = await core.Call<JavaRuntime[]>(new { method = "java_runtimes" });
            }, waitForCore: true);
            if (runtimes is null) return;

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
            var result = await ShowDialogAsync(dialog);
            var major = (string)versions.SelectedItem;
            if (result == ContentDialogResult.Primary)
            {
                var picker = new FileOpenPicker();
                picker.FileTypeFilter.Add(".exe");
                InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(this));
                var file = await picker.PickSingleFileAsync();
                if (file is null) return;
                await Run(async () =>
                {
                    await core.Call<JsonElement>(new { method = "set_java_runtime", major, path = file.Path });
                    SetSettingsStatus(JavaStatus, Tr("Java {0} збережено.", major));
                }, waitForCore: true);
            }
            else if (result == ContentDialogResult.Secondary)
            {
                SetSettingsStatus(JavaStatus, Tr("Завантажуємо Java {0}…", major));
                await Run(async () =>
                {
                    await core.Call<JsonElement>(new { method = "download_java_runtime", major });
                    SetSettingsStatus(JavaStatus, Tr("Java {0} збережено.", major));
                }, waitForCore: true);
            }
        }
        catch (Exception error)
        {
            Program.WriteCrashLog("ManageJava", error);
            SetSettingsStatus(JavaStatus, error.Message);
        }
    }

    private bool loadingProfileSettings;
    // Профіль, чиї значення зараз показує форма; null, поки вона завантажується.
    private string? profileSettingsId;
    // Змінюється з кожним відкриттям форми, щоб відкидати застарілі відповіді ядра.
    private int profileSettingsGeneration;
    private ProfileSettingsDraft? pendingProfileSettings;

    // Знімок форми на момент редагування: зберігається саме в той профіль, який змінювали.
    private sealed record ProfileSettingsDraft(
        string Id, string Name,
        string Memory, string Java, string Arguments, string Width, string Height, string Fullscreen,
        string GameVersion, string Loader, string LoaderVersion);

    private async void OpenProfileSettings(object sender, RoutedEventArgs e) => await Run(async () =>
    {
        if (SelectedProfile is not { running: false }) return;
        await FlushProfileSettingsAsync();
        if (SelectedProfile is not { running: false } profile) return;
        profileSettingsGeneration++;
        profileSettingsId = null;
        loadingProfileSettings = true;
        ProfileSettingsAutoSaveStatus.Text = Tr("Завантаження…");
        ProfileSettingsAutoSaveStatus.Visibility = Visibility.Visible;
        try
        {
            var values = await core.Call<ProfileLaunchSettings>(new { method = "profile_launch_settings", id = profile.id });
            var gameVersions = await core.Call<string[]>(new { method = "game_versions", include_snapshots = false });
            var versionItems = gameVersions.ToList();
            if (!string.IsNullOrEmpty(values.game_version) && !versionItems.Contains(values.game_version))
                versionItems.Insert(0, values.game_version);

            ProfileSettingsAutoSaveStatus.Visibility = Visibility.Collapsed;
            ProfileSettingsName.Text = profile.name;
            ShowProfileSettingsIcon(profile);
            ProfileSettingsUpdateModpackButton.Visibility = profile.is_modpack ? Visibility.Visible : Visibility.Collapsed;
            ProfileSettingsUpdateModpackButton.IsEnabled = profile is { is_modpack: true, running: false, quarantined: false };
            ProfileSettingsShowPackContent.Visibility = profile.is_modpack ? Visibility.Visible : Visibility.Collapsed;
            ProfileSettingsShowPackContent.IsChecked = showPackContent;
            ProfileSettingsAllowPackEdit.Visibility = profile.is_modpack ? Visibility.Visible : Visibility.Collapsed;
            ProfileSettingsAllowPackEdit.IsChecked = IsPackEditingUnlocked(profile.id);

            ProfileSettingsGameVersion.ItemsSource = versionItems;
            ProfileSettingsGameVersion.SelectedItem = values.game_version ?? versionItems.FirstOrDefault();

            var loaders = new[] { "vanilla", "fabric", "forge", "neoforge", "quilt", "horizon" }
                .Select(id => new KeyValuePair<string, string>(id, FormatLoaderName(id)))
                .ToArray();
            ProfileSettingsLoader.ItemsSource = loaders;
            ProfileSettingsLoader.DisplayMemberPath = "Value";
            var currentLoader = values.loader ?? "vanilla";
            ProfileSettingsLoader.SelectedItem = loaders.FirstOrDefault(l => l.Key == currentLoader);

            await RefreshProfileSettingsLoaderVersionsAsync(values.loader_version);

            ProfileSettingsMemory.Text = values.memory ?? "";
            ProfileSettingsJava.Text = values.java ?? "";
            ProfileSettingsArguments.Text = values.arguments ?? "";
            ProfileSettingsWidth.Text = values.width ?? "";
            ProfileSettingsHeight.Text = values.height ?? "";
            ProfileSettingsFullscreen.ItemsSource = new[] { Tr("З налаштувань лаунчера"), Tr("Увімкнено"), Tr("Вимкнено") };
            ProfileSettingsFullscreen.SelectedIndex = values.fullscreen switch { "true" => 1, "false" => 2, _ => 0 };
            profileSettingsId = profile.id;

            LibraryPage.Visibility = Visibility.Collapsed;
            LibraryHome.Visibility = Visibility.Collapsed;
            DiscoverPage.Visibility = Visibility.Collapsed;
            ProjectPage.Visibility = Visibility.Collapsed;
            SettingsPage.Visibility = Visibility.Collapsed;
            SkinsPage.Visibility = Visibility.Collapsed;
            DownloadsPage.Visibility = Visibility.Collapsed;
            ProfileSettingsPage.Visibility = Visibility.Visible;
            BackButton.Visibility = Visibility.Visible;
            ProfileSettingsPage.ChangeView(null, 0, null, true);
            AnimatePageEntrance(ProfileSettingsPage);
        }
        finally
        {
            loadingProfileSettings = false;
        }
    }, waitForCore: true);

    private async Task RefreshProfileSettingsLoaderVersionsAsync(string? preferred)
    {
        var selectedLoader = ProfileSettingsLoader.SelectedItem is KeyValuePair<string, string> loaderItem ? loaderItem.Key : "vanilla";
        var selectedGame = ProfileSettingsGameVersion.SelectedItem as string ?? "";
        if (selectedLoader == "vanilla" || string.IsNullOrEmpty(selectedGame))
        {
            ProfileSettingsLoaderVersion.ItemsSource = new[] { Tr("Автоматично") };
            ProfileSettingsLoaderVersion.SelectedIndex = 0;
            ProfileSettingsLoaderVersion.IsEnabled = false;
            return;
        }
        ProfileSettingsLoaderVersion.IsEnabled = true;
        var generation = profileSettingsGeneration;
        var list = await core.Call<string[]>(new { method = "loader_versions", loader = selectedLoader, game_version = selectedGame });
        if (generation != profileSettingsGeneration) return;
        var items = new List<string> { Tr("Автоматично") };
        // Закріплена версія може не потрапити до списку: без неї автозбереження скинуло б її.
        if (!string.IsNullOrEmpty(preferred) && !list.Contains(preferred)) items.Add(preferred);
        items.AddRange(list);
        ProfileSettingsLoaderVersion.ItemsSource = items;
        ProfileSettingsLoaderVersion.SelectedItem = !string.IsNullOrEmpty(preferred) && items.Contains(preferred) ? preferred : items[0];
    }

    private async void ProfileSettingsVersionOrLoaderChanged(object sender, SelectionChangedEventArgs e)
    {
        if (loadingProfileSettings || ProfileSettingsPage.Visibility != Visibility.Visible) return;
        profileSettingsSaveTimer?.Stop();
        var generation = profileSettingsGeneration;
        loadingProfileSettings = true;
        // Якщо до відповіді ядра відкриють інший профіль або закриють вікно, збережеться цей знімок.
        // Стара версія завантажувача не належить до нового вибору.
        pendingProfileSettings = CaptureProfileSettings() is { } draft ? draft with { LoaderVersion = "" } : null;
        ProfileSettingsAutoSaveStatus.Text = Tr("Завантаження…");
        ProfileSettingsAutoSaveStatus.Visibility = Visibility.Visible;
        try { await RefreshProfileSettingsLoaderVersionsAsync(null); }
        catch
        {
            if (generation == profileSettingsGeneration)
            {
                ProfileSettingsLoaderVersion.ItemsSource = new[] { Tr("Автоматично") };
                ProfileSettingsLoaderVersion.SelectedIndex = 0;
            }
        }
        if (generation != profileSettingsGeneration) return;
        loadingProfileSettings = false;
        ScheduleProfileSettingsAutoSave(immediate: true);
    }

    private Microsoft.UI.Dispatching.DispatcherQueueTimer? profileSettingsSaveTimer;

    private void ProfileSettingsFieldSelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (loadingProfileSettings || ProfileSettingsPage.Visibility != Visibility.Visible) return;
        ScheduleProfileSettingsAutoSave(immediate: true);
    }

    private void ProfileSettingsFieldTextChanged(object sender, TextChangedEventArgs e)
    {
        if (loadingProfileSettings || ProfileSettingsPage.Visibility != Visibility.Visible) return;
        ScheduleProfileSettingsAutoSave(immediate: false);
    }

    private void ProfileSettingsCheckChanged(object sender, RoutedEventArgs e)
    {
        if (loadingProfileSettings || ProfileSettingsPage.Visibility != Visibility.Visible) return;
        if (SelectedProfile is { } profile)
        {
            var nextShowPack = ProfileSettingsShowPackContent.IsChecked == true;
            var unlocked = ProfileSettingsAllowPackEdit.IsChecked == true;
            var showChanged = showPackContent != nextShowPack;
            showPackContent = nextShowPack;
            unlockedPackProfiles[profile.id] = unlocked;
            if (showChanged)
            {
                loadedTab = null;
                if (Equals(Details.SelectedItem, ContentTab))
                    _ = Run(() => LoadProfileTab(profile), waitForCore: true);
            }
            else
            {
                RenderContentRows(profile);
            }
        }
    }

    private void ScheduleProfileSettingsAutoSave(bool immediate)
    {
        profileSettingsSaveTimer?.Stop();
        if (CaptureProfileSettings() is not { } draft) return;
        pendingProfileSettings = draft;
        if (immediate)
        {
            _ = SaveProfileSettingsAsync();
            return;
        }
        profileSettingsSaveTimer ??= DispatcherQueue.CreateTimer();
        profileSettingsSaveTimer.Interval = TimeSpan.FromMilliseconds(500);
        profileSettingsSaveTimer.IsRepeating = false;
        profileSettingsSaveTimer.Tick -= ProfileSettingsSaveTimerTick;
        profileSettingsSaveTimer.Tick += ProfileSettingsSaveTimerTick;
        profileSettingsSaveTimer.Start();
    }

    private void ProfileSettingsSaveTimerTick(Microsoft.UI.Dispatching.DispatcherQueueTimer sender, object args)
        => _ = SaveProfileSettingsAsync();

    private async void ChangeProfileIconFromSettings(object sender, RoutedEventArgs e) => await RunAction("profile_icon", async () =>
    {
        if (SelectedProfile is not { } profile) return;
        var picker = new FileOpenPicker();
        foreach (var extension in new[] { ".png", ".jpg", ".jpeg", ".webp" })
            picker.FileTypeFilter.Add(extension);
        InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(this));
        var file = await picker.PickSingleFileAsync();
        if (file is null) return;
        await ApplyProfileChange(new { method = "profile_icon", id = profile.id, path = file.Path });
        ShowProfileSettingsIcon(SelectedProfile);
    });

    private void ShowProfileSettingsIcon(Profile? profile)
    {
        ProfileSettingsIcon.Source = profile?.IconSource;
        ProfileSettingsPlaceholder.Visibility = profile?.PlaceholderVisibility ?? Visibility.Collapsed;
        if (profile is null) return;
        ProfileSettingsPlaceholder.Background = profile.TileBrush;
        ProfileSettingsInitials.Text = profile.Initials;
    }

    private ProfileSettingsDraft? CaptureProfileSettings() => profileSettingsId is not { } id ? null : new(
        id,
        ProfileSettingsName.Text.Trim(),
        ProfileSettingsMemory.Text,
        ProfileSettingsJava.Text,
        ProfileSettingsArguments.Text,
        ProfileSettingsWidth.Text,
        ProfileSettingsHeight.Text,
        ProfileSettingsFullscreen.SelectedIndex switch { 1 => "true", 2 => "false", _ => "" },
        ProfileSettingsGameVersion.SelectedItem as string ?? "",
        ProfileSettingsLoader.SelectedItem is KeyValuePair<string, string> loaderItem ? loaderItem.Key : "vanilla",
        ProfileSettingsLoaderVersion.SelectedIndex <= 0 ? "" : ProfileSettingsLoaderVersion.SelectedItem as string ?? "");

    private Task SaveProfileSettingsAsync() => Run(FlushProfileSettingsAsync, waitForCore: true);

    // Викликати лише всередині Run: інакше запис може перетнутися з іншою операцією ядра.
    private async Task FlushProfileSettingsAsync()
    {
        profileSettingsSaveTimer?.Stop();
        if (pendingProfileSettings is not { } draft) return;
        pendingProfileSettings = null;
        if (library.FirstOrDefault(entry => entry.id == draft.Id) is not { running: false } profile) return;
        try
        {
            if (draft.Name.Length > 0 && !string.Equals(draft.Name, profile.name, StringComparison.Ordinal))
                await core.Call<JsonElement>(new { method = "rename_profile", id = draft.Id, name = draft.Name });

            await ApplyProfileChange(new
            {
                method = "save_profile_launch_settings",
                id = draft.Id,
                memory = draft.Memory,
                java = draft.Java,
                arguments = draft.Arguments,
                width = draft.Width,
                height = draft.Height,
                fullscreen = draft.Fullscreen,
                game_version = draft.GameVersion,
                loader = draft.Loader,
                loader_version = draft.LoaderVersion
            });
            ShowProfileSettingsSaveStatus(draft.Id, Tr("Збережено автоматично"));
        }
        catch (Exception error)
        {
            ShowProfileSettingsSaveStatus(draft.Id, error.Message);
        }
    }

    private void ShowProfileSettingsSaveStatus(string id, string message)
    {
        if (profileSettingsId != id) return;
        ProfileSettingsAutoSaveStatus.Text = message;
        ProfileSettingsAutoSaveStatus.Visibility = Visibility.Visible;
    }

    // Дає останній зміні записатися перед закриттям вікна, але не тримає його, якщо ядро не відповідає.
    private async Task SaveProfileSettingsAndCloseAsync()
    {
        try { await Task.WhenAny(Task.WhenAll(SaveProfileSettingsAsync(), FlushSettingsAsync()), Task.Delay(TimeSpan.FromSeconds(3))); }
        catch (Exception error) { Program.WriteCrashLog("SaveProfileSettingsAndClose", error); }
        if (closed) return;
        forceClose = true;
        Close();
    }

    // Збереження з паузою після останньої зміни.
    private sealed class AutoSave
    {
        private readonly Microsoft.UI.Dispatching.DispatcherQueueTimer timer;
        private readonly Func<Task> save;

        public AutoSave(Microsoft.UI.Dispatching.DispatcherQueue queue, Func<Task> save)
        {
            this.save = save;
            timer = queue.CreateTimer();
            timer.Interval = TimeSpan.FromMilliseconds(600);
            timer.IsRepeating = false;
            timer.Tick += (_, _) => _ = FlushAsync();
        }

        public bool Pending { get; private set; }

        public void Schedule()
        {
            Pending = true;
            timer.Stop();
            timer.Start();
        }

        public void Cancel()
        {
            Pending = false;
            timer.Stop();
        }

        public Task FlushAsync()
        {
            if (!Pending) return Task.CompletedTask;
            Cancel();
            return save();
        }
    }

    private readonly List<AutoSave> autoSaves = [];

    private AutoSave CreateAutoSave(Func<Task> save)
    {
        var autoSave = new AutoSave(DispatcherQueue, save);
        autoSaves.Add(autoSave);
        return autoSave;
    }

    private Task FlushSettingsAsync() => Task.WhenAll(autoSaves.Select(save => save.FlushAsync()).ToArray());

    private async Task OpenSettings()
    {
        RememberPage("settings");
        var asmVer = typeof(MainWindow).Assembly.GetName().Version;
        var versionStr = asmVer is not null ? $"{asmVer.Major}.{asmVer.Minor}.{asmVer.Build}" : "—";
        AboutVersionText.Text = Tr("Версія {0}", versionStr);
        SetSettingsStatus(SettingsStatus, "");
        SetSettingsStatus(StorageStatus, "");

        LibraryPage.Visibility = Visibility.Collapsed;
        LibraryHome.Visibility = Visibility.Collapsed;
        ProjectPage.Visibility = Visibility.Collapsed;
        BackButton.Visibility = Visibility.Visible;
        DiscoverPage.Visibility = Visibility.Collapsed;
        SkinsPage.Visibility = Visibility.Collapsed;
        DownloadsPage.Visibility = Visibility.Collapsed;
        ProfileSettingsPage.Visibility = Visibility.Collapsed;
        SettingsPage.Visibility = Visibility.Visible;
        Navigation.SelectedItem = SettingsNavigation;
        SettingsPage.ChangeView(null, 0, null, true);
        AnimatePageEntrance(SettingsPage);

        try
        {
            // Ще не збережені зміни мають потрапити в ядро до того, як форма перечитає значення.
            await FlushSettingsAsync();
            launchSettingsReady = false;
            SetLaunchSettingsEnabled(false);
            var settingsTask = core.Call<LaunchSettings>(new { method = "launch_settings" });
            var locationsTask = FetchLocationsSafeAsync();
            await Task.WhenAll(settingsTask, locationsTask);
            if (closed) return;

            var values = await settingsTask;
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
            savedLaunchSettings = LaunchSettingsKey(CaptureLaunchSettings());
            launchSettingsReady = true;
            SetLaunchSettingsEnabled(true);

            if (await locationsTask is { } loc)
            {
                currentDataDirectory = loc.data;
                _ = UpdateStorageDisplayAsync(loc.data);
            }
        }
        catch (Exception error)
        {
            if (closed) return;
            nextStatusSeverity = InfoBarSeverity.Error;
            Status.Text = error.Message;
        }
    }

    private async Task<DataLocations?> FetchLocationsSafeAsync()
    {
        try { return await PreferenceCall<DataLocations>(new { action = "locations" }); }
        catch { return null; }
    }

    private async Task UpdateStorageDisplayAsync(string path)
    {
        StorageFolderPath.Text = path;
        StorageDriveInfo.Text = "";
        try
        {
            var root = Path.GetPathRoot(path);
            if (!string.IsNullOrEmpty(root))
            {
                var result = await Task.Run(() =>
                {
                    var drive = new DriveInfo(root);
                    var driveName = root.TrimEnd('\\');
                    var freeGb = drive.AvailableFreeSpace / (double)(1UL << 30);
                    return (driveName, freeGb);
                });
                if (!closed && StorageFolderPath.Text == path)
                    StorageDriveInfo.Text = Tr("({0}) Вільно {1} ГБ", result.driveName, result.freeGb.ToString("0.0"));
            }
        }
        catch { }
    }

    private async void OpenDataFolderFromSettings(object sender, RoutedEventArgs e) => await RunAction("open_data_folder", async () =>
    {
        if (!string.IsNullOrEmpty(currentDataDirectory))
            await OpenLocation(currentDataDirectory);
    });

    private async void ChangeDataFolderFromSettings(object sender, RoutedEventArgs e) => await Run(async () =>
    {
        var picker = new FolderPicker();
        picker.FileTypeFilter.Add("*");
        InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(this));
        var folder = await picker.PickSingleFolderAsync();
        if (folder is not null && await PreferenceCall<bool>(new { action = "move_directory", path = folder.Path }))
        {
            currentDataDirectory = folder.Path;
            _ = UpdateStorageDisplayAsync(folder.Path);
            var msg = Tr("Нова папка застосовується після перезапуску Gradient.");
            SetSettingsStatus(StorageStatus, msg);
            ShowAppToast(msg);
        }
    }, waitForCore: true);

    private async void OpenWhatsNewFromSettings(object sender, RoutedEventArgs e) => await ShowWhatsNew();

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

    private AutoSave? launchAutoSave;
    private bool launchSettingsReady;
    // Останні значення, які вже має ядро: TextChanged приходить і після програмного заповнення форми.
    private string? savedLaunchSettings;

    private void LaunchSettingTextChanged(object sender, TextChangedEventArgs e) => ScheduleLaunchSettingsSave();

    private void LaunchSettingToggled(object sender, RoutedEventArgs e) => ScheduleLaunchSettingsSave();

    private void ScheduleLaunchSettingsSave()
    {
        if (!launchSettingsReady) return;
        launchAutoSave ??= CreateAutoSave(SaveLaunchSettingsAsync);
        launchAutoSave.Schedule();
    }

    private void SetLaunchSettingsEnabled(bool enabled)
    {
        foreach (var control in new Control[]
            { MemorySetting, WidthSetting, HeightSetting, ArgumentsSetting, FullscreenSetting, RecommendedMemoryButton })
            control.IsEnabled = enabled;
    }

    private LaunchSettings? CaptureLaunchSettings()
    {
        if (!uint.TryParse(MemorySetting.Text, out var memory) || memory == 0 ||
            !ushort.TryParse(WidthSetting.Text, out var width) || width == 0 ||
            !ushort.TryParse(HeightSetting.Text, out var height) || height == 0)
            return null;
        var arguments = ArgumentsSetting.Text.Split(new[] { "\r\n", "\r", "\n" }, StringSplitOptions.RemoveEmptyEntries);
        return new LaunchSettings(memory, FullscreenSetting.IsOn, width, height, arguments);
    }

    private static string? LaunchSettingsKey(LaunchSettings? values) =>
        values is null ? null : JsonSerializer.Serialize(values);

    private async Task SaveLaunchSettingsAsync()
    {
        // Значення беремо одразу: поки збереження чекає на ядро, форму може заповнити інше відкриття.
        if (CaptureLaunchSettings() is not { } values)
        {
            SetSettingsStatus(SettingsStatus, Tr("Введіть додатні цілі значення пам’яті та роздільної здатності."));
            return;
        }
        var key = LaunchSettingsKey(values);
        if (key == savedLaunchSettings)
        {
            SetSettingsStatus(SettingsStatus, "");
            return;
        }
        savedLaunchSettings = key;
        await Run(async () =>
        {
            try
            {
                await core.Call<JsonElement>(new { method = "save_launch_settings", values });
                SetSettingsStatus(SettingsStatus, Tr("Збережено автоматично"));
            }
            catch (Exception error)
            {
                if (savedLaunchSettings == key) savedLaunchSettings = null;
                SetSettingsStatus(SettingsStatus, error.Message);
                // Сторінку вже могли закрити, тоді рядка під формою ніхто не побачить.
                if (SettingsPage.Visibility != Visibility.Visible) ShowAppToast(error.Message, InfoBarSeverity.Error);
            }
        }, waitForCore: true);
    }

    private void CopyGradientMcIp(object sender, RoutedEventArgs e)
    {
        const string address = "gg.gradient-mc.com";
        var data = new Windows.ApplicationModel.DataTransfer.DataPackage();
        data.SetText(address);
        Windows.ApplicationModel.DataTransfer.Clipboard.SetContent(data);
        ShowAppToast(Tr("Адресу сервера скопійовано: {0}", address));
    }
}
