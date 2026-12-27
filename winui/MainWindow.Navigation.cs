using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using System.ComponentModel;
using System.IO;
using System.Text.Json;
using static Gradient.InterfaceText;

namespace Gradient;

public sealed partial class MainWindow
{
    private void ToggleNavigationPane(object sender, RoutedEventArgs args) =>
        Navigation.IsPaneOpen = !Navigation.IsPaneOpen;

    private bool showAllProfiles;
    private CancellationTokenSource? quickPlayIconCts;
    private (string id, string profile, bool server, string name)[] quickPlayKeys = [];
    private WhatsNewInfo? cachedWhatsNew;

    public sealed class QuickEntry : INotifyPropertyChanged
    {
        private ImageSource? iconSource;

        public string id { get; set; } = "";
        public string profile { get; set; } = "";
        public string name { get; set; } = "";
        public bool server { get; set; }
        public string? address { get; set; }
        public string? icon_png { get; set; }
        public string? icon_path { get; set; }
        public string ProfileLabel { get; set; } = "";
        public string KindGlyph { get; set; } = "\uE774";
        public string Subtitle { get; set; } = "";

        public ImageSource? IconSource
        {
            get => iconSource;
            set
            {
                if (ReferenceEquals(iconSource, value)) return;
                iconSource = value;
                PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(IconSource)));
                PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(IconVisibility)));
                PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(PlaceholderVisibility)));
            }
        }

        public Visibility IconVisibility => IconSource is not null ? Visibility.Visible : Visibility.Collapsed;
        public Visibility PlaceholderVisibility => IconSource is null ? Visibility.Visible : Visibility.Collapsed;

        public event PropertyChangedEventHandler? PropertyChanged;
    }

    private void CancelQuickPlayIcons()
    {
        quickPlayIconCts?.Cancel();
        quickPlayIconCts?.Dispose();
        quickPlayIconCts = null;
    }

    private void ShowMoreProfiles()
    {
        showAllProfiles = !showAllProfiles;
        FilterProfiles();
    }

    private async Task LoadQuickPlay()
    {
        if (extraPreferences?.show_jump_in == false)
        {
            CancelQuickPlayIcons();
            quickPlayKeys = [];
            QuickSection.Visibility = Visibility.Collapsed;
            return;
        }
        var entries = await core.Call<QuickEntry[]>(new { method = "quick_play" });
        var seen = new HashSet<(string, bool, string)>();
        var items = entries
            .Where(entry => seen.Add((entry.profile, entry.server, entry.name.Trim().ToLowerInvariant())))
            .Select(entry =>
            {
                var profileName = library.FirstOrDefault(profile => profile.id == entry.profile)?.name ?? "";
                var kindLabel = entry.server ? Tr("Сервер") : Tr("Світ");
                entry.ProfileLabel = profileName;
                entry.KindGlyph = entry.server ? "\uE774" : "\uE7FC";
                entry.Subtitle = string.IsNullOrEmpty(profileName) ? kindLabel : $"{profileName} · {kindLabel}";
                return entry;
            })
            .ToArray();
        var nextKeys = items.Select(entry => (entry.id, entry.profile, entry.server, entry.name)).ToArray();
        if (nextKeys.SequenceEqual(quickPlayKeys) && QuickPlayCards.ItemsSource is not null)
        {
            QuickSection.Visibility = items.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
            return;
        }
        CancelQuickPlayIcons();
        quickPlayKeys = nextKeys;
        QuickPlayCards.ItemsSource = items;
        QuickSection.Visibility = items.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        if (items.Length > 0)
        {
            var cts = quickPlayIconCts = new CancellationTokenSource();
            _ = LoadQuickPlayIconsAsync(items, cts.Token);
        }
    }

    private async Task LoadQuickPlayIconsAsync(QuickEntry[] items, CancellationToken token)
    {
        var profileServers = new Dictionary<string, Task<ServerEntry[]>>(StringComparer.Ordinal);
        await Task.WhenAll(items.Select(item => LoadQuickPlayIconAsync(item, profileServers, token)));
    }

    private async Task LoadQuickPlayIconAsync(
        QuickEntry item,
        Dictionary<string, Task<ServerEntry[]>> profileServers,
        CancellationToken token)
    {
        try
        {
            if (token.IsCancellationRequested) return;
            if (!string.IsNullOrWhiteSpace(item.icon_png))
            {
                var source = await CreatePngSourceAsync(item.icon_png);
                if (!token.IsCancellationRequested) item.IconSource = source;
                return;
            }
            if (!item.server)
            {
                if (!string.IsNullOrWhiteSpace(item.icon_path) && File.Exists(item.icon_path))
                    item.IconSource = new BitmapImage(new Uri(item.icon_path)) { DecodePixelWidth = 72 };
                return;
            }

            var address = item.address;
            if (string.IsNullOrWhiteSpace(address))
            {
                if (!profileServers.TryGetValue(item.profile, out var serversTask))
                {
                    serversTask = core.Call<ServerEntry[]>(new { method = "servers", id = item.profile });
                    profileServers[item.profile] = serversTask;
                }
                var servers = await serversTask;
                if (token.IsCancellationRequested) return;
                address = servers.FirstOrDefault(s => s.id == item.id)?.address;
            }
            if (string.IsNullOrWhiteSpace(address)) return;

            ServerPing? pingResult;
            var now = DateTimeOffset.UtcNow;
            if (serverPingCache.TryGetValue(address, out var cached) && now - cached.Timestamp < ServerPingCacheTtl)
            {
                pingResult = cached.Ping;
            }
            else
            {
                try
                {
                    pingResult = await core.Call<ServerPing>(new { method = "ping_server", address });
                    serverPingCache[address] = (DateTimeOffset.UtcNow, pingResult);
                }
                catch
                {
                    serverPingCache[address] = (DateTimeOffset.UtcNow, null);
                    return;
                }
            }

            if (token.IsCancellationRequested || string.IsNullOrWhiteSpace(pingResult?.favicon_png)) return;
            var favicon = await CreatePngSourceAsync(pingResult.favicon_png);
            if (!token.IsCancellationRequested) item.IconSource = favicon;
        }
        catch
        {
            // Keep the placeholder glyph if an icon fails to load or decode.
        }
    }

    private async void OpenQuickPlay(object sender, ItemClickEventArgs args)
    {
        if (args.ClickedItem is not QuickEntry entry) return;
        await Run(async () =>
        {
            var request = entry.server
                ? (object)new { method = "join_server", id = entry.profile, server = entry.id }
                : new { method = "open_world", id = entry.profile, world = entry.id };
            Status.Text = Tr("Готуємо Minecraft…");
            await core.Call<JsonElement>(request);
            Status.Text = "";
            await Update();
        }, waitForCore: true);
    }

    private async void Navigate(NavigationView sender, NavigationViewItemInvokedEventArgs args)
    {
        try
        {
            if (Equals(args.InvokedItemContainer, DiscoverNavigation))
                await OpenDiscover();
            else if (Equals(args.InvokedItemContainer, DownloadsNavigation))
                ShowDownloadsPage();
            else if (Equals(args.InvokedItemContainer, SettingsNavigation))
                await OpenSettings();
            else if (Equals(args.InvokedItemContainer, SkinNavigation))
                await OpenSkinsPageAsync();
            else if (Equals(args.InvokedItemContainer, UpdateNavigation))
                await PromptAndInstallPendingUpdateAsync();
            else if (Equals(args.InvokedItemContainer, WhatsNewNavigation))
                await ShowWhatsNew();
            else if (Equals(args.InvokedItemContainer, AddProfileNavigation))
                await ShowAddProfileDialogAsync();
            else if (Equals(args.InvokedItemContainer, MoreProfilesNavigation))
                ShowMoreProfiles();
            else if (args.InvokedItemContainer?.Tag is string id &&
                     library.FirstOrDefault(profile => profile.id == id) is { } profile)
                await OpenProfileDetails(profile);
            else if (Equals(args.InvokedItemContainer, LibraryNavigation))
            {
                ShowLibrary();
                _ = LoadQuickPlayBackgroundAsync();
            }
        }
        catch (Exception ex)
        {
            Program.WriteCrashLog("Navigate", ex);
            ShowAppToast(ex.Message, InfoBarSeverity.Error);
        }
    }

    private async Task ShowAddProfileDialogAsync()
    {
        Action? pendingAction = null;
        var dialog = new ContentDialog
        {
            RequestedTheme = Layout.ActualTheme,
            XamlRoot = Layout.XamlRoot,
            Title = Tr("Додати профіль"),
            CloseButtonText = Tr("Закрити"),
        };

        Button ActionCard(string glyph, string title, string subtitle, Action onClick)
        {
            var grid = new Grid { ColumnSpacing = 14 };
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

            var iconBox = new Border
            {
                Width = 38,
                Height = 38,
                CornerRadius = new CornerRadius(8),
                VerticalAlignment = VerticalAlignment.Center
            };
            ApplyResourceStyle(iconBox, "DynamicSubtleBorderStyle");
            iconBox.Child = new FontIcon { Glyph = glyph, FontSize = 16 };
            grid.Children.Add(iconBox);

            var textStack = new StackPanel { Spacing = 2, VerticalAlignment = VerticalAlignment.Center };
            textStack.Children.Add(new TextBlock
            {
                Text = title,
                FontSize = 15,
                FontWeight = Microsoft.UI.Text.FontWeights.SemiBold
            });
            textStack.Children.Add(new TextBlock
            {
                Text = subtitle,
                FontSize = 12,
                Opacity = 0.72,
                TextWrapping = TextWrapping.Wrap,
                MaxLines = 2
            });
            Grid.SetColumn(textStack, 1);
            grid.Children.Add(textStack);

            var chevron = new FontIcon
            {
                Glyph = "\uE76C",
                FontSize = 12,
                Opacity = 0.5,
                VerticalAlignment = VerticalAlignment.Center
            };
            Grid.SetColumn(chevron, 2);
            grid.Children.Add(chevron);

            var card = new Button
            {
                Content = grid,
                HorizontalAlignment = HorizontalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Stretch,
                Padding = new Thickness(14, 12, 14, 12),
                CornerRadius = new CornerRadius(10),
                BorderThickness = new Thickness(1)
            };
            ApplyResourceStyle(card, "DynamicCardButtonStyle");
            card.Click += (_, _) =>
            {
                pendingAction = onClick;
                dialog.Hide();
            };
            return card;
        }

        var cards = new StackPanel
        {
            Spacing = 10,
            MinWidth = 400,
            Padding = new Thickness(0, 4, 0, 0),
            AllowDrop = true
        };
        cards.Children.Add(ActionCard(
            "\uE710",
            Tr("Новий профіль"),
            Tr("Створіть чистий профіль Minecraft з вибором версії та завантажувача."),
            () => CreateProfile(this, new RoutedEventArgs())));
        cards.Children.Add(ActionCard(
            "\uE896",
            Tr("Імпорт .mrpack"),
            Tr("Виберіть файл або перетягніть .mrpack сюди"),
            () => Import(this, new RoutedEventArgs())));
        cards.Children.Add(ActionCard(
            "\uE8AB",
            Tr("З іншого лаунчера"),
            Tr("Перенесіть існуючі профілі з Prism Launcher, MultiMC, ATLauncher, GDLauncher або CurseForge."),
            () => ImportLauncher(this, new RoutedEventArgs())));

        cards.DragOver += (_, e) =>
        {
            if (e.DataView.Contains(Windows.ApplicationModel.DataTransfer.StandardDataFormats.StorageItems))
                e.AcceptedOperation = Windows.ApplicationModel.DataTransfer.DataPackageOperation.Copy;
        };
        cards.Drop += async (_, e) =>
        {
            try
            {
                if (!e.DataView.Contains(Windows.ApplicationModel.DataTransfer.StandardDataFormats.StorageItems)) return;
                var items = await e.DataView.GetStorageItemsAsync();
                var mrpack = items.OfType<Windows.Storage.StorageFile>()
                    .FirstOrDefault(f => f.Path.EndsWith(".mrpack", StringComparison.OrdinalIgnoreCase));
                if (mrpack is null) return;
                var mrpackPath = mrpack.Path;
                pendingAction = () => _ = Run(async () =>
                {
                    await core.Call<JsonElement>(new { method = "import", path = mrpackPath });
                    ShowAppToast(Tr("Імпорт модпаку розпочато."));
                    await Update();
                }, waitForCore: true);
                dialog.Hide();
            }
            catch (Exception ex)
            {
                Program.WriteCrashLog("ShowAddProfileDialogAsync.Drop", ex);
                ShowAppToast(ex.Message, InfoBarSeverity.Error);
            }
        };

        dialog.Content = cards;
        await ShowDialogAsync(dialog);
        pendingAction?.Invoke();
    }

    private sealed record WhatsNewInfo(string? version, string? date, string? body, string? url, string? source);

    private (string Title, ScrollViewer Content) BuildWhatsNewBody(WhatsNewInfo? info, string? loadError)
    {
        var notes = new StackPanel { Spacing = 8, MaxWidth = 480 };
        if (!string.IsNullOrWhiteSpace(info?.date))
        {
            notes.Children.Add(new TextBlock
            {
                Text = info.date,
                Opacity = 0.72,
                FontSize = 12,
            });
        }

        var releaseUri = Uri.TryCreate(info?.url, UriKind.Absolute, out var parsed)
            && parsed.Scheme == Uri.UriSchemeHttps
            && (parsed.Host.Equals("github.com", StringComparison.OrdinalIgnoreCase)
                || parsed.Host.EndsWith(".github.com", StringComparison.OrdinalIgnoreCase))
            ? parsed
            : new Uri("https://github.com/xlanyleeet/gradient-launcher/releases");

        var bodyText = !string.IsNullOrWhiteSpace(info?.body)
            ? info.body
            : loadError ?? Tr("Опис релізу недоступний.");
        notes.Children.Add(ProjectMarkdown.Render(bodyText, releaseUri, ApplyResourceStyle));

        notes.Children.Add(new HyperlinkButton
        {
            Content = Tr("Релізи на GitHub"),
            NavigateUri = releaseUri,
        });

        var title = string.IsNullOrWhiteSpace(info?.version)
            ? Tr("Що нового")
            : $"{Tr("Що нового")} — {info.version}";
        return (title, new ScrollViewer
        {
            MaxHeight = 420,
            Content = notes,
        });
    }

    private async Task ShowWhatsNew()
    {
        if (cachedWhatsNew is { } cached)
        {
            var (title, content) = BuildWhatsNewBody(cached, null);
            await ShowDialogAsync(new ContentDialog
            {
                RequestedTheme = Layout.ActualTheme,
                XamlRoot = Layout.XamlRoot,
                Title = title,
                Content = content,
                CloseButtonText = Tr("Закрити"),
            });
            return;
        }

        var loading = new StackPanel
        {
            Spacing = 12,
            MinWidth = 320,
            Padding = new Thickness(0, 16, 0, 16),
            HorizontalAlignment = HorizontalAlignment.Center,
        };
        loading.Children.Add(new ProgressRing { IsActive = true, Width = 28, Height = 28 });
        loading.Children.Add(new TextBlock
        {
            Text = Tr("Завантажуємо…"),
            Opacity = 0.72,
            HorizontalAlignment = HorizontalAlignment.Center,
        });

        var dialog = new ContentDialog
        {
            RequestedTheme = Layout.ActualTheme,
            XamlRoot = Layout.XamlRoot,
            Title = Tr("Що нового"),
            Content = loading,
            CloseButtonText = Tr("Закрити"),
        };
        var dialogClosed = false;
        dialog.Closed += (_, _) => dialogClosed = true;
        dialog.Opened += async (_, _) =>
        {
            WhatsNewInfo? info = null;
            string? loadError = null;
            try
            {
                info = await core.Call<WhatsNewInfo>(new { method = "whats_new" });
                cachedWhatsNew = info;
            }
            catch (Exception error)
            {
                loadError = error.Message;
            }
            if (dialogClosed || closed) return;
            var (title, content) = BuildWhatsNewBody(info, loadError);
            dialog.Title = title;
            dialog.Content = content;
        };
        await ShowDialogAsync(dialog);
    }

    private async void OpenLibraryProfile(object sender, ItemClickEventArgs args)
    {
        try
        {
            if (args.ClickedItem is Profile profile) await OpenProfileDetails(profile);
        }
        catch (Exception ex)
        {
            Program.WriteCrashLog("OpenLibraryProfile", ex);
            ShowAppToast(ex.Message, InfoBarSeverity.Error);
        }
    }

    private async Task OpenProfileDetails(Profile profile)
    {
        if (selectedProfileId == profile.id && LibraryPage.Visibility == Visibility.Visible) return;
        ShowProfile(profile.id);
        await Run(LoadSelected, waitForCore: true);
    }

    private void ShowDownloadsPage()
    {
        RememberPage("downloads");
        SettingsPage.Visibility = DiscoverPage.Visibility = SkinsPage.Visibility = ProfileSettingsPage.Visibility = LibraryHome.Visibility = ProjectPage.Visibility = LibraryPage.Visibility = Visibility.Collapsed;
        DownloadsPage.Visibility = Visibility.Visible;
        BackButton.Visibility = Visibility.Visible;
        Navigation.SelectedItem = DownloadsNavigation;
        DownloadsPage.ChangeView(null, 0, null, true);
        AnimatePageEntrance(DownloadsPage);
        DrawJobs();
    }

    private void ShowProfile(string id)
    {
        RememberPage("profile", id);
        var changed = selectedProfileId != id;
        selectedProfileId = id;
        SettingsPage.Visibility = DiscoverPage.Visibility = SkinsPage.Visibility = ProfileSettingsPage.Visibility = LibraryHome.Visibility = ProjectPage.Visibility = DownloadsPage.Visibility = Visibility.Collapsed;
        LibraryPage.Visibility = Visibility.Visible;
        BackButton.Visibility = Visibility.Visible;
        if (changed)
        {
            Details.SelectedItem = ContentTab;
            ContentSearch.Text = "";
            ContentKindFilter.SelectedIndex = 0;
            ContentSort.SelectedIndex = 0;
            LibraryPage.ChangeView(null, 0, null, true);
        }
        AnimatePageEntrance(LibraryPage);
        Navigation.SelectedItem = profileNavigationItems.FirstOrDefault(item => Equals(item.Tag, selectedProfileId))
            ?? LibraryNavigation;
    }

    private sealed record PageEntry(string Page, string? ProfileId = null);

    // Сторінки, з яких прийшли сюди. Бібліотека — корінь: перехід до неї очищує історію.
    private readonly List<PageEntry> pageHistory = [];
    private bool restoringPage;

    private PageEntry CurrentPage()
    {
        if (LibraryPage.Visibility == Visibility.Visible || ProfileSettingsPage.Visibility == Visibility.Visible)
            return new("profile", selectedProfileId);
        if (DiscoverPage.Visibility == Visibility.Visible || ProjectPage.Visibility == Visibility.Visible)
            return new("discover");
        if (DownloadsPage.Visibility == Visibility.Visible) return new("downloads");
        if (SettingsPage.Visibility == Visibility.Visible) return new("settings");
        return new(SkinsPage.Visibility == Visibility.Visible ? "skins" : "library");
    }

    // Викликати до того, як зміниться видимість сторінок і вибраний профіль.
    private void RememberPage(string page, string? profileId = null)
    {
        if (restoringPage) return;
        var current = CurrentPage();
        if (current == new PageEntry(page, profileId)) return;
        if (current.Page == "library") pageHistory.Clear();
        pageHistory.Add(current);
        if (pageHistory.Count > 30) pageHistory.RemoveAt(0);
    }

    private async Task GoBackAsync()
    {
        while (pageHistory.Count > 0)
        {
            var target = pageHistory[^1];
            pageHistory.RemoveAt(pageHistory.Count - 1);
            var profile = library.FirstOrDefault(entry => entry.id == target.ProfileId);
            if (target.Page == "profile" && profile is null) continue; // профіль уже видалено
            if (target.Page == "library") break;

            // Прапорець потрібен лише синхронній частині переходу: саме вона викликає RememberPage.
            Task opening;
            restoringPage = true;
            try
            {
                opening = target.Page switch
                {
                    "profile" => OpenProfileDetails(profile!),
                    "discover" => OpenDiscover(),
                    "settings" => OpenSettings(),
                    "skins" => OpenSkinsPageAsync(),
                    _ => ShowDownloadsAsync(),
                };
            }
            finally { restoringPage = false; }
            await opening;
            return;
        }
        ShowLibrary();
        _ = LoadQuickPlayBackgroundAsync();

        Task ShowDownloadsAsync()
        {
            ShowDownloadsPage();
            return Task.CompletedTask;
        }
    }

    private async void BackToLibrary(object sender, RoutedEventArgs args)
    {
        if (ProfileSettingsPage.Visibility == Visibility.Visible)
        {
            ProfileSettingsPage.Visibility = Visibility.Collapsed;
            LibraryPage.Visibility = Visibility.Visible;
            AnimatePageEntrance(LibraryPage);
            return;
        }
        if (ProjectPage.Visibility == Visibility.Visible)
        {
            ShowDiscoverPage();
            return;
        }
        try { await GoBackAsync(); }
        catch (Exception ex)
        {
            Program.WriteCrashLog("GoBack", ex);
            ShowAppToast(ex.Message, InfoBarSeverity.Error);
        }
    }

    private void SubmitProfileSearch(AutoSuggestBox sender, AutoSuggestBoxQuerySubmittedEventArgs args)
    {
        ShowLibrary();
    }

    private void ShowLibrary()
    {
        pageHistory.Clear();
        SettingsPage.Visibility = Visibility.Collapsed;
        DiscoverPage.Visibility = Visibility.Collapsed;
        SkinsPage.Visibility = Visibility.Collapsed;
        ProfileSettingsPage.Visibility = Visibility.Collapsed;
        ProjectPage.Visibility = Visibility.Collapsed;
        LibraryPage.Visibility = Visibility.Collapsed;
        DownloadsPage.Visibility = Visibility.Collapsed;
        LibraryHome.Visibility = Visibility.Visible;
        AnimatePageEntrance(LibraryHome);
        BackButton.Visibility = Visibility.Collapsed;
        Navigation.SelectedItem = LibraryNavigation;
    }
}
