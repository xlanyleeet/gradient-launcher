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

    private void HomeSearchChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args)
    {
        if (ready && Search.Text != sender.Text) Search.Text = sender.Text;
    }

    private async Task LoadQuickPlay()
    {
        CancelQuickPlayIcons();
        if (extraPreferences?.show_jump_in == false)
        {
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
        if (Equals(args.InvokedItemContainer, DiscoverNavigation))
            await OpenDiscover();
        else if (Equals(args.InvokedItemContainer, SettingsNavigation))
            await OpenSettings();
        else if (Equals(args.InvokedItemContainer, SkinNavigation))
            ManageSkin(sender, null!);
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
            await Run(LoadQuickPlay, waitForCore: true);
        }
    }

    private async Task ShowAddProfileDialogAsync()
    {
        var dialog = new ContentDialog
        {
            RequestedTheme = Layout.ActualTheme,
            XamlRoot = Layout.XamlRoot,
            Title = Tr("Додати профіль"),
            CloseButtonText = Tr("Закрити"),
        };

        var createStack = new StackPanel { Spacing = 12, Padding = new Thickness(0, 12, 0, 0) };
        createStack.Children.Add(new TextBlock
        {
            Text = Tr("Створіть чистий профіль Minecraft з вибором версії та завантажувача."),
            TextWrapping = TextWrapping.Wrap,
            Opacity = 0.8
        });
        var createBtn = new Button { Content = Tr("Створити профіль") };
        if (Application.Current.Resources.TryGetValue("AccentButtonStyle", out var acc) && acc is Style accStyle)
            createBtn.Style = accStyle;
        createBtn.Click += (_, _) =>
        {
            dialog.Hide();
            CreateProfile(this, new RoutedEventArgs());
        };
        createStack.Children.Add(createBtn);

        var dropStack = new StackPanel { Spacing = 10, HorizontalAlignment = HorizontalAlignment.Center };
        dropStack.Children.Add(new FontIcon { Glyph = "\uE896", FontSize = 28, HorizontalAlignment = HorizontalAlignment.Center });
        dropStack.Children.Add(new TextBlock
        {
            Text = Tr("Перетягніть файл .mrpack сюди"),
            FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
            TextAlignment = TextAlignment.Center
        });
        var browseBtn = new Button { Content = Tr("Вибрати файл .mrpack"), HorizontalAlignment = HorizontalAlignment.Center };
        if (acc is Style accStyle2) browseBtn.Style = accStyle2;
        browseBtn.Click += (_, _) =>
        {
            dialog.Hide();
            Import(this, new RoutedEventArgs());
        };
        dropStack.Children.Add(browseBtn);

        var dropBorder = new Border
        {
            AllowDrop = true,
            BorderThickness = new Thickness(2),
            CornerRadius = new CornerRadius(10),
            Padding = new Thickness(24),
            Margin = new Thickness(0, 12, 0, 0),
            Child = dropStack,
        };
        if (Application.Current.Resources.TryGetValue("CardStrokeColorDefaultBrush", out var stroke) && stroke is Brush strokeBrush)
            dropBorder.BorderBrush = strokeBrush;
        if (Application.Current.Resources.TryGetValue("CardBackgroundFillColorDefaultBrush", out var bg) && bg is Brush bgBrush)
            dropBorder.Background = bgBrush;
        dropBorder.DragOver += (_, e) =>
        {
            e.AcceptedOperation = Windows.ApplicationModel.DataTransfer.DataPackageOperation.Copy;
        };
        dropBorder.Drop += async (_, e) =>
        {
            if (!e.DataView.Contains(Windows.ApplicationModel.DataTransfer.StandardDataFormats.StorageItems)) return;
            var items = await e.DataView.GetStorageItemsAsync();
            var mrpack = items.OfType<Windows.Storage.StorageFile>()
                .FirstOrDefault(f => f.Path.EndsWith(".mrpack", StringComparison.OrdinalIgnoreCase));
            if (mrpack is null) return;
            dialog.Hide();
            await Run(async () =>
            {
                await core.Call<JsonElement>(new { method = "import", path = mrpack.Path });
                ShowAppToast(Tr("Імпорт модпаку розпочато."));
                await RefreshLibrary();
            });
        };

        var launcherStack = new StackPanel { Spacing = 12, Padding = new Thickness(0, 12, 0, 0) };
        launcherStack.Children.Add(new TextBlock
        {
            Text = Tr("Перенесіть існуючі профілі з Prism Launcher, MultiMC, ATLauncher, GDLauncher або CurseForge."),
            TextWrapping = TextWrapping.Wrap,
            Opacity = 0.8
        });
        var launcherBtn = new Button { Content = Tr("Вибрати лаунчер") };
        if (acc is Style accStyle3) launcherBtn.Style = accStyle3;
        launcherBtn.Click += (_, _) =>
        {
            dialog.Hide();
            ImportLauncher(this, new RoutedEventArgs());
        };
        launcherStack.Children.Add(launcherBtn);

        var pivot = new Pivot();
        pivot.Items.Add(new PivotItem { Header = Tr("Новий профіль"), Content = createStack });
        pivot.Items.Add(new PivotItem { Header = Tr("Імпорт .mrpack"), Content = dropBorder });
        pivot.Items.Add(new PivotItem { Header = Tr("З лаунчера"), Content = launcherStack });
        dialog.Content = pivot;

        await dialog.ShowAsync();
    }

    private sealed record WhatsNewInfo(string? version, string? date, string? body, string? url, string? source);

    private async Task ShowWhatsNew()
    {
        WhatsNewInfo? info = null;
        string? loadError = null;
        try
        {
            info = await core.Call<WhatsNewInfo>(new { method = "whats_new" });
        }
        catch (Exception error)
        {
            loadError = error.Message;
        }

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

        var bodyText = !string.IsNullOrWhiteSpace(info?.body)
            ? info.body
            : loadError ?? Tr("Опис релізу недоступний.");
        notes.Children.Add(new TextBlock
        {
            Text = bodyText,
            TextWrapping = TextWrapping.Wrap,
            IsTextSelectionEnabled = true,
        });

        var releaseUri = Uri.TryCreate(info?.url, UriKind.Absolute, out var parsed)
            ? parsed
            : new Uri("https://github.com/xlanyleeet/gradient-launcher/releases");
        notes.Children.Add(new HyperlinkButton
        {
            Content = Tr("Релізи на GitHub"),
            NavigateUri = releaseUri,
        });

        var title = string.IsNullOrWhiteSpace(info?.version)
            ? Tr("Що нового")
            : $"{Tr("Що нового")} — {info.version}";
        await new ContentDialog
        {
            RequestedTheme = Layout.ActualTheme,
            XamlRoot = Layout.XamlRoot,
            Title = title,
            Content = new ScrollViewer
            {
                MaxHeight = 420,
                Content = notes,
            },
            CloseButtonText = Tr("Закрити"),
        }.ShowAsync();
    }

    private async void OpenLibraryProfile(object sender, ItemClickEventArgs args)
    {
        if (args.ClickedItem is Profile profile) await OpenProfileDetails(profile);
    }

    private async Task OpenProfileDetails(Profile profile)
    {
        if (selectedProfileId == profile.id && LibraryPage.Visibility == Visibility.Visible) return;
        ShowProfile(profile.id);
        await Run(LoadSelected, waitForCore: true);
    }

    private void ShowProfile(string id)
    {
        var changed = selectedProfileId != id;
        selectedProfileId = id;
        SettingsPage.Visibility = DiscoverPage.Visibility = SkinsPage.Visibility = ProfileSettingsPage.Visibility = LibraryHome.Visibility = ProjectPage.Visibility = Visibility.Collapsed;
        LibraryPage.Visibility = Visibility.Visible;
        BackButton.Visibility = Visibility.Visible;
        if (changed)
        {
            Details.SelectedItem = ContentTab;
            ContentSearch.Text = "";
            ContentKindFilter.SelectedIndex = 0;
            LibraryPage.ChangeView(null, 0, null, true);
        }
        AnimatePageEntrance(LibraryPage);
        FilterProfiles();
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
        ShowLibrary();
        await Run(LoadQuickPlay, waitForCore: true);
    }

    private void SubmitProfileSearch(AutoSuggestBox sender, AutoSuggestBoxQuerySubmittedEventArgs args)
    {
        ShowLibrary();
    }

    private void ShowLibrary()
    {
        SettingsPage.Visibility = Visibility.Collapsed;
        DiscoverPage.Visibility = Visibility.Collapsed;
        SkinsPage.Visibility = Visibility.Collapsed;
        ProfileSettingsPage.Visibility = Visibility.Collapsed;
        ProjectPage.Visibility = Visibility.Collapsed;
        LibraryPage.Visibility = Visibility.Collapsed;
        LibraryHome.Visibility = Visibility.Visible;
        AnimatePageEntrance(LibraryHome);
        BackButton.Visibility = Visibility.Collapsed;
        Navigation.SelectedItem = LibraryNavigation;
    }
}
