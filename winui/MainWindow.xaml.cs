using System.Globalization;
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
    public sealed record Profile(string id, string name, string version, string loader, string? last_played, bool running, bool quarantined, string? icon, ulong play_seconds = 0, bool is_modpack = false, long? last_played_at = null)
    {
        public bool ShowPlayTime { get; init; }
        public string GameLabel => $"{FormatLoaderName(loader)} {version}";
        public string PlayTimeLabel => play_seconds == 0 ? Tr("Ще не запускали") : FormatPlaytime(play_seconds);
        public Visibility PlayTimeVisibility => ShowPlayTime ? Visibility.Visible : Visibility.Collapsed;
        public string SummaryLabel => ShowPlayTime && play_seconds > 0 ? $"{GameLabel} · {PlayTimeLabel}" : GameLabel;
        public Visibility RunningVisibility => running ? Visibility.Visible : Visibility.Collapsed;
        public Visibility QuarantinedVisibility => quarantined && !running ? Visibility.Visible : Visibility.Collapsed;
        public string Initials => ProfileInitials(name);
        public SolidColorBrush TileBrush => ProfileTileBrush(id);
        public BitmapImage? IconSource => GetCachedProfileIcon(icon);
        public Visibility PlaceholderVisibility => IconSource is null ? Visibility.Visible : Visibility.Collapsed;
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
    // Без іконки профілі розрізняються літерами й кольором, сталим для кожного профілю.
    private static readonly Windows.UI.Color[] ProfileTileColors =
    [
        Windows.UI.Color.FromArgb(255, 46, 125, 110), Windows.UI.Color.FromArgb(255, 63, 101, 176), Windows.UI.Color.FromArgb(255, 142, 78, 160),
        Windows.UI.Color.FromArgb(255, 176, 84, 62), Windows.UI.Color.FromArgb(255, 74, 124, 58), Windows.UI.Color.FromArgb(255, 158, 104, 30),
        Windows.UI.Color.FromArgb(255, 176, 66, 108), Windows.UI.Color.FromArgb(255, 88, 94, 142),
    ];

    private static SolidColorBrush ProfileTileBrush(string id) =>
        new(ProfileTileColors[id.Aggregate(0, (hash, symbol) => (hash * 31 + symbol) & 0xFFFFFF) % ProfileTileColors.Length]);

    private static string ProfileInitials(string name)
    {
        var letters = name.Split(' ', StringSplitOptions.RemoveEmptyEntries)
            .Select(word => word.FirstOrDefault(char.IsLetterOrDigit)).Where(symbol => symbol != default).Take(2).ToArray();
        return letters.Length == 0 ? "?" : new string(letters).ToUpper(CultureInfo.CurrentCulture);
    }

    // Як у Провіднику: «Профіль 3» стоїть перед «Профіль 30».
    private sealed class NaturalComparer : IComparer<string>
    {
        public static readonly NaturalComparer Instance = new();

        [System.Runtime.InteropServices.DllImport("shlwapi.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode, ExactSpelling = true)]
        private static extern int StrCmpLogicalW(string left, string right);

        public int Compare(string? left, string? right) => StrCmpLogicalW(left ?? "", right ?? "");
    }

    public sealed record Job(string job_id, string? instance_id, string status, string phase,
        bool paused, bool can_pause, bool can_cancel, double? progress, string? error);

    private readonly CoreClient core = new();
    private TrayIcon? trayIcon;
    private CancellationTokenSource? libraryDebounceCts;
    private CancellationTokenSource? logDebounceCts;
    private bool liveLogRefreshPending;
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
    private readonly SemaphoreSlim dialogGate = new(1, 1);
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
        BehaviorSection.Expanding += async (_, _) =>
        {
            try { await LoadBehaviorSettings(); }
            catch (Exception error) { Program.WriteCrashLog("BehaviorSection.Expanding", error); }
        };
        AdvancedLaunchSection.Expanding += async (_, _) =>
        {
            try { await LoadAdvancedLaunchSettings(); }
            catch (Exception error) { Program.WriteCrashLog("AdvancedLaunchSection.Expanding", error); }
        };
        StorageSection.Expanding += async (_, _) =>
        {
            try { await LoadStorageSettings(); }
            catch (Exception error) { Program.WriteCrashLog("StorageSection.Expanding", error); }
        };
        Status.RegisterPropertyChangedCallback(TextBlock.TextProperty, (_, _) =>
        {
            SyncStatusBanners();
            RefreshCopyDetails();
        });
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(WindowTitleBar);
        InitializeAppearance();
        AppWindow.TitleBar.PreferredHeightOption = Microsoft.UI.Windowing.TitleBarHeightOption.Tall;
        WindowTitleBar.SizeChanged += (_, _) => UpdateTitleBar();
        BackButton.RegisterPropertyChangedCallback(UIElement.VisibilityProperty, (_, _) => UpdateTitleBar());
        OfflineBadge.RegisterPropertyChangedCallback(UIElement.VisibilityProperty, (_, _) => UpdateTitleBar());
        // Видимість змінюється раніше, ніж позначка отримує розмір, тож місце для неї рахуємо і після розкладки.
        OfflineBadge.SizeChanged += (_, _) => UpdateTitleBar();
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
        if (AppWindow.Presenter is Microsoft.UI.Windowing.OverlappedPresenter presenter)
        {
            presenter.PreferredMinimumWidth = 860;
            presenter.PreferredMinimumHeight = 600;
        }
        core.EventReceived += OnCoreEvent;
        AppWindow.Closing += (sender, args) =>
        {
            if (!forceClose && HasActiveWork)
            {
                args.Cancel = true;
                closeWhenIdle = true;
                AppWindow.Hide();
                trayIcon?.Show();
                _ = FlushSettingsAsync();
            }
            else if (!forceClose && (pendingProfileSettings is not null || autoSaves.Any(save => save.Pending)))
            {
                args.Cancel = true;
                _ = SaveProfileSettingsAndCloseAsync();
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
            logSearchDebounceCts?.Cancel();
            logSearchDebounceCts?.Dispose();
            appToastCts?.Cancel();
            appToastCts?.Dispose();
            skinToastCts?.Cancel();
            skinToastCts?.Dispose();
            profileSettingsSaveTimer?.Stop();
            foreach (var save in autoSaves) save.Cancel();
            ProfileIconCache.Clear();
            if (!busy) core.Dispose();
        };
    }

    private async void Start(object sender, RoutedEventArgs e)
    {
        Layout.Loaded -= Start;
        UpdateTitleBar();
        _ = Task.Run(CleanupStaleOAuthDirs);
        _ = CheckUpdateOnStartupAsync();
        await Run(async () =>
        {
            try { ApplyPreferences(await PreferenceCall<NativePreferences>(new { action = "read" })); }
            catch (IOException) { }
            await Update();
        }, waitForCore: true);
        StartupProgress.Visibility = Visibility.Collapsed;
        started.TrySetResult();
        _ = RefreshAccountAvatarBackgroundAsync();
        _ = LoadQuickPlayBackgroundAsync();
        _ = RefreshNetworkStatusBackgroundAsync();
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
        < 1024 => $"{bytes} {Tr("Б")}",
        < 1024 * 1024 => $"{bytes / 1024.0:0.#} {Tr("КБ")}",
        < 1024UL * 1024 * 1024 => $"{bytes / (1024.0 * 1024.0):0.#} {Tr("МБ")}",
        _ => $"{bytes / (1024.0 * 1024.0 * 1024.0):0.##} {Tr("ГБ")}",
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
        catch (CoreLockedException locked)
        {
            if (!closed)
                ShowCoreLockedBanner(locked.Message);
        }
        catch (Exception error)
        {
            if (!closed && string.IsNullOrEmpty(Status.Text))
            {
                nextStatusSeverity = InfoBarSeverity.Error;
                Status.Text = error.Message;
            }
        }
    }

    private async Task LoadQuickPlayBackgroundAsync()
    {
        if (closed) return;
        try { await LoadQuickPlay(); }
        catch (CoreLockedException locked)
        {
            if (!closed)
                ShowCoreLockedBanner(locked.Message);
        }
        catch (Exception error)
        {
            if (!closed && string.IsNullOrEmpty(Status.Text))
            {
                nextStatusSeverity = InfoBarSeverity.Error;
                Status.Text = error.Message;
            }
        }
    }

    private InfoBarSeverity nextStatusSeverity = InfoBarSeverity.Informational;

    private void SyncStatusBanners()
    {
        var text = Status.Text;
        if (string.IsNullOrWhiteSpace(text))
        {
            nextStatusSeverity = InfoBarSeverity.Informational;
            LibraryStatusBanner.IsOpen = false;
            LibraryStatusBanner.Visibility = Visibility.Collapsed;
            ProfileStatusBanner.IsOpen = false;
            ProfileStatusBanner.Visibility = Visibility.Collapsed;
            return;
        }

        var severity = nextStatusSeverity;
        nextStatusSeverity = InfoBarSeverity.Informational;
        if (severity == InfoBarSeverity.Informational && (
            text.Contains("error", StringComparison.OrdinalIgnoreCase)
            || text.Contains("помилк", StringComparison.OrdinalIgnoreCase)
            || text.Contains("не вдалося", StringComparison.OrdinalIgnoreCase)
            || text.Contains("HTTP status", StringComparison.OrdinalIgnoreCase)
            || text.Contains("Invalid", StringComparison.OrdinalIgnoreCase)))
        {
            severity = InfoBarSeverity.Error;
        }

        // Банери є лише в бібліотеці та профілі. Деінде те саме повідомлення показує сповіщення,
        // а сам статус очищується, щоб не з'явитися пізніше на сторінці, якої він не стосується.
        var bannerVisible = LibraryHome.Visibility == Visibility.Visible || LibraryPage.Visibility == Visibility.Visible;
        if (!bannerVisible)
        {
            ShowAppToast(text, severity);
            Status.Text = "";
            return;
        }
        // Прокручений профіль ховає банер над верхнім краєм.
        if (severity == InfoBarSeverity.Error && LibraryPage.Visibility == Visibility.Visible && LibraryPage.VerticalOffset > 400)
            ShowAppToast(text, severity);

        var title = severity == InfoBarSeverity.Error ? Tr("Помилка") : "";
        foreach (var banner in new[] { LibraryStatusBanner, ProfileStatusBanner })
        {
            banner.Severity = severity;
            banner.Title = title;
            banner.Message = text;
            banner.Visibility = Visibility.Visible;
            banner.IsOpen = true;
        }
    }

    private void StatusBannerClosed(InfoBar sender, InfoBarClosedEventArgs args)
    {
        if (!string.IsNullOrEmpty(Status.Text))
            Status.Text = "";
        else
            SyncStatusBanners();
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
            GlobalDownloadProgressRing.IsActive = false;
            GlobalDownloadBar.Visibility = Visibility.Collapsed;
            return;
        }

        globalDownloadProfileId = active.instance_id;
        var targetName = active.instance_id is { } id
            ? library.FirstOrDefault(p => p.id == id)?.name ?? Tr("Модпак")
            : Tr("Модпак");
        GlobalDownloadTitle.Text = Tr("Завантаження: {0}", targetName);
        var phase = InstallLabel(active.phase);
        if (active.progress is double p && double.IsFinite(p))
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
        GlobalDownloadProgressRing.IsActive = true;
        GlobalDownloadBar.Visibility = Visibility.Visible;
    }

    private async void OpenGlobalDownloadProfile(object sender, RoutedEventArgs e)
    {
        try
        {
            if (globalDownloadProfileId is { } id && library.FirstOrDefault(p => p.id == id) is { } profile)
                await OpenProfileDetails(profile);
        }
        catch (Exception ex)
        {
            Program.WriteCrashLog("OpenGlobalDownloadProfile", ex);
            ShowAppToast(ex.Message, InfoBarSeverity.Error);
        }
    }

    private void OnWindowPointerPressed(object sender, Microsoft.UI.Xaml.Input.PointerRoutedEventArgs e)
    {
        if (e.GetCurrentPoint(Layout).Properties.IsXButton1Pressed && LibraryHome.Visibility != Visibility.Visible)
        {
            e.Handled = true;
            BackToLibrary(this, new RoutedEventArgs());
        }
    }

    private void OnCoreEvent(JsonElement ev)
    {
        if (closed) return;
        var clone = ev.Clone();
        DispatcherQueue.TryEnqueue(() =>
        {
            try { HandleCoreEvent(clone); }
            catch (Exception error) { Program.WriteCrashLog("HandleCoreEvent", error); }
        });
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
                            ? library.FirstOrDefault(p => p.id == id)?.name ?? Tr("Завдання встановлення")
                            : Tr("Модпак");
                        if (incoming.status == "succeeded")
                        {
                            ShowAppToast(Tr("Встановлення завершено."));
                            if (!AppWindow.IsVisible)
                                trayIcon?.ShowNotification(targetName, Tr("Встановлення завершено."));
                        }
                        else if (incoming.status == "failed")
                        {
                            var errMsg = FriendlyInstallError(incoming.error);
                            ShowAppToast(errMsg, InfoBarSeverity.Error);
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

    // Оновлює лог не частіше ніж раз на 150 мс. Нові події не відкладають уже заплановане
    // оновлення: інакше лог завмирав би, поки гра пише без пауз.
    private void ScheduleLiveLogRefresh()
    {
        if (liveLogRefreshPending) return;
        liveLogRefreshPending = true;
        logDebounceCts ??= new CancellationTokenSource();
        _ = DebounceAsync(150, logDebounceCts.Token, async () =>
        {
            liveLogRefreshPending = false;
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
            if (extraPreferences?.warn_on_unknown_modpacks == false || await ShowDialogAsync(dialog) == ContentDialogResult.Primary)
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
        catch (CoreLockedException locked)
        {
            Status.Text = "";
            ShowCoreLockedBanner(locked.Message);
        }
        catch (Exception error)
        {
            nextStatusSeverity = InfoBarSeverity.Error;
            Status.Text = error.Message;
        }
        finally
        {
            busy = false;
            if (closed) core.Dispose();
            coreOperation.Release();
        }
    }

    private readonly HashSet<string> activeActions = [];

    // Дія користувача чекає на ядро, а не губиться. Повторний клік по тій самій дії,
    // поки вона чекає або виконується, ігнорується. Без waitForCore дія йде паралельно:
    // ядро обробляє запити одночасно, тож пауза чи зупинка не чекають на довгу операцію.
    private async Task RunAction(string key, Func<Task> action, bool waitForCore = true)
    {
        if (closed || !activeActions.Add(key)) return;
        try
        {
            if (waitForCore) await Run(action, waitForCore: true);
            else await action();
        }
        catch (Exception error) when (!waitForCore)
        {
            if (closed) return;
            if (error is CoreLockedException locked) ShowCoreLockedBanner(locked.Message);
            else ShowAppToast(error.Message, InfoBarSeverity.Error);
        }
        finally { activeActions.Remove(key); }
    }

    private void ShowCoreLockedBanner(string message)
    {
        CoreStatusBanner.Message = message;
        CoreStatusRetryButton.IsEnabled = true;
        CoreStatusBanner.Visibility = Visibility.Visible;
        CoreStatusBanner.IsOpen = true;
    }

    private void HideCoreLockedBanner()
    {
        CoreStatusBanner.IsOpen = false;
        CoreStatusBanner.Visibility = Visibility.Collapsed;
    }

    private void CoreStatusBannerClosed(InfoBar sender, InfoBarClosedEventArgs args)
    {
        CoreStatusBanner.Visibility = Visibility.Collapsed;
    }

    private async void RetryCoreConnectionClick(object sender, RoutedEventArgs e)
    {
        CoreStatusRetryButton.IsEnabled = false;
        try
        {
            await Run(Update, waitForCore: true);
            if (!CoreStatusBanner.IsOpen)
            {
                _ = RefreshAccountAvatarBackgroundAsync();
                _ = LoadQuickPlayBackgroundAsync();
                _ = RefreshNetworkStatusBackgroundAsync();
            }
        }
        finally
        {
            if (!closed)
                CoreStatusRetryButton.IsEnabled = true;
        }
    }

    private async Task Update()
    {
        var next = await core.Call<Profile[]>(new { method = "library" });
        HideCoreLockedBanner();
        var libraryChanged = !libraryLoaded || !library.SequenceEqual(next);
        if (libraryChanged)
        {
            ObserveGameWindows(next);
            library = next;
            libraryLoaded = true;
            FilterProfiles();
        }
        await LoadSelected();
        var queue = await core.Call<Job[]>(new { method = "queue" });
        if (libraryChanged || !jobs.SequenceEqual(queue) || Jobs.Children.Count == 0)
        {
            jobs = queue;
            DrawJobs();
        }
        // Кінець гри не змінює чергу, але лаунчер у треї має закритися й тоді.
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

    // Доки бібліотеку не завантажено, «порожня» означала б неправду.
    private bool libraryLoaded;
    private string libraryViewMode = "grid";

    private void FilterProfiles()
    {
        var ordered = library.OrderBy(p => p.name, NaturalComparer.Instance).ToArray();
        var query = Search.Text.Trim();
        var loaderFilter = (LibraryLoaderFilter.SelectedItem as ComboBoxItem)?.Tag as string ?? "all";
        var sortTag = (LibrarySort.SelectedItem as ComboBoxItem)?.Tag as string ?? "name_asc";

        var matching = library.Where(p =>
        {
            if (!string.IsNullOrEmpty(query) &&
                !p.name.Contains(query, StringComparison.CurrentCultureIgnoreCase) &&
                !p.version.Contains(query, StringComparison.CurrentCultureIgnoreCase) &&
                !p.loader.Contains(query, StringComparison.CurrentCultureIgnoreCase))
                return false;

            return loaderFilter switch
            {
                "all" => true,
                "modpack" => p.is_modpack,
                _ => string.Equals(p.loader, loaderFilter, StringComparison.OrdinalIgnoreCase),
            };
        });

        var sorted = sortTag switch
        {
            "name_desc" => matching.OrderByDescending(p => p.name, NaturalComparer.Instance),
            "last_played" => matching.OrderByDescending(p => p.last_played_at ?? 0)
                .ThenBy(p => p.name, NaturalComparer.Instance),
            "playtime" => matching.OrderByDescending(p => p.play_seconds)
                .ThenBy(p => p.name, NaturalComparer.Instance),
            _ => matching.OrderBy(p => p.name, NaturalComparer.Instance),
        };

        var cards = sorted.Select(profile => profile with { ShowPlayTime = extraPreferences?.show_play_time == true }).ToArray();
        LibraryCards.ItemsSource = cards;
        CompactLibrary.ItemsSource = cards;
        LibraryTiles.ItemsSource = cards;
        LibraryCountText.Text = Tr("Знайдено профілів: {0}", cards.Length);
        UpdateLibraryEmptyState(cards.Length);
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
                    // Довга назва має закінчуватися «…», а не обрізатися краєм панелі.
                    Content = new TextBlock { Text = profile.name, TextTrimming = TextTrimming.CharacterEllipsis, TextWrapping = TextWrapping.NoWrap },
                    Tag = profile.id,
                    Icon = profile.IconSource is { } image
                        ? new ImageIcon { Source = image, Width = 26, Height = 26 }
                        : new FontIcon
                        {
                            Glyph = profile.Initials, FontFamily = new FontFamily("Segoe UI Variable, Segoe UI"),
                            FontWeight = FontWeights.Bold
                        },
                };
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(item, profile.name);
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
        // Поле стоїть у заголовку на всіх сторінках, а результати видно лише в бібліотеці.
        if (e.Reason == AutoSuggestionBoxTextChangeReason.UserInput && sender.Text.Trim().Length > 0 &&
            LibraryHome.Visibility != Visibility.Visible)
            ShowLibrary();
    }

    private void UpdateLibraryEmptyState(int found)
    {
        LibraryEmptyState.Visibility = libraryLoaded && found == 0 ? Visibility.Visible : Visibility.Collapsed;
        var empty = library.Length == 0;
        LibraryEmptyIcon.Glyph = empty ? "\uE8F1" : "\uE721";
        LibraryEmptyTitle.Text = Tr(empty ? "Бібліотека порожня" : "Нічого не знайдено");
        LibraryEmptyDescription.Text = Tr(empty
            ? "Створіть новий профіль Minecraft або імпортуйте модпак .mrpack."
            : "Спробуйте змінити пошуковий запит або фільтри.");
        LibraryEmptyAction.Content = Tr(empty ? "Додати профіль" : "Скинути фільтри");
    }

    private async void LibraryEmptyActionClick(object sender, RoutedEventArgs e)
    {
        try
        {
            if (library.Length == 0)
            {
                await ShowAddProfileDialogAsync();
                return;
            }
            Search.Text = "";
            LibraryLoaderFilter.SelectedIndex = 0;
            FilterProfiles();
        }
        catch (Exception ex)
        {
            Program.WriteCrashLog("LibraryEmptyAction", ex);
            ShowAppToast(ex.Message, InfoBarSeverity.Error);
        }
    }

    private void LibraryFilterOrSortChanged(object sender, SelectionChangedEventArgs e)
    {
        if (!ready) return;
        FilterProfiles();
        var next = appearance with
        {
            LibraryFilter = (LibraryLoaderFilter.SelectedItem as ComboBoxItem)?.Tag as string ?? "all",
            LibrarySort = (LibrarySort.SelectedItem as ComboBoxItem)?.Tag as string ?? "name_asc",
        };
        if (next == appearance) return;
        appearance = next;
        try { appearance.Save(); }
        catch { }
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
            ContentGrid.Children.Clear();
            ContentCountText.Text = "";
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
            ApplyResourceStyle(emptyCard, "DynamicCardBorderStyle");
            Jobs.Children.Add(emptyCard);
            return;
        }

        foreach (var job in jobs)
        {
            var targetName = job.instance_id is { } instanceId
                ? library.FirstOrDefault(p => p.id == instanceId)?.name ?? Tr("Завдання встановлення")
                : Tr("Модпак");
            var statusLabel = InstallLabel(job.status);
            var phaseLabel = InstallLabel(job.phase);
            var failed = job.status is "failed" or "interrupted";
            var showPhase = job.status is not ("succeeded" or "canceled")
                && !failed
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
            ApplyResourceStyle(iconBox, "DynamicSubtleBorderStyle");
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
            if (job.status is "queued" or "running" && job.progress is double progress && double.IsFinite(progress))
                content.Children.Add(new ProgressBar { Maximum = 1, Value = Math.Clamp(progress, 0.0, 1.0) });
            if (job.error is { } error)
            {
                var summary = new TextBlock { Text = FriendlyInstallError(error), TextWrapping = TextWrapping.Wrap };
                ApplyResourceStyle(summary, "DynamicCriticalTextStyle");
                content.Children.Add(summary);
                content.Children.Add(new TextBlock
                {
                    Text = error, TextWrapping = TextWrapping.Wrap, FontSize = 12, Opacity = 0.72,
                    FontFamily = new FontFamily("Consolas"), IsTextSelectionEnabled = true
                });
            }

            var card = new Border
            {
                BorderThickness = new Thickness(1),
                CornerRadius = new CornerRadius(8),
                Padding = new Thickness(14, 12, 14, 12),
                Child = content
            };
            ApplyResourceStyle(card, "DynamicCardBorderStyle");
            Jobs.Children.Add(card);
        }
    }

    private async Task<ContentDialogResult> ShowDialogAsync(ContentDialog dialog)
    {
        await dialogGate.WaitAsync();
        try
        {
            dialog.RequestedTheme = Layout.ActualTheme;
            dialog.XamlRoot ??= Layout.XamlRoot;
            return await dialog.ShowAsync();
        }
        finally
        {
            dialogGate.Release();
        }
    }

    private Task ShowJobDiagnostics(Job job) => Run(async () =>
    {
        var report = await core.Call<string>(new { method = "job_diagnostics", id = job.job_id });
        var output = new TextBlock { Text = report, IsTextSelectionEnabled = true, TextWrapping = TextWrapping.Wrap };
        var dialog = Editor(Tr("Діагностика встановлення"), new ScrollViewer { Content = output, MaxHeight = 420 }, Tr("Копіювати"));
        if (await ShowDialogAsync(dialog) != ContentDialogResult.Primary) return;
        var data = new Windows.ApplicationModel.DataTransfer.DataPackage();
        data.SetText(report);
        Windows.ApplicationModel.DataTransfer.Clipboard.SetContent(data);
        Status.Text = Tr("Звіт скопійовано.");
    }, waitForCore: true);

    private void AddAction(StackPanel row, Job job, string action, string label)
    {
        var button = new Button { Content = label };
        button.Click += async (_, _) => await RunAction($"job/{job.job_id}/{action}", async () =>
        {
            await core.Call<JsonElement>(new { method = "job", id = job.job_id, action });
            if (!closed) ScheduleLibraryRefresh();
        }, waitForCore: false);
        row.Children.Add(button);
    }

    private async void Refresh(object sender, RoutedEventArgs e) => await RunAction("refresh", async () =>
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
        if (SelectedProfile is { } profile) await ToggleGameAsync(profile);
    }

    private async Task ToggleGameAsync(Profile profile)
    {
        // Стан кнопки змінюється одразу, навіть якщо запуск чекає на іншу операцію ядра.
        if (preparingProfileId == profile.id || stoppingProfileId == profile.id) return;
        Status.Text = "";
        var stop = profile.running;
        if (stop) stoppingProfileId = profile.id;
        else preparingProfileId = profile.id;
        UpdatePlayButton(SelectedProfile);
        try
        {
            await RunAction($"{(stop ? "stop" : "play")}/{profile.id}", async () =>
            {
                await core.Call<JsonElement>(new { method = stop ? "stop" : "play", id = profile.id });
                if (closed) return;
                if (stop)
                {
                    ScheduleLibraryRefresh();
                    return;
                }
                if (preparingProfileId == profile.id) preparingProfileId = null;
                await Update();
            }, waitForCore: !stop);
        }
        finally
        {
            if (!stop && preparingProfileId == profile.id) preparingProfileId = null;
            if (stop && stoppingProfileId == profile.id) stoppingProfileId = null;
            if (!closed) UpdatePlayButton(SelectedProfile);
        }
    }

    private async void Import(object sender, RoutedEventArgs e)
    {
        try
        {
            ShowLibrary();
            var picker = new FileOpenPicker();
            picker.FileTypeFilter.Add(".mrpack");
            InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(this));
            var file = await picker.PickSingleFileAsync();
            if (file is null) return;
            if (extraPreferences?.warn_on_unknown_modpacks != false &&
                await ShowDialogAsync(Editor(Tr("Імпортувати модпак?"), file.Name, Tr("Імпортувати"))) != ContentDialogResult.Primary) return;
            await Run(async () =>
            {
                await core.Call<JsonElement>(new { method = "import", path = file.Path });
                Status.Text = Tr("Модпак додано до черги.");
                ShowAppToast(Tr("Модпак додано до черги."));
                await Update();
            }, waitForCore: true);
        }
        catch (Exception error)
        {
            Program.WriteCrashLog("Import", error);
            ShowAppToast(error.Message, InfoBarSeverity.Error);
        }
    }

    private async void Login(object sender, RoutedEventArgs e)
    {
        try
        {
            var input = new TextBox { PlaceholderText = Tr("Ім’я гравця") };
            var dialog = new ContentDialog
            {
                RequestedTheme = Layout.ActualTheme,
                XamlRoot = Layout.XamlRoot, Title = Tr("Офлайн-акаунт"), Content = input,
                PrimaryButtonText = Tr("Зберегти"), CloseButtonText = Tr("Скасувати"),
                DefaultButton = ContentDialogButton.Primary,
                IsPrimaryButtonEnabled = false
            };
            input.TextChanged += (_, _) => dialog.IsPrimaryButtonEnabled = !string.IsNullOrWhiteSpace(input.Text);
            if (await ShowDialogAsync(dialog) != ContentDialogResult.Primary) return;
            await Run(async () =>
            {
                await core.Call<JsonElement>(new { method = "offline_login", name = input.Text });
                await RefreshAccountAvatar();
                Status.Text = Tr("Офлайн-акаунт вибрано.");
                ShowAppToast(Tr("Офлайн-акаунт вибрано."));
            }, waitForCore: true);
        }
        catch (Exception error)
        {
            Program.WriteCrashLog("Login", error);
            ShowAppToast(error.Message, InfoBarSeverity.Error);
        }
    }

    private async void MicrosoftLogin(object sender, RoutedEventArgs e)
    {
        try
        {
            string? url = null;
            await Run(async () =>
            {
                url = await core.Call<string>(new { method = "begin_login" });
            }, waitForCore: true);
            if (string.IsNullOrEmpty(url)) return;

            var oauthRoot = Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                "GradientNative", "OAuthTemp");
            Directory.CreateDirectory(oauthRoot);
            var tempDataDir = Path.Combine(oauthRoot, $"GradientOAuth-{Guid.NewGuid():N}");
            var rootSize = Layout.XamlRoot.Size;
            var web = new WebView2
            {
                Width = Math.Clamp(rootSize.Width - 120, 420, 680),
                Height = Math.Clamp(rootSize.Height - 220, 420, 560),
            };
            var loadingRing = new ProgressRing
            {
                IsActive = true,
                Width = 36,
                Height = 36,
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center
            };
            var webHost = new Grid();
            webHost.Children.Add(web);
            webHost.Children.Add(loadingRing);
            var dialog = new ContentDialog
            {
                RequestedTheme = Layout.ActualTheme,
                XamlRoot = Layout.XamlRoot, Title = Tr("Увійти в Microsoft"), Content = webHost,
                CloseButtonText = Tr("Скасувати")
            };
            dialog.Resources["ContentDialogMaxWidth"] = 760d;
            dialog.Resources["ContentDialogMaxHeight"] = 720d;
            string? code = null;
            string? oauthError = null;
            web.NavigationCompleted += (_, _) => loadingRing.IsActive = false;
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
                    loadingRing.IsActive = false;
                    oauthError = error.Message;
                    dialog.Hide();
                }
            };
            try
            {
                await ShowDialogAsync(dialog);
            }
            finally
            {
                loadingRing.IsActive = false;
                try { web.CoreWebView2?.CookieManager.DeleteAllCookies(); } catch { }
                web.Close();
                _ = DeleteDirectoryWithRetryAsync(tempDataDir);
                if (code is null)
                {
                    await Run(async () =>
                    {
                        await core.Call<JsonElement>(new { method = "cancel_login" });
                    }, waitForCore: true);
                }
            }
            if (code is null)
            {
                if (!string.IsNullOrWhiteSpace(oauthError))
                    ShowAppToast(oauthError, InfoBarSeverity.Error);
                return;
            }
            await Run(async () =>
            {
                await core.Call<JsonElement>(new { method = "finish_login", code });
                await RefreshAccountAvatar();
                Status.Text = Tr("Вхід у Microsoft виконано.");
                ShowAppToast(Tr("Вхід у Microsoft виконано."));
            }, waitForCore: true);
        }
        catch (Exception error)
        {
            Program.WriteCrashLog("MicrosoftLogin", error);
            ShowAppToast(error.Message, InfoBarSeverity.Error);
        }
    }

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
        var oauthRoot = Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
            "GradientNative", "OAuthTemp");
        foreach (var root in new[] { oauthRoot, Path.GetTempPath() })
        {
            if (!Directory.Exists(root)) continue;
            try
            {
                foreach (var dir in Directory.EnumerateDirectories(root, "GradientOAuth-*"))
                {
                    try { Directory.Delete(dir, true); }
                    catch (IOException) { }
                    catch (UnauthorizedAccessException) { }
                }
            }
            catch (IOException) { }
            catch (UnauthorizedAccessException) { }
        }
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
        loader.Equals("horizon", StringComparison.OrdinalIgnoreCase) ? "Horizon (Rust)"
        : loader.Equals("neoforge", StringComparison.OrdinalIgnoreCase) ? "NeoForge"
        : string.IsNullOrEmpty(loader) ? "—"
        : char.ToUpperInvariant(loader[0]) + loader[1..];

    // Ядро повертає технічний текст англійською: спершу пояснюємо причину, а його показуємо нижче.
    private static string FriendlyInstallError(string? error)
    {
        bool Has(params string[] parts) => error is not null && parts.Any(part => error.Contains(part, StringComparison.OrdinalIgnoreCase));
        if (Has("os error 112", "os error 28", "no space", "not enough space"))
            return Tr("На диску недостатньо місця.");
        if (Has("hash", "checksum"))
            return Tr("Завантажений файл пошкоджений. Повторіть встановлення.");
        if (Has("timed out", "timeout", "dns", "connect", "error sending request", "network"))
            return Tr("Не вдалося з’єднатися із сервером. Перевірте інтернет і повторіть.");
        if (Has("access is denied", "permission denied", "os error 5", "os error 32"))
            return Tr("Немає доступу до файлів профілю. Закрийте програми, що їх використовують.");
        return Tr("Не вдалося завершити встановлення.");
    }

    private static string FormatPlaytime(ulong seconds)
    {
        var totalMinutes = seconds / 60;
        if (totalMinutes == 0 && seconds > 0) return Tr("Менше хвилини");
        if (totalMinutes < 60) return Tr("{0} хв", totalMinutes);
        var hours = totalMinutes / 60;
        var mins = totalMinutes % 60;
        if (mins == 0) return Tr("{0} год", hours);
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
        try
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
        catch (Exception ex)
        {
            Program.WriteCrashLog("OnWindowDrop", ex);
            ShowAppToast(ex.Message, InfoBarSeverity.Error);
        }
    }

    // Останній відкритий профіль лишається вибраним і на інших сторінках,
    // тому файл додається, лише коли видно сторінку самого профілю.
    private Profile? DropTargetProfile()
    {
        if (LibraryPage.Visibility != Visibility.Visible && ProfileSettingsPage.Visibility != Visibility.Visible)
        {
            ShowAppToast(Tr("Відкрийте профіль, щоб додати .jar або .zip."), InfoBarSeverity.Warning);
            return null;
        }
        if (SelectedProfile is { running: false, quarantined: false } profile) return profile;
        ShowAppToast(Tr("Виберіть зупинений профіль, щоб додати файл."), InfoBarSeverity.Warning);
        return null;
    }

    private async Task AddDroppedContentAsync(string path, string kind)
    {
        if (DropTargetProfile() is not { } profile) return;
        await Run(() => ApplyProfileChange(new { method = "add_content", id = profile.id, path, kind },
            Tr("Файл додано до профілю.")), waitForCore: true);
    }

    private async Task AddDroppedZipAsync(string path, string fileName)
    {
        if (DropTargetProfile() is not { } profile) return;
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
            if (await ShowDialogAsync(Editor(Tr("Додати .zip у профіль"), picker, Tr("Додати"))) != ContentDialogResult.Primary)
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
        if (await ShowDialogAsync(Editor(Tr("Застосувати скін?"), panel, Tr("Застосувати"))) != ContentDialogResult.Primary)
            return;
        var variant = model.SelectedIndex == 1 ? "slim" : "classic";
        await core.Call<JsonElement>(new { method = "upload_skin", path, variant });
        await RefreshAccountAvatar();
        Status.Text = Tr("Скін Minecraft застосовано.");
    }, waitForCore: true);

    private async void OpenCommandPalette(Microsoft.UI.Xaml.Input.KeyboardAccelerator sender, Microsoft.UI.Xaml.Input.KeyboardAcceleratorInvokedEventArgs args)
    {
        args.Handled = true;
        try
        {
            await ShowCommandPaletteAsync();
        }
        catch (Exception ex)
        {
            Program.WriteCrashLog("OpenCommandPalette", ex);
            ShowAppToast(ex.Message, InfoBarSeverity.Error);
        }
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
        var searchBox = new TextBox { PlaceholderText = Tr("Пошук профілів, відкриття каталогу або IP сервера…") };
        var results = new ListView { MaxHeight = 280, SelectionMode = ListViewSelectionMode.Single };
        var dialog = new ContentDialog
        {
            Title = Tr("Командна палітра"),
            PrimaryButtonText = Tr("Виконати"),
            CloseButtonText = Tr("Закрити"),
            DefaultButton = ContentDialogButton.Primary,
            XamlRoot = Layout.XamlRoot,
        };
        var actions = new List<Func<Task>>();
        Func<Task>? pendingAction = null;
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
            actions.Add(() => OpenDiscover());
            results.ItemsSource = items;
            if (items.Count > 0) results.SelectedIndex = 0;
        }
        searchBox.TextChanged += (_, _) => Rebuild(searchBox.Text);
        results.DoubleTapped += (_, _) =>
        {
            var idx = results.SelectedIndex;
            if (idx >= 0 && idx < actions.Count)
            {
                pendingAction = actions[idx];
                dialog.Hide();
            }
        };
        dialog.Opened += (_, _) => searchBox.Focus(FocusState.Programmatic);
        Rebuild("");
        var panel = new StackPanel { Spacing = 10, MinWidth = 460 };
        panel.Children.Add(searchBox);
        panel.Children.Add(results);
        dialog.Content = panel;
        if (await ShowDialogAsync(dialog) == ContentDialogResult.Primary)
        {
            var idx = results.SelectedIndex;
            if (idx >= 0 && idx < actions.Count)
                pendingAction = actions[idx];
        }
        if (pendingAction is not null)
            await pendingAction();
    }

    private void FocusSearchShortcut(
        Microsoft.UI.Xaml.Input.KeyboardAccelerator sender,
        Microsoft.UI.Xaml.Input.KeyboardAcceleratorInvokedEventArgs args)
    {
        args.Handled = true;
        if (DiscoverPage.Visibility == Visibility.Visible)
            DiscoverQuery.Focus(FocusState.Keyboard);
        else if (LibraryPage.Visibility == Visibility.Visible)
        {
            if (Equals(Details.SelectedItem, LogTab))
                LogSearchBox.Focus(FocusState.Keyboard);
            else if (Equals(Details.SelectedItem, FilesTab))
                FileSearch.Focus(FocusState.Keyboard);
            else
                ContentSearch.Focus(FocusState.Keyboard);
        }
        else
            Search.Focus(FocusState.Keyboard);
    }

    private void RefreshShortcut(
        Microsoft.UI.Xaml.Input.KeyboardAccelerator sender,
        Microsoft.UI.Xaml.Input.KeyboardAcceleratorInvokedEventArgs args)
    {
        args.Handled = true;
        Refresh(this, new RoutedEventArgs());
    }

    private void BackShortcut(
        Microsoft.UI.Xaml.Input.KeyboardAccelerator sender,
        Microsoft.UI.Xaml.Input.KeyboardAcceleratorInvokedEventArgs args)
    {
        if (LibraryHome.Visibility == Visibility.Visible) return;
        args.Handled = true;
        BackToLibrary(this, new RoutedEventArgs());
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
