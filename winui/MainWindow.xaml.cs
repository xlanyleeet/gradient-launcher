using System.Text.Json;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Graphics;
using Windows.Storage.Pickers;
using WinRT.Interop;

using static Gradient.InterfaceText;

namespace Gradient;

public sealed partial class MainWindow : Window
{
    public sealed record Profile(string id, string name, string version, string loader, string? last_played, bool running, bool quarantined, string? icon, ulong play_seconds = 0, bool is_modpack = false)
    {
        public bool ShowPlayTime { get; init; }
        public string GameLabel => ShowPlayTime
            ? $"{loader} {version} · {Tr("Час гри: {0} хв", play_seconds / 60)}"
            : $"{loader} {version}";
        public BitmapImage? IconSource => GetCachedProfileIcon(icon);
    }

    private static readonly Dictionary<string, BitmapImage> ProfileIconCache = new(StringComparer.OrdinalIgnoreCase);

    private static BitmapImage? GetCachedProfileIcon(string? icon)
    {
        if (!Uri.TryCreate(icon, UriKind.Absolute, out var uri) || !uri.IsFile)
            return null;
        if (ProfileIconCache.TryGetValue(uri.AbsoluteUri, out var cached))
            return cached;
        var bitmap = new BitmapImage(uri) { DecodePixelWidth = 128 };
        ProfileIconCache[uri.AbsoluteUri] = bitmap;
        return bitmap;
    }
    public sealed record Job(string job_id, string? instance_id, string status, string phase,
        bool paused, bool can_pause, bool can_cancel, double? progress, string? error);

    private readonly CoreClient core = new();
    private TrayIcon? trayIcon;
    private CancellationTokenSource? libraryDebounceCts;
    private CancellationTokenSource? logDebounceCts;
    private Profile[] library = [];
    private Job[] jobs = [];
    private string? selectedProfileId;
    private string? preparingProfileId;
    private string? stoppingProfileId;
    private Profile? SelectedProfile => library.FirstOrDefault(profile => profile.id == selectedProfileId);
    private string? coverId;
    private string? sizeProfileId;
    private bool busy;
    private readonly SemaphoreSlim coreOperation = new(1);
    private bool closed;
    private bool closeWhenIdle;
    private bool forceClose;
    private bool ready;
    private bool HasActiveWork =>
        library.Any(profile => profile.running) ||
        jobs.Any(job => !job.paused && job.status is "queued" or "running");
    private readonly TaskCompletionSource started = new(TaskCreationOptions.RunContinuationsAsynchronously);
    private readonly List<NavigationViewItem> profileNavigationItems = [];
    private (string Id, string Name, string? Icon)[] sidebarEntries = [];

    public MainWindow()
    {
        InitializeComponent();
        BehaviorSection.Expanding += async (_, _) => await LoadBehaviorSettings();
        AdvancedLaunchSection.Expanding += async (_, _) => await LoadAdvancedLaunchSettings();
        StorageSection.Expanding += async (_, _) => await LoadStorageSettings();
        Status.RegisterPropertyChangedCallback(TextBlock.TextProperty, (_, _) =>
        {
            LibraryStatus.Text = Status.Text;
            RefreshCopyDetails();
        });
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(WindowTitleBar);
        InitializeAppearance();
        AppWindow.TitleBar.PreferredHeightOption = Microsoft.UI.Windowing.TitleBarHeightOption.Tall;
        WindowTitleBar.SizeChanged += (_, _) => UpdateTitleBar();
        BackButton.RegisterPropertyChangedCallback(UIElement.VisibilityProperty, (_, _) => UpdateTitleBar());
        OfflineBadge.RegisterPropertyChangedCallback(UIElement.VisibilityProperty, (_, _) => UpdateTitleBar());
        BackButton.PointerEntered += (_, _) => AnimatedIcon.SetState(BackArrow, "PointerOver");
        BackButton.PointerExited += (_, _) => AnimatedIcon.SetState(BackArrow, "Normal");
        BackButton.AddHandler(UIElement.PointerPressedEvent,
            new Microsoft.UI.Xaml.Input.PointerEventHandler((_, _) => AnimatedIcon.SetState(BackArrow, "Pressed")), true);
        BackButton.AddHandler(UIElement.PointerReleasedEvent,
            new Microsoft.UI.Xaml.Input.PointerEventHandler((_, _) => AnimatedIcon.SetState(BackArrow, "Normal")), true);
        Layout.AddHandler(UIElement.PointerPressedEvent,
            new Microsoft.UI.Xaml.Input.PointerEventHandler(OnWindowPointerPressed), true);
        foreach (var page in new FrameworkElement[] { SettingsPage, ProfileSettingsPage, LibraryPage, DiscoverPage, ProjectPage, SkinsPage, DownloadsPage })
            page.RegisterPropertyChangedCallback(UIElement.VisibilityProperty, (_, _) => UpdateGlobalDownloadBar());
        var iconPath = Path.Combine(AppContext.BaseDirectory, "Assets", "Launcher.ico");
        AppWindow.SetIcon(iconPath);
        trayIcon = new TrayIcon(
            WindowNative.GetWindowHandle(this),
            iconPath,
            () => DispatcherQueue.TryEnqueue(RestoreFromBackground),
            () => DispatcherQueue.TryEnqueue(async () =>
            {
                foreach (var running in library.Where(p => p.running).ToArray())
                {
                    try { await core.Call<JsonElement>(new { method = "stop", id = running.id }); }
                    catch { }
                }
                forceClose = true;
                Close();
            }),
            () => library.Where(p => !p.running && !p.quarantined).Select(p => (p.id, p.name)).ToArray(),
            id => DispatcherQueue.TryEnqueue(async () =>
            {
                try { await core.Call<JsonElement>(new { method = "play", id }); }
                catch { }
            }));
        Navigation.SelectedItem = LibraryNavigation;
        ready = true;
        AppWindow.Resize(new SizeInt32(1160, 770));
        core.EventReceived += OnCoreEvent;
        AppWindow.Closing += (_, args) =>
        {
            if (!forceClose && HasActiveWork)
            {
                args.Cancel = true;
                closeWhenIdle = true;
                AppWindow.Hide();
                trayIcon?.Show();
            }
        };
        Closed += (_, _) =>
        {
            closed = true;
            CancelServerPings();
            CancelQuickPlayIcons();
            core.EventReceived -= OnCoreEvent;
            trayIcon?.Dispose();
            trayIcon = null;
            libraryDebounceCts?.Cancel();
            libraryDebounceCts?.Dispose();
            logDebounceCts?.Cancel();
            logDebounceCts?.Dispose();
            if (!busy) core.Dispose();
        };
    }

    private async void Start(object sender, RoutedEventArgs e)
    {
        Layout.Loaded -= Start;
        UpdateTitleBar();
        CleanupStaleOAuthDirs();
        await Run(async () =>
        {
            try { ApplyPreferences(await PreferenceCall<NativePreferences>(new { action = "read" })); }
            catch (IOException) { }
            await Update();
        });
        StartupProgress.Visibility = Visibility.Collapsed;
        started.TrySetResult();
        _ = RefreshAccountAvatarBackgroundAsync();
        _ = LoadQuickPlayBackgroundAsync();
        _ = RefreshNetworkStatusBackgroundAsync();
        _ = CheckUpdateOnStartupAsync();
    }

    private sealed record NetworkStatus(bool online);

    private sealed record ProfileSizeInfo(ulong bytes);

    private async Task LoadProfileSizeAsync(string profileId)
    {
        try
        {
            var info = await core.Call<ProfileSizeInfo>(new { method = "profile_size", id = profileId });
            if (!closed && SelectedProfile?.id == profileId)
            {
                sizeProfileId = profileId;
                StatSize.Text = FormatBytes(info.bytes);
            }
        }
        catch
        {
            if (!closed && SelectedProfile?.id == profileId)
                StatSize.Text = "—";
        }
    }

    private static string FormatBytes(ulong bytes) => bytes switch
    {
        < 1024 => $"{bytes} Б",
        < 1024 * 1024 => $"{bytes / 1024.0:0.#} КБ",
        < 1024UL * 1024 * 1024 => $"{bytes / (1024.0 * 1024.0):0.#} МБ",
        _ => $"{bytes / (1024.0 * 1024.0 * 1024.0):0.##} ГБ",
    };

    private async Task RefreshNetworkStatusBackgroundAsync()
    {
        if (closed) return;
        try
        {
            var status = await core.Call<NetworkStatus>(new { method = "network_status" });
            if (!closed)
                OfflineBadge.Visibility = status.online ? Visibility.Collapsed : Visibility.Visible;
        }
        catch { }
    }

    private async Task RefreshAccountAvatarBackgroundAsync()
    {
        if (closed) return;
        try { await RefreshAccountAvatar(); }
        catch (Exception error)
        {
            if (!closed && string.IsNullOrEmpty(Status.Text))
                Status.Text = error.Message;
        }
    }

    private async Task LoadQuickPlayBackgroundAsync()
    {
        if (closed) return;
        try { await LoadQuickPlay(); }
        catch (Exception error)
        {
            if (!closed && string.IsNullOrEmpty(Status.Text))
                Status.Text = error.Message;
        }
    }

    private string? globalDownloadProfileId;

    private void UpdateGlobalDownloadBar()
    {
        var active = jobs.FirstOrDefault(j => j.status is "queued" or "running");
        if (active is null ||
            SettingsPage.Visibility == Visibility.Visible ||
            ProfileSettingsPage.Visibility == Visibility.Visible ||
            DownloadsPage.Visibility == Visibility.Visible ||
            (LibraryPage.Visibility == Visibility.Visible && SelectedProfile?.id == active.instance_id))
        {
            GlobalDownloadBar.Visibility = Visibility.Collapsed;
            return;
        }

        globalDownloadProfileId = active.instance_id;
        var targetName = active.instance_id is { } id
            ? library.FirstOrDefault(p => p.id == id)?.name ?? Tr("Модпак")
            : Tr("Модпак");
        GlobalDownloadTitle.Text = Tr("Завантаження: {0}", targetName);
        var phase = InstallLabel(active.phase);
        if (active.progress is double p)
        {
            var pct = Math.Clamp(p * 100.0, 0.0, 100.0);
            GlobalDownloadProgress.IsIndeterminate = false;
            GlobalDownloadProgress.Value = pct;
            GlobalDownloadSubtitle.Text = string.IsNullOrEmpty(phase) ? $"{pct:0}%" : $"{phase} · {pct:0}%";
        }
        else
        {
            GlobalDownloadProgress.IsIndeterminate = true;
            GlobalDownloadSubtitle.Text = string.IsNullOrEmpty(phase) ? Tr("Встановлюємо…") : phase;
        }
        GlobalDownloadOpenButton.Visibility = string.IsNullOrEmpty(globalDownloadProfileId)
            ? Visibility.Collapsed
            : Visibility.Visible;
        GlobalDownloadBar.Visibility = Visibility.Visible;
    }

    private void OpenGlobalDownloadProfile(object sender, RoutedEventArgs e)
    {
        if (globalDownloadProfileId is { } id && library.FirstOrDefault(p => p.id == id) is { } profile)
            ShowProfile(profile.id);
    }

    private void OnWindowPointerPressed(object sender, Microsoft.UI.Xaml.Input.PointerRoutedEventArgs e)
    {
        if (e.GetCurrentPoint(Layout).Properties.IsXButton1Pressed)
        {
            e.Handled = true;
            BackToLibrary(this, new RoutedEventArgs());
        }
    }

    private void OnCoreEvent(JsonElement ev)
    {
        if (closed) return;
        var clone = ev.Clone();
        DispatcherQueue.TryEnqueue(() => HandleCoreEvent(clone));
    }

    private void HandleCoreEvent(JsonElement ev)
    {
        if (closed || !ev.TryGetProperty("event", out var eventProp)) return;
        switch (eventProp.GetString())
        {
            case "job":
                if (ev.TryGetProperty("job", out var jobElement) && jobElement.Deserialize<Job>() is { } incoming)
                {
                    var list = jobs.ToList();
                    var index = list.FindIndex(existing => existing.job_id == incoming.job_id);
                    if (index >= 0) list[index] = incoming;
                    else list.Insert(0, incoming);
                    jobs = list.ToArray();
                    DrawJobs();
                    if (incoming.status is "succeeded" or "failed" or "canceled" or "interrupted")
                    {
                        var targetName = incoming.instance_id is { } id
                            ? library.FirstOrDefault(p => p.id == id)?.name ?? id
                            : Tr("Модпак");
                        if (incoming.status == "succeeded")
                        {
                            ShowAppToast(Tr("Встановлення завершено."));
                            if (!AppWindow.IsVisible)
                                trayIcon?.ShowNotification(targetName, Tr("Встановлення завершено."));
                        }
                        else if (incoming.status == "failed")
                        {
                            var errMsg = incoming.error ?? Tr("Помилка встановлення.");
                            ShowAppToast(errMsg);
                            if (!AppWindow.IsVisible)
                                trayIcon?.ShowNotification(targetName, errMsg, isError: true);
                        }
                        ScheduleLibraryRefresh();
                    }
                    CloseIfIdle();
                }
                break;
            case "process":
            case "instance":
                ScheduleLibraryRefresh();
                break;
            case "log":
                if (ev.TryGetProperty("instance_id", out var idElement) &&
                    idElement.GetString() == SelectedProfile?.id)
                    ScheduleLiveLogRefresh();
                break;
        }
    }

    private void ScheduleLibraryRefresh()
    {
        libraryDebounceCts?.Cancel();
        libraryDebounceCts?.Dispose();
        var cts = libraryDebounceCts = new CancellationTokenSource();
        _ = DebounceAsync(100, cts.Token, () => Run(Update, waitForCore: true));
    }

    private void ScheduleLiveLogRefresh()
    {
        logDebounceCts?.Cancel();
        logDebounceCts?.Dispose();
        var cts = logDebounceCts = new CancellationTokenSource();
        _ = DebounceAsync(150, cts.Token, async () =>
        {
            if (LibraryPage.Visibility == Visibility.Visible &&
                Equals(Details.SelectedItem, LogTab) &&
                SelectedProfile is { } profile &&
                (LogPicker.SelectedItem as ArchivedLog ?? liveLog) == liveLog)
                await Run(() => LoadLog(profile), waitForCore: true);
        });
    }

    private async Task DebounceAsync(int delayMs, CancellationToken token, Func<Task> action)
    {
        try
        {
            await Task.Delay(delayMs, token);
            if (!closed && !token.IsCancellationRequested)
                await action();
        }
        catch (OperationCanceledException) { }
    }

    internal static bool IsModpackPath(string path) =>
        Path.GetExtension(path).Equals(".mrpack", StringComparison.OrdinalIgnoreCase) && File.Exists(path);

    internal async Task ReceiveModpack(string path)
    {
        if (!IsModpackPath(path)) return;
        await started.Task;
        await Run(async () =>
        {
            var dialog = Editor(Tr("Імпортувати модпак?"), Path.GetFileName(path), Tr("Імпортувати"));
            if (extraPreferences?.warn_on_unknown_modpacks == false || await dialog.ShowAsync() == ContentDialogResult.Primary)
                await ApplyProfileChange(new { method = "import", path = Path.GetFullPath(path) },
                    Tr("Модпак додано до черги."));
        }, waitForCore: true);
    }

    internal async Task ReceiveProjectLink(string url)
    {
        await started.Task;
        if (Uri.TryCreate(url, UriKind.Absolute, out var uri) &&
            uri.Scheme == "gradient-native" && uri.Host == "launch")
            await OpenProfileShortcut(url);
        else
            await OpenProjectLink(url);
    }

    private async Task Run(Func<Task> action, bool waitForCore = false)
    {
        if (closed) return;
        if (waitForCore)
            await coreOperation.WaitAsync();
        else if (!coreOperation.Wait(0))
            return;
        if (closed)
        {
            coreOperation.Release();
            return;
        }
        busy = true;
        try { await action(); }
        catch (Exception error) { Status.Text = error.Message; }
        finally
        {
            busy = false;
            if (closed) core.Dispose();
            coreOperation.Release();
        }
    }

    private async Task Update()
    {
        var next = await core.Call<Profile[]>(new { method = "library" });
        if (!library.SequenceEqual(next))
        {
            ObserveGameWindows(next);
            library = next;
            FilterProfiles();
        }
        await LoadSelected();
        var queue = await core.Call<Job[]>(new { method = "queue" });
        if (jobs.SequenceEqual(queue) && Jobs.Children.Count > 0) return;
        jobs = queue;
        DrawJobs();
        CloseIfIdle();
    }

    internal void RestoreFromBackground()
    {
        closeWhenIdle = false;
        trayIcon?.Hide();
        AppWindow.Show();
        if (AppWindow.Presenter is Microsoft.UI.Windowing.OverlappedPresenter presenter &&
            presenter.State == Microsoft.UI.Windowing.OverlappedPresenterState.Minimized)
        {
            presenter.Restore();
        }
        Activate();
    }

    private void CloseIfIdle()
    {
        if (closeWhenIdle && !closed && !HasActiveWork)
        {
            forceClose = true;
            Close();
        }
    }

    private void FilterProfiles()
    {
        var ordered = library.OrderBy(p => p.name, StringComparer.CurrentCultureIgnoreCase).ToArray();
        var filtered = ordered.Where(p => p.name.Contains(Search.Text, StringComparison.CurrentCultureIgnoreCase)).ToArray();
        var cards = filtered.Select(profile => profile with { ShowPlayTime = extraPreferences?.show_play_time == true }).ToArray();
        LibraryCards.ItemsSource = cards;
        CompactLibrary.ItemsSource = cards;
        var sidebar = showAllProfiles ? ordered : ordered.Take(SidebarLimit).ToArray();
        MoreProfilesNavigation.Visibility = library.Length > SidebarLimit ? Visibility.Visible : Visibility.Collapsed;
        var moreLabel = Tr(showAllProfiles ? "Менше" : "Більше");
        MoreProfilesNavigation.Content = moreLabel;
        ToolTipService.SetToolTip(MoreProfilesNavigation, moreLabel);
        var entries = sidebar.Select(profile => (profile.id, profile.name, profile.icon)).ToArray();
        if (!sidebarEntries.SequenceEqual(entries))
        {
            foreach (var item in profileNavigationItems) Navigation.MenuItems.Remove(item);
            profileNavigationItems.Clear();
            var index = Navigation.MenuItems.IndexOf(MoreProfilesNavigation);
            foreach (var profile in sidebar)
            {
                var item = new NavigationViewItem
                {
                    Content = profile.name,
                    Tag = profile.id,
                    Icon = profile.IconSource is { } image
                        ? new ImageIcon { Source = image, Width = 26, Height = 26 }
                        : new SymbolIcon(Symbol.Library),
                };
                ToolTipService.SetToolTip(item, profile.name);
                Navigation.MenuItems.Insert(index++, item);
                profileNavigationItems.Add(item);
            }
            sidebarEntries = entries;
        }
        if (LibraryPage.Visibility == Visibility.Visible)
            Navigation.SelectedItem = profileNavigationItems.FirstOrDefault(item => Equals(item.Tag, selectedProfileId))
                ?? LibraryNavigation;
    }

    private void SearchChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs e)
    {
        if (!ready) return;
        FilterProfiles();
    }

    private async Task LoadSelected()
    {
        var selected = SelectedProfile;
        Heading.Text = selected?.name ?? Tr("Бібліотека");
        HeroSubtitle.Text = selected is null
            ? ""
            : $"Minecraft {selected.version}  ·  {FormatLoaderName(selected.loader)}";
        StatVersion.Text = selected?.version ?? "—";
        StatLoader.Text = selected is null ? "—" : FormatLoaderName(selected.loader);
        StatPlaytime.Text = selected is null ? "—" : FormatPlaytime(selected.play_seconds);
        StatLastPlayed.Text = FormatRelativeDate(selected?.last_played);
        ToolTipService.SetToolTip(StatLastPlayed, selected?.last_played);
        if (selected is null)
        {
            sizeProfileId = null;
            StatSize.Text = "—";
        }
        else if (sizeProfileId != selected.id)
        {
            StatSize.Text = "…";
            _ = LoadProfileSizeAsync(selected.id);
        }
        UpdatePlayButton(selected);
        ProfileFolderButton.IsEnabled = selected is not null;
        ProfileSettingsButton.IsEnabled = selected is { running: false };
        ProfileActions.IsEnabled = selected is not null;
        UpdateModpackItem.Visibility = selected is { is_modpack: true } ? Visibility.Visible : Visibility.Collapsed;
        UpdateModpackItem.IsEnabled = selected is { is_modpack: true, running: false, quarantined: false };
        if (selected is null)
        {
            if (LibraryPage.Visibility == Visibility.Visible)
                ShowLibrary();
            Cover.Source = new BitmapImage(new Uri("ms-appx:///Assets/Cover.png"));
            coverId = null;
            GameLog.Text = Tr("Виберіть профіль.");
            LogPicker.IsEnabled = false;
            logProfileId = null;
            ClearScreenshots(Tr("Виберіть профіль."));
            FileRows.Children.Clear();
            FileBreadcrumbs.Children.Clear();
            loadedFiles = [];
            FileSearch.Text = "";
            ParentDirectoryButton.IsEnabled = false;
            fileProfile = null;
            ServerRows.Children.Clear();
            CancelServerPings();
            AddServerButton.IsEnabled = false;
            RefreshServersButton.IsEnabled = false;
            serverViewKey = null;
            loadedContent = [];
            UpdateAllContentButton.Visibility = Visibility.Collapsed;
            ContentRows.Children.Clear();
            WorldRows.Children.Clear();
            AddModButton.IsEnabled = false;
            return;
        }

        var nextCoverId = $"{selected.id}/{selected.running}/{selected.last_played}";
        if (coverId != nextCoverId)
        {
            try
            {
                var path = await core.Call<string?>(new { method = "cover", id = selected.id });
                if (SelectedProfile?.id != selected.id) return;
                Cover.Source = new BitmapImage(path is not null && File.Exists(path)
                    ? new Uri(path) : new Uri("ms-appx:///Assets/Cover.png"));
                coverId = nextCoverId;
            }
            catch
            {
                if (SelectedProfile?.id != selected.id) return;
            }
        }

        if (Equals(Details.SelectedItem, ContentTab) || Equals(Details.SelectedItem, WorldsTab))
        {
            await LoadProfileTab(selected);
            return;
        }
        if (Equals(Details.SelectedItem, ScreenshotsTab))
        {
            await LoadScreenshots(selected);
            return;
        }
        if (Equals(Details.SelectedItem, FilesTab))
        {
            if (fileProfile != selected.id) await LoadDirectory(selected, "");
            return;
        }
        if (Equals(Details.SelectedItem, ServersTab))
        {
            await LoadServers(selected);
            return;
        }
        if (!Equals(Details.SelectedItem, LogTab)) return;
        await LoadLog(selected);
    }

    private void DrawJobs()
    {
        Jobs.Children.Clear();
        UpdateGlobalDownloadBar();
        var activeCount = jobs.Count(j => j.status is "queued" or "running");
        DownloadsBadge.Value = activeCount;
        DownloadsBadge.Visibility = activeCount > 0 ? Visibility.Visible : Visibility.Collapsed;

        if (jobs.Length == 0)
        {
            var emptyStack = new StackPanel { Spacing = 8, HorizontalAlignment = HorizontalAlignment.Center };
            emptyStack.Children.Add(new FontIcon { Glyph = "\uE896", FontSize = 28, Opacity = 0.7, HorizontalAlignment = HorizontalAlignment.Center });
            emptyStack.Children.Add(new TextBlock { Text = Tr("Завантажень немає."), FontSize = 16, FontWeight = FontWeights.SemiBold, TextAlignment = TextAlignment.Center });
            emptyStack.Children.Add(new TextBlock
            {
                Text = Tr("Тут з’являтимуться встановлення модпаків, модів та оновлень."),
                Opacity = 0.72,
                TextWrapping = TextWrapping.Wrap,
                TextAlignment = TextAlignment.Center,
                MaxWidth = 420
            });
            var emptyCard = new Border
            {
                BorderThickness = new Thickness(1),
                CornerRadius = new CornerRadius(8),
                Padding = new Thickness(24, 28, 24, 28),
                Margin = new Thickness(0, 8, 0, 0),
                Child = emptyStack
            };
            if (Application.Current.Resources.TryGetValue("CardBackgroundFillColorDefaultBrush", out var eBg) && eBg is Brush eBgBrush)
                emptyCard.Background = eBgBrush;
            if (Application.Current.Resources.TryGetValue("CardStrokeColorDefaultBrush", out var eStroke) && eStroke is Brush eStrokeBrush)
                emptyCard.BorderBrush = eStrokeBrush;
            Jobs.Children.Add(emptyCard);
            return;
        }

        foreach (var job in jobs)
        {
            var targetName = job.instance_id is { } instanceId
                ? library.FirstOrDefault(p => p.id == instanceId)?.name ?? instanceId
                : Tr("Модпак");
            var statusLabel = InstallLabel(job.status);
            var phaseLabel = InstallLabel(job.phase);
            var showPhase = job.status is not ("succeeded" or "canceled")
                && !string.IsNullOrEmpty(job.phase)
                && phaseLabel != statusLabel;
            var subtitle = showPhase ? $"{statusLabel} · {phaseLabel}" : statusLabel;

            var header = new Grid { ColumnSpacing = 12 };
            header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            header.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

            var iconBox = new Border
            {
                Width = 36,
                Height = 36,
                CornerRadius = new CornerRadius(8),
                VerticalAlignment = VerticalAlignment.Center,
                Child = new FontIcon { Glyph = "\uE896", FontSize = 16, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center }
            };
            if (Application.Current.Resources.TryGetValue("SubtleFillColorSecondaryBrush", out var iconBg) && iconBg is Brush iconBgBrush)
                iconBox.Background = iconBgBrush;
            header.Children.Add(iconBox);

            var info = new StackPanel { Spacing = 2, VerticalAlignment = VerticalAlignment.Center };
            info.Children.Add(new TextBlock { Text = targetName, FontWeight = FontWeights.SemiBold, TextTrimming = TextTrimming.CharacterEllipsis });
            info.Children.Add(new TextBlock { Text = subtitle, FontSize = 12, Opacity = 0.72, TextTrimming = TextTrimming.CharacterEllipsis });
            Grid.SetColumn(info, 1);
            header.Children.Add(info);

            var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, VerticalAlignment = VerticalAlignment.Center };
            if (job.can_pause) AddAction(actions, job, job.paused ? "resume" : "pause", job.paused ? Tr("Продовжити") : Tr("Пауза"));
            if (job.can_cancel) AddAction(actions, job, "cancel", Tr("Скасувати"));
            if (job.status is "failed" or "interrupted") AddAction(actions, job, "retry", Tr("Повторити"));
            if (job.status is "failed" or "interrupted" or "canceled")
            {
                var report = new Button { Content = Tr("Діагностика") };
                report.Click += async (_, _) => await ShowJobDiagnostics(job);
                actions.Children.Add(report);
            }
            Grid.SetColumn(actions, 2);
            header.Children.Add(actions);

            var content = new StackPanel { Spacing = 8 };
            content.Children.Add(header);
            if (job.progress is double progress)
                content.Children.Add(new ProgressBar { Maximum = 1, Value = progress });
            if (job.error is { } error)
                content.Children.Add(new TextBlock { Text = error, TextWrapping = TextWrapping.Wrap, FontSize = 12, Opacity = 0.85 });

            var card = new Border
            {
                BorderThickness = new Thickness(1),
                CornerRadius = new CornerRadius(8),
                Padding = new Thickness(14, 12, 14, 12),
                Child = content
            };
            if (Application.Current.Resources.TryGetValue("CardBackgroundFillColorDefaultBrush", out var cardBg) && cardBg is Brush bgBrush)
                card.Background = bgBrush;
            if (Application.Current.Resources.TryGetValue("CardStrokeColorDefaultBrush", out var cardStroke) && cardStroke is Brush strokeBrush)
                card.BorderBrush = strokeBrush;
            Jobs.Children.Add(card);
        }
    }

    private Task ShowJobDiagnostics(Job job) => Run(async () =>
    {
        var report = await core.Call<string>(new { method = "job_diagnostics", id = job.job_id });
        var output = new TextBlock { Text = report, IsTextSelectionEnabled = true, TextWrapping = TextWrapping.Wrap };
        var dialog = Editor(Tr("Діагностика встановлення"), new ScrollViewer { Content = output, MaxHeight = 420 }, Tr("Копіювати"));
        if (await dialog.ShowAsync() != ContentDialogResult.Primary) return;
        var data = new Windows.ApplicationModel.DataTransfer.DataPackage();
        data.SetText(report);
        Windows.ApplicationModel.DataTransfer.Clipboard.SetContent(data);
        Status.Text = Tr("Звіт скопійовано.");
    }, waitForCore: true);

    private void AddAction(StackPanel row, Job job, string action, string label)
    {
        var button = new Button { Content = label };
        button.Click += async (_, _) => await Run(async () =>
        {
            await core.Call<JsonElement>(new { method = "job", id = job.job_id, action });
            await Update();
        });
        row.Children.Add(button);
    }

    private async void Refresh(object sender, RoutedEventArgs e) => await Run(async () =>
    {
        coverId = null;
        sizeProfileId = null;
        loadedTab = null;
        logProfileId = null;
        screenshotProfile = null;
        serverViewKey = null;
        if (SelectedProfile is { } selected && Equals(Details.SelectedItem, FilesTab))
            await LoadDirectory(selected, fileProfile == selected.id ? directoryPath : "");
        await Update();
    });

    private void UpdatePlayButton(Profile? selected)
    {
        var isInstalling = selected is not null && jobs.Any(j =>
            j.instance_id == selected.id && j.status is "queued" or "running");
        var isPreparing = selected is not null && preparingProfileId == selected.id;
        var isStopping = selected is not null && stoppingProfileId == selected.id;
        PlayButton.IsEnabled = !isPreparing && !isStopping &&
            ((selected is { quarantined: false } && !isInstalling) || selected?.running == true);
        PlayButton.Content = isStopping
            ? Tr("Зупиняємо…")
            : isPreparing
                ? Tr("Підготовка…")
                : selected?.running == true
                    ? Tr("■  Зупинити")
                    : (isInstalling ? Tr("Встановлюємо…") : Tr("▶  Грати"));
    }

    private async void Play(object sender, RoutedEventArgs e)
    {
        if (SelectedProfile is not { } profile) return;
        await Run(async () =>
        {
            Status.Text = "";
            if (profile.running)
                stoppingProfileId = profile.id;
            else
                preparingProfileId = profile.id;
            UpdatePlayButton(SelectedProfile);
            try
            {
                await core.Call<JsonElement>(new { method = profile.running ? "stop" : "play", id = profile.id });
                if (preparingProfileId == profile.id) preparingProfileId = null;
                if (stoppingProfileId == profile.id) stoppingProfileId = null;
                await Update();
            }
            finally
            {
                if (preparingProfileId == profile.id) preparingProfileId = null;
                if (stoppingProfileId == profile.id) stoppingProfileId = null;
                UpdatePlayButton(SelectedProfile);
            }
        });
    }

    private async void Import(object sender, RoutedEventArgs e) => await Run(async () =>
    {
        ShowLibrary();
        var picker = new FileOpenPicker();
        picker.FileTypeFilter.Add(".mrpack");
        InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(this));
        var file = await picker.PickSingleFileAsync();
        if (file is null) return;
        if (extraPreferences?.warn_on_unknown_modpacks != false &&
            await Editor(Tr("Імпортувати модпак?"), file.Name, Tr("Імпортувати")).ShowAsync() != ContentDialogResult.Primary) return;
        await core.Call<JsonElement>(new { method = "import", path = file.Path });
        Status.Text = Tr("Модпак додано до черги.");
        await Update();
    });

    private async void Login(object sender, RoutedEventArgs e) => await Run(async () =>
    {
        var input = new TextBox { PlaceholderText = Tr("Ім’я гравця") };
        var dialog = new ContentDialog
        {
            RequestedTheme = Layout.ActualTheme,
            XamlRoot = Layout.XamlRoot, Title = Tr("Офлайн-акаунт"), Content = input,
            PrimaryButtonText = Tr("Зберегти"), CloseButtonText = Tr("Скасувати")
        };
        if (await dialog.ShowAsync() != ContentDialogResult.Primary) return;
        await core.Call<JsonElement>(new { method = "offline_login", name = input.Text });
        await RefreshAccountAvatar();
        Status.Text = Tr("Офлайн-акаунт вибрано.");
    });

    private async void MicrosoftLogin(object sender, RoutedEventArgs e) => await Run(async () =>
    {
        var url = await core.Call<string>(new { method = "begin_login" });
        var tempDataDir = Path.Combine(Path.GetTempPath(), $"GradientOAuth-{Guid.NewGuid():N}");
        var rootSize = Layout.XamlRoot.Size;
        var web = new WebView2
        {
            Width = Math.Clamp(rootSize.Width - 120, 420, 680),
            Height = Math.Clamp(rootSize.Height - 220, 420, 560),
        };
        var dialog = new ContentDialog
        {
            RequestedTheme = Layout.ActualTheme,
            XamlRoot = Layout.XamlRoot, Title = Tr("Увійти в Microsoft"), Content = web,
            CloseButtonText = Tr("Скасувати")
        };
        dialog.Resources["ContentDialogMaxWidth"] = 760d;
        dialog.Resources["ContentDialogMaxHeight"] = 720d;
        string? code = null;
        string? oauthError = null;
        web.NavigationStarting += (_, args) =>
        {
            if (!Uri.TryCreate(args.Uri, UriKind.Absolute, out var uri))
            {
                args.Cancel = true;
                return;
            }
            if (!IsAllowedOAuthUri(uri))
            {
                args.Cancel = true;
                return;
            }
            if (uri.Host != "login.live.com" || uri.AbsolutePath != "/oauth20_desktop.srf")
                return;
            args.Cancel = true;
            if (!string.IsNullOrEmpty(uri.Query))
            {
                var query = new Windows.Foundation.WwwFormUrlDecoder(uri.Query);
                code = query.FirstOrDefault(pair => pair.Name == "code")?.Value;
                if (code is null)
                {
                    oauthError = query.FirstOrDefault(pair => pair.Name == "error_description")?.Value
                        ?? query.FirstOrDefault(pair => pair.Name == "error")?.Value;
                }
            }
            dialog.Hide();
        };
        dialog.Opened += async (_, _) =>
        {
            try
            {
                var env = await Microsoft.Web.WebView2.Core.CoreWebView2Environment.CreateWithOptionsAsync(
                    null, tempDataDir, null);
                await web.EnsureCoreWebView2Async(env);
                var settings = web.CoreWebView2.Settings;
                settings.AreDevToolsEnabled = false;
                settings.AreDefaultContextMenusEnabled = false;
                settings.AreHostObjectsAllowed = false;
                settings.IsStatusBarEnabled = false;
                web.CoreWebView2.NewWindowRequested += (_, newWindowArgs) => newWindowArgs.Handled = true;
                web.Source = new Uri(url);
            }
            catch (Exception error)
            {
                oauthError = error.Message;
                dialog.Hide();
            }
        };
        try
        {
            await dialog.ShowAsync();
        }
        finally
        {
            web.Close();
            _ = DeleteDirectoryWithRetryAsync(tempDataDir);
            if (code is null) await core.Call<JsonElement>(new { method = "cancel_login" });
        }
        if (code is null)
        {
            if (!string.IsNullOrWhiteSpace(oauthError))
                Status.Text = oauthError;
            return;
        }
        await core.Call<JsonElement>(new { method = "finish_login", code });
        await RefreshAccountAvatar();
        Status.Text = Tr("Вхід у Microsoft виконано.");
    });

    private static bool IsAllowedOAuthUri(Uri uri)
    {
        if (uri.Scheme != Uri.UriSchemeHttps) return false;
        var host = uri.Host.ToLowerInvariant();
        string[] allowed =
        [
            "login.live.com", "login.microsoftonline.com", "account.live.com",
            "account.microsoft.com", "sisu.xboxlive.com", "login.microsoft.com",
            "msftauth.net", "msauth.net", "aadcdn.msftauth.net", "aadcdn.msauth.net",
            "logincdn.msauth.net", "logincdn.msftauth.net"
        ];
        return allowed.Any(domain => host == domain || host.EndsWith("." + domain, StringComparison.Ordinal));
    }

    private static void CleanupStaleOAuthDirs()
    {
        try
        {
            foreach (var dir in Directory.EnumerateDirectories(Path.GetTempPath(), "GradientOAuth-*"))
            {
                try { Directory.Delete(dir, true); }
                catch (IOException) { }
                catch (UnauthorizedAccessException) { }
            }
        }
        catch (IOException) { }
        catch (UnauthorizedAccessException) { }
    }

    private static async Task DeleteDirectoryWithRetryAsync(string path)
    {
        for (var attempt = 0; attempt < 5; attempt++)
        {
            try
            {
                if (Directory.Exists(path))
                    Directory.Delete(path, true);
                return;
            }
            catch (IOException) { }
            catch (UnauthorizedAccessException) { }
            await Task.Delay(300);
        }
    }

    private static string FormatLoaderName(string loader) =>
        loader.Equals("neoforge", StringComparison.OrdinalIgnoreCase) ? "NeoForge"
        : string.IsNullOrEmpty(loader) ? "—"
        : char.ToUpperInvariant(loader[0]) + loader[1..];

    private static string FormatPlaytime(ulong seconds)
    {
        var totalMinutes = seconds / 60;
        if (totalMinutes < 60) return Tr("{0} хв", totalMinutes);
        var hours = totalMinutes / 60;
        var mins = totalMinutes % 60;
        return Tr("{0} год {1} хв", hours, mins);
    }

    private static string FormatRelativeDate(string? raw)
    {
        if (string.IsNullOrWhiteSpace(raw)) return "—";
        var slice = raw.Length >= 10 ? raw[..10] : raw;
        if (!DateOnly.TryParseExact(slice, "yyyy-MM-dd", System.Globalization.CultureInfo.InvariantCulture,
                System.Globalization.DateTimeStyles.None, out var date))
            return raw;

        var today = DateOnly.FromDateTime(DateTime.Today);
        var days = today.DayNumber - date.DayNumber;
        if (days <= 0) return Tr("Сьогодні");
        if (days == 1) return Tr("Вчора");
        if (days == 2) return Tr("Позавчора");
        if (days < 7) return days <= 4 ? Tr("{0} дні тому", days) : Tr("{0} днів тому", days);
        if (days < 30)
        {
            var weeks = days / 7;
            return weeks == 1 ? Tr("Тиждень тому") : Tr("{0} тижні тому", weeks);
        }
        if (days < 365)
        {
            var months = days / 30;
            if (months == 1) return Tr("Місяць тому");
            return months is >= 2 and <= 4 ? Tr("{0} місяці тому", months) : Tr("{0} місяців тому", months);
        }
        var years = days / 365;
        if (years == 1) return Tr("Рік тому");
        var mod10 = years % 10;
        var mod100 = years % 100;
        return mod10 is >= 2 and <= 4 && mod100 is < 12 or > 14
            ? Tr("{0} роки тому", years)
            : Tr("{0} років тому", years);
    }

    private void OnWindowDragOver(object sender, DragEventArgs e)
    {
        if (e.DataView.Contains(Windows.ApplicationModel.DataTransfer.StandardDataFormats.StorageItems))
            e.AcceptedOperation = Windows.ApplicationModel.DataTransfer.DataPackageOperation.Copy;
    }

    private async void OnWindowDrop(object sender, DragEventArgs e)
    {
        if (!e.DataView.Contains(Windows.ApplicationModel.DataTransfer.StandardDataFormats.StorageItems)) return;
        var items = await e.DataView.GetStorageItemsAsync();
        foreach (var item in items.OfType<Windows.Storage.StorageFile>())
        {
            var ext = Path.GetExtension(item.Path).ToLowerInvariant();
            switch (ext)
            {
                case ".mrpack":
                    await ReceiveModpack(item.Path);
                    break;
                case ".jar":
                    await AddDroppedContentAsync(item.Path, "mod");
                    break;
                case ".zip":
                    await AddDroppedZipAsync(item.Path, item.Name);
                    break;
                case ".png":
                    await ApplyDroppedSkinAsync(item.Path, item.Name);
                    break;
            }
        }
    }

    private async Task AddDroppedContentAsync(string path, string kind)
    {
        if (SelectedProfile is not { running: false, quarantined: false } profile)
        {
            Status.Text = Tr("Виберіть зупинений профіль, щоб додати файл.");
            return;
        }
        await Run(() => ApplyProfileChange(new { method = "add_content", id = profile.id, path, kind },
            Tr("Файл додано до профілю.")), waitForCore: true);
    }

    private async Task AddDroppedZipAsync(string path, string fileName)
    {
        if (SelectedProfile is not { running: false, quarantined: false } profile)
        {
            Status.Text = Tr("Виберіть зупинений профіль, щоб додати файл.");
            return;
        }
        await Run(async () =>
        {
            var picker = new ComboBox
            {
                Header = Tr("Тип контенту для {0}", fileName),
                ItemsSource = new[]
                {
                    new KeyValuePair<string, string>("resourcepack", Tr("Пакет ресурсів")),
                    new KeyValuePair<string, string>("shaderpack", Tr("Шейдер")),
                    new KeyValuePair<string, string>("datapack", Tr("Пакет даних")),
                },
                DisplayMemberPath = "Value",
                SelectedIndex = 0,
                HorizontalAlignment = HorizontalAlignment.Stretch
            };
            if (await Editor(Tr("Додати .zip у профіль"), picker, Tr("Додати")).ShowAsync() != ContentDialogResult.Primary)
                return;
            if (picker.SelectedItem is KeyValuePair<string, string> selected)
                await ApplyProfileChange(new { method = "add_content", id = profile.id, path, kind = selected.Key },
                    Tr("Файл додано до профілю."));
        }, waitForCore: true);
    }

    private async Task ApplyDroppedSkinAsync(string path, string fileName) => await Run(async () =>
    {
        var model = new ComboBox { Header = Tr("Модель"), ItemsSource = new[] { Tr("Класична"), Tr("Тонкі руки") }, SelectedIndex = 0 };
        var panel = new StackPanel { Spacing = 10 };
        panel.Children.Add(new TextBlock { Text = fileName, TextWrapping = TextWrapping.Wrap });
        panel.Children.Add(model);
        if (await Editor(Tr("Застосувати скін?"), panel, Tr("Застосувати")).ShowAsync() != ContentDialogResult.Primary)
            return;
        var variant = model.SelectedIndex == 1 ? "slim" : "classic";
        await core.Call<JsonElement>(new { method = "upload_skin", path, variant });
        await RefreshAccountAvatar();
        Status.Text = Tr("Скін Minecraft застосовано.");
    }, waitForCore: true);

    private async void OpenCommandPalette(Microsoft.UI.Xaml.Input.KeyboardAccelerator sender, Microsoft.UI.Xaml.Input.KeyboardAcceleratorInvokedEventArgs args)
    {
        args.Handled = true;
        await ShowCommandPaletteAsync();
    }

    private async Task ShowCommandPaletteAsync()
    {
        string? clipboardIp = null;
        try
        {
            var data = Windows.ApplicationModel.DataTransfer.Clipboard.GetContent();
            if (data.Contains(Windows.ApplicationModel.DataTransfer.StandardDataFormats.Text))
            {
                var text = (await data.GetTextAsync()).Trim();
                if (LooksLikeServerAddress(text)) clipboardIp = text;
            }
        }
        catch { }

        var defaultProfile = SelectedProfile ?? library.FirstOrDefault(p => !p.running && !p.quarantined) ?? library.FirstOrDefault();
        var searchBox = new TextBox { PlaceholderText = Tr("Пошук профілів, світів, серверів або введіть IP…") };
        var results = new ListView { MaxHeight = 280, SelectionMode = ListViewSelectionMode.Single };
        var dialog = new ContentDialog
        {
            Title = Tr("Командна палітра"),
            CloseButtonText = Tr("Закрити"),
            XamlRoot = Content.XamlRoot,
        };
        var actions = new List<Func<Task>>();
        void Rebuild(string query)
        {
            var q = query.Trim();
            var items = new List<string>();
            actions.Clear();
            if (defaultProfile is { running: false, quarantined: false })
            {
                var addr = LooksLikeServerAddress(q) ? q : clipboardIp;
                if (!string.IsNullOrEmpty(addr))
                {
                    items.Add(LooksLikeServerAddress(q)
                        ? Tr("Приєднатися до {0}", addr) + $" ({defaultProfile.name})"
                        : Tr("Вставити й підключитись: {0}", addr) + $" ({defaultProfile.name})");
                    actions.Add(() => ApplyProfileChange(new { method = "join_server_address", id = defaultProfile.id, address = addr }, Tr("Запускаємо Minecraft…")));
                }
            }
            foreach (var p in library.Where(p => string.IsNullOrEmpty(q) || p.name.Contains(q, StringComparison.OrdinalIgnoreCase)).Take(8))
            {
                items.Add($"{p.name} · {p.loader} {p.version}");
                var target = p;
                actions.Add(() => OpenProfileDetails(target));
            }
            items.Add(Tr("Відкрити Каталог"));
            actions.Add(() => { ShowDiscoverPage(); return Task.CompletedTask; });
            results.ItemsSource = items;
            if (items.Count > 0) results.SelectedIndex = 0;
        }
        searchBox.TextChanged += (_, _) => Rebuild(searchBox.Text);
        results.DoubleTapped += async (_, _) =>
        {
            var idx = results.SelectedIndex;
            if (idx >= 0 && idx < actions.Count)
            {
                dialog.Hide();
                await actions[idx]();
            }
        };
        dialog.PrimaryButtonText = Tr("Виконати");
        Rebuild("");
        var panel = new StackPanel { Spacing = 10, MinWidth = 460 };
        panel.Children.Add(searchBox);
        panel.Children.Add(results);
        dialog.Content = panel;
        if (await dialog.ShowAsync() == ContentDialogResult.Primary)
        {
            var idx = results.SelectedIndex;
            if (idx >= 0 && idx < actions.Count)
                await actions[idx]();
        }
    }

    private static bool LooksLikeServerAddress(string value)
    {
        if (string.IsNullOrWhiteSpace(value) || value.Length > 253 || value.Contains("://") || value.Contains('/') || value.Any(char.IsWhiteSpace))
            return false;
        var host = value.Split(':', 2)[0];
        if (host.Equals("localhost", StringComparison.OrdinalIgnoreCase)) return true;
        return host.Contains('.') && !host.StartsWith('.') && !host.EndsWith('.') &&
               host.All(ch => char.IsLetterOrDigit(ch) || ch is '.' or '-');
    }
}
