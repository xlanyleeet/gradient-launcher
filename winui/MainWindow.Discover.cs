using System.Text.Json;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Animation;
using Microsoft.UI.Xaml.Media.Imaging;

using static Gradient.InterfaceText;

namespace Gradient;

public sealed partial class MainWindow
{
    public sealed record DiscoverHit(string id, string name, string description, string author, string? icon,
        string? address, string? url, ulong? downloads = null, string[]? categories = null)
    {
        private BitmapImage? iconSource;
        private bool iconSourceInitialized;

        public BitmapImage? IconSource
        {
            get
            {
                if (!iconSourceInitialized)
                {
                    iconSourceInitialized = true;
                    if (Uri.TryCreate(icon, UriKind.Absolute, out var uri) && uri.Scheme == Uri.UriSchemeHttps)
                        iconSource = new BitmapImage(uri) { DecodePixelWidth = 128 };
                }
                return iconSource;
            }
        }
        public string AuthorLabel => string.IsNullOrWhiteSpace(author) ? "" : Tr("від {0}", author);
        public string DownloadsLabel => downloads is ulong count ? FormatCompactCount(count) : "";
        public Visibility DownloadsVisibility => downloads is not null ? Visibility.Visible : Visibility.Collapsed;
        public string[] CategoriesPreview => categories is { Length: > 0 } ? categories.Take(4).ToArray() : Array.Empty<string>();
        public Visibility CategoriesVisibility => categories is { Length: > 0 } ? Visibility.Visible : Visibility.Collapsed;

        public string KindGlyph => address is null ? "\uE7B8" : "\uE774";
        public Visibility PlaceholderVisibility => IconSource is null ? Visibility.Visible : Visibility.Collapsed;
    }

    private static string FormatCompactCount(ulong count) => count switch
    {
        >= 999_950_000 => Tr("{0:0.#} млрд", count / 1_000_000_000m),
        >= 999_950 => Tr("{0:0.#} млн", count / 1_000_000m),
        >= 1_000 => Tr("{0:0.#} тис.", count / 1_000m),
        _ => Tr("{0:N0}", count)
    };
    public sealed record DiscoverVersion(string id, string name, string channel, string[]? game_versions = null)
    {
        public string Label => game_versions is { Length: > 0 }
            ? $"{name} · Minecraft {string.Join(", ", game_versions)} · {channel}"
            : $"{name} · {channel}";
    }

    private sealed record SearchPage(DiscoverHit[] hits, uint? next_offset);
    private sealed record ProjectDetails(string description, string body, string license,
        uint downloads, string updated, string url, string? gallery, string[]? gallery_images, string? icon, string? license_id = null, string[]? gallery_originals = null);
    private sealed record LinkedProject(string id, string name, string kind, string? preferred_version);
    private sealed record SearchSpec(string Query, string Kind, string? Profile, string? Sort, string? GameVersion, string? Loader, bool CurseForge);
    private SearchSpec? discoverSearch;
    private string discoverKind = "modpack";
    private uint? discoverOffset;
    private uint currentOffset;
    private double discoverScrollOffset;
    private string discoverViewMode = "list";
    private bool hasDiscoverHits;
    private bool resettingDiscoverFilters;

    private ListViewBase ActiveDiscoverResults => discoverViewMode == "grid" ? DiscoverResultsGrid : DiscoverResults;

    private static ScrollViewer? FindScrollViewer(DependencyObject element)
    {
        if (element is ScrollViewer viewer) return viewer;
        for (var index = 0; index < VisualTreeHelper.GetChildrenCount(element); index++)
            if (FindScrollViewer(VisualTreeHelper.GetChild(element, index)) is { } child) return child;
        return null;
    }

    private static void FadeIn(UIElement target)
    {
        if (!UiSettings.AnimationsEnabled) return;
        var fade = new Microsoft.UI.Xaml.Media.Animation.FadeInThemeAnimation();
        Microsoft.UI.Xaml.Media.Animation.Storyboard.SetTarget(fade, target);
        var storyboard = new Microsoft.UI.Xaml.Media.Animation.Storyboard();
        storyboard.Children.Add(fade);
        storyboard.Begin();
    }

    private static readonly Windows.UI.ViewManagement.UISettings UiSettings = new();

    private static void AnimatePageEntrance(UIElement target)
    {
        if (!UiSettings.AnimationsEnabled) return;
        var opacity = new Microsoft.UI.Xaml.Media.Animation.DoubleAnimation
        {
            From = 0.85,
            To = 1,
            Duration = new Duration(TimeSpan.FromMilliseconds(90)),
            EasingFunction = new Microsoft.UI.Xaml.Media.Animation.CubicEase
            {
                EasingMode = Microsoft.UI.Xaml.Media.Animation.EasingMode.EaseOut
            }
        };
        Microsoft.UI.Xaml.Media.Animation.Storyboard.SetTarget(opacity, target);
        Microsoft.UI.Xaml.Media.Animation.Storyboard.SetTargetProperty(opacity, "Opacity");

        var storyboard = new Microsoft.UI.Xaml.Media.Animation.Storyboard();
        storyboard.Children.Add(opacity);
        storyboard.Begin();
    }

    private void ShowDiscoverPage()
    {
        RememberPage("discover");
        var returningFromProject = ProjectPage.Visibility == Visibility.Visible;
        ProjectPage.Visibility = Visibility.Collapsed;
        SettingsPage.Visibility = Visibility.Collapsed;
        SkinsPage.Visibility = Visibility.Collapsed;
        DownloadsPage.Visibility = Visibility.Collapsed;
        ProfileSettingsPage.Visibility = Visibility.Collapsed;
        LibraryPage.Visibility = Visibility.Collapsed;
        LibraryHome.Visibility = Visibility.Collapsed;
        BackButton.Visibility = Visibility.Visible;
        DiscoverPage.Visibility = Visibility.Visible;
        Navigation.SelectedItem = DiscoverNavigation;
        DiscoverQuery.Focus(FocusState.Programmatic);
        if (returningFromProject)
        {
            ActiveDiscoverResults.UpdateLayout();
            FindScrollViewer(ActiveDiscoverResults)?.ChangeView(null, discoverScrollOffset, null, true);
            AnimatePageEntrance(DiscoverPage);
        }
        else
        {
            AnimatePageEntrance(DiscoverPage);
        }
    }

    private async Task OpenDiscover()
    {
        ShowDiscoverPage();
        UpdateDiscoverFilters();
        var search = CurrentDiscoverSearch();
        if (discoverSearch != search)
            await SubmitDiscoverSearch();
    }

    private Task DiscoverAction(Func<Task> action) => Run(async () =>
    {
        try { await action(); }
        catch (Exception error)
        {
            if (ProjectPage.Visibility == Visibility.Visible && projectNotice is not null) projectNotice.Text = error.Message;
            else DiscoverStatus.Text = error.Message;
        }
    }, waitForCore: true);

    private async void DiscoverSearch(AutoSuggestBox sender, AutoSuggestBoxQuerySubmittedEventArgs e) =>
        await SubmitDiscoverSearch();

    private void ApplyDiscoverViewMode(string mode, bool save)
    {
        var normalized = mode == "grid" ? "grid" : "list";
        discoverViewMode = normalized;
        DiscoverResults.Visibility = hasDiscoverHits && normalized == "list" ? Visibility.Visible : Visibility.Collapsed;
        DiscoverResultsGrid.Visibility = hasDiscoverHits && normalized == "grid" ? Visibility.Visible : Visibility.Collapsed;
        UpdateSegmentedControl(
            (DiscoverListViewButton, DiscoverListViewIndicator, normalized == "list"),
            (DiscoverGridViewButton, DiscoverGridViewIndicator, normalized == "grid"));
        if (save && appearance.DiscoverViewMode != normalized)
        {
            appearance = appearance with { DiscoverViewMode = normalized };
            try { appearance.Save(); }
            catch { }
        }
    }

    private void SetDiscoverListView(object sender, RoutedEventArgs e) => ApplyDiscoverViewMode("list", save: true);

    private void SetDiscoverGridView(object sender, RoutedEventArgs e) => ApplyDiscoverViewMode("grid", save: true);

    private async void DiscoverFilterChanged(object sender, SelectionChangedEventArgs e)
    {
        if (!ready || resettingDiscoverFilters || DiscoverPage.Visibility != Visibility.Visible) return;
        await SubmitDiscoverSearch();
    }

    private async void DiscoverGameVersionKeyDown(object sender, Microsoft.UI.Xaml.Input.KeyRoutedEventArgs e)
    {
        if (e.Key != Windows.System.VirtualKey.Enter) return;
        e.Handled = true;
        await SubmitDiscoverSearch();
    }

    private bool IsCurseForge => DiscoverSource.SelectedIndex == 1;

    private async void DiscoverSourceChanged(object sender, SelectionChangedEventArgs e)
    {
        if (!ready) return;
        if (IsCurseForge && discoverKind is not ("mod" or "modpack")) discoverKind = "modpack";
        foreach (var item in DiscoverCategories.Items)
        {
            var kind = (string)item.Tag;
            item.Visibility = !IsCurseForge || kind is "mod" or "modpack" ? Visibility.Visible : Visibility.Collapsed;
            if (kind == discoverKind) DiscoverCategories.SelectedItem = item;
        }
        UpdateDiscoverFilters();
        await SubmitDiscoverSearch();
    }

    public sealed record DiscoverProfileOption(string Id, string Label);

    private bool syncingDiscoverProfiles;
    // Профіль, під сумісність з яким фільтрується каталог; null — без фільтра.
    private string? discoverProfileId;
    // Останній відкритий профіль, який уже підставлено у фільтр: ручний вибір лишається,
    // доки користувач не відкриє інший профіль.
    private string? discoverPresetId;

    private string? DiscoverTargetProfile => DiscoverProfileFilter.Visibility == Visibility.Visible &&
        DiscoverProfileFilter.SelectedItem is DiscoverProfileOption { Id.Length: > 0 } item ? item.Id : null;

    private void RefreshDiscoverProfiles()
    {
        if (discoverPresetId != selectedProfileId)
            discoverPresetId = discoverProfileId = selectedProfileId;
        var applies = !IsCurseForge && discoverKind is not ("modpack" or "server");
        var items = new List<DiscoverProfileOption> { new("", Tr("Для всіх профілів")) };
        // Vanilla й Horizon не мають завантажувача модів, тож фільтрувати моди за ними нічим.
        items.AddRange(library
            .Where(profile => discoverKind != "mod" || profile.loader is not ("vanilla" or "horizon"))
            .OrderBy(profile => profile.name, NaturalComparer.Instance)
            .Select(profile => new DiscoverProfileOption(profile.id, Tr("Для профілю: {0}", profile.name))));
        syncingDiscoverProfiles = true;
        try
        {
            // Метод викликається і з події самого списку, а замінювати його елементи в цей момент не можна.
            if (DiscoverProfileFilter.ItemsSource is not DiscoverProfileOption[] shown || !shown.SequenceEqual(items))
                DiscoverProfileFilter.ItemsSource = items.ToArray();
            var index = Math.Max(0, items.FindIndex(item => item.Id == discoverProfileId));
            if (DiscoverProfileFilter.SelectedIndex != index) DiscoverProfileFilter.SelectedIndex = index;
        }
        finally { syncingDiscoverProfiles = false; }
        DiscoverProfileFilter.Visibility = applies ? Visibility.Visible : Visibility.Collapsed;
    }

    private async void DiscoverProfileChanged(object sender, SelectionChangedEventArgs e)
    {
        if (!ready || syncingDiscoverProfiles) return;
        discoverProfileId = DiscoverTargetProfile;
        UpdateDiscoverFilters();
        await SubmitDiscoverSearch();
    }

    // Профіль уже задає версію та завантажувач, тож власні фільтри потрібні лише без нього.
    private bool UsesVersionFilter => IsCurseForge || discoverKind == "modpack" ||
        (discoverKind != "server" && DiscoverTargetProfile is null);
    private bool UsesLoaderFilter => UsesVersionFilter && discoverKind is "modpack" or "mod";

    private void UpdateDiscoverFilters()
    {
        RefreshDiscoverProfiles();
        DiscoverPackFilters.Visibility = UsesVersionFilter ? Visibility.Visible : Visibility.Collapsed;
        DiscoverLoader.Visibility = UsesLoaderFilter ? Visibility.Visible : Visibility.Collapsed;
        DiscoverPopularity.Content = Tr(discoverKind == "server" ? "За активністю гравців" : "За завантаженнями");
        DiscoverOpenLink.Visibility = IsCurseForge ? Visibility.Collapsed : Visibility.Visible;
        DiscoverQuery.PlaceholderText = IsCurseForge ? Tr("Знайти на CurseForge") : Tr("Знайти на Modrinth");
    }

    private async void DiscoverCategoryChanged(SelectorBar sender, SelectorBarSelectionChangedEventArgs e)
    {
        if (!ready || DiscoverCategories.SelectedItem is not { Tag: string kind } || discoverKind == kind) return;
        discoverKind = kind;
        UpdateDiscoverFilters();
        await SubmitDiscoverSearch();
    }

    private SearchSpec CurrentDiscoverSearch()
    {
        var kind = discoverKind;
        return new SearchSpec(DiscoverQuery.Text.Trim(), kind, DiscoverTargetProfile,
            (DiscoverSort.SelectedItem as ComboBoxItem)?.Tag as string,
            UsesVersionFilter ? DiscoverGameVersion.Text.Trim() : null,
            UsesLoaderFilter ? (DiscoverLoader.SelectedItem as ComboBoxItem)?.Tag as string : null, IsCurseForge);
    }

    private Task SubmitDiscoverSearch()
    {
        var search = CurrentDiscoverSearch();
        return DiscoverAction(() => SearchDiscover(search, 0));
    }

    private async void DiscoverPrevious(object sender, RoutedEventArgs e)
    {
        if (discoverSearch is { } search && currentOffset > 0)
        {
            var offset = currentOffset >= 20 ? currentOffset - 20 : 0;
            await DiscoverAction(() => SearchDiscover(search, offset));
        }
    }

    private async void DiscoverNext(object sender, RoutedEventArgs e)
    {
        if (discoverSearch is { } search && discoverOffset is uint offset)
            await DiscoverAction(() => SearchDiscover(search, offset));
    }

    private async Task SearchDiscover(SearchSpec search, uint offset)
    {
        lastDiscoverRequest = (search, offset);
        DiscoverStatus.Text = "";
        DiscoverErrorState.Visibility = Visibility.Collapsed;
        DiscoverProgress.Visibility = Visibility.Visible;
        DiscoverResults.IsEnabled = DiscoverResultsGrid.IsEnabled = false;
        DiscoverBack.IsEnabled = DiscoverMore.IsEnabled = false;
        SearchPage page;
        try
        {
            page = await core.Call<SearchPage>(new
            {
                method = "discover", action = "search", query = search.Query,
                source = search.CurseForge ? "curseforge" : "modrinth",
                kind = search.Kind, profile = search.Profile, offset = offset.ToString(System.Globalization.CultureInfo.InvariantCulture),
                sort = search.Sort, game_version = search.GameVersion, loader = search.Loader
            });
        }
        catch (Exception error)
        {
            ClearDiscoverResults();
            if (error is CoreLockedException) throw;
            DiscoverErrorText.Text = error.Message;
            DiscoverErrorState.Visibility = Visibility.Visible;
            return;
        }
        finally
        {
            DiscoverResults.IsEnabled = DiscoverResultsGrid.IsEnabled = true;
            DiscoverProgress.Visibility = Visibility.Collapsed;
        }
        if (search.Kind != discoverKind || search.CurseForge != IsCurseForge) return;
        discoverSearch = search;
        currentOffset = offset;
        discoverOffset = page.next_offset;
        DiscoverResults.ItemsSource = page.hits;
        DiscoverResultsGrid.ItemsSource = page.hits;
        hasDiscoverHits = page.hits.Length > 0;
        ApplyDiscoverViewMode(discoverViewMode, save: false);
        DiscoverEmptyState.Visibility = hasDiscoverHits ? Visibility.Collapsed : Visibility.Visible;
        DiscoverCountText.Text = Tr("Знайдено на сторінці: {0}", page.hits.Length);
        if (hasDiscoverHits) FadeIn(ActiveDiscoverResults);
        var number = offset == 0 ? 1 : (offset - 1) / 20 + 2;
        DiscoverCurrentPage.Text = number.ToString();
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(DiscoverCurrentPage, Tr("Поточна сторінка {0}", number));
        DiscoverBack.Content = (number - 1).ToString();
        DiscoverMore.Content = (number + 1).ToString();
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(DiscoverBack, Tr("Сторінка {0}", number - 1));
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(DiscoverMore, Tr("Сторінка {0}", number + 1));
        DiscoverBack.Visibility = offset > 0 ? Visibility.Visible : Visibility.Collapsed;
        DiscoverMore.Visibility = discoverOffset.HasValue ? Visibility.Visible : Visibility.Collapsed;
        DiscoverPagination.Visibility = offset > 0 || discoverOffset.HasValue || hasDiscoverHits ? Visibility.Visible : Visibility.Collapsed;
        DiscoverBack.IsEnabled = offset > 0;
        DiscoverMore.IsEnabled = discoverOffset.HasValue;
        DiscoverStatus.Text = "";
    }

    private (SearchSpec Search, uint Offset)? lastDiscoverRequest;

    private async void RetryDiscoverSearch(object sender, RoutedEventArgs e)
    {
        if (lastDiscoverRequest is { } request)
            await DiscoverAction(() => SearchDiscover(request.Search, request.Offset));
    }

    private void ClearDiscoverResults()
    {
        discoverSearch = null;
        discoverOffset = null;
        hasDiscoverHits = false;
        DiscoverPagination.Visibility = Visibility.Collapsed;
        DiscoverEmptyState.Visibility = Visibility.Collapsed;
        DiscoverResults.Visibility = Visibility.Collapsed;
        DiscoverResultsGrid.Visibility = Visibility.Collapsed;
        DiscoverResults.ItemsSource = null;
        DiscoverResultsGrid.ItemsSource = null;
        DiscoverCountText.Text = "";
        DiscoverBack.IsEnabled = false;
        DiscoverMore.IsEnabled = false;
    }

    private async void ResetDiscoverFilters(object sender, RoutedEventArgs e)
    {
        resettingDiscoverFilters = true;
        try
        {
            DiscoverQuery.Text = "";
            DiscoverSort.SelectedIndex = 0;
            DiscoverGameVersion.Text = "";
            DiscoverLoader.SelectedIndex = 0;
            discoverProfileId = null;
            UpdateDiscoverFilters();
        }
        finally
        {
            resettingDiscoverFilters = false;
        }
        await SubmitDiscoverSearch();
    }

    private async void SelectDiscoverResult(object sender, ItemClickEventArgs e)
    {
        if (e.ClickedItem is not DiscoverHit hit || discoverSearch is not { } search || search.Kind != discoverKind) return;
        if (search.CurseForge)
        {
            if (Uri.TryCreate(hit.url, UriKind.Absolute, out var url) && url.Scheme == "https" && url.Host == "www.curseforge.com")
                await Windows.System.Launcher.LaunchUriAsync(url);
            return;
        }
        await DiscoverAction(() => search.Kind == "server" ? ShowCatalogServer(hit)
            : ShowProject(hit.id, hit.name, search.Kind, search.Profile, null, hit.author));
    }

    private Task ShowCatalogServer(DiscoverHit server)
    {
        var defaultProfile = SelectedProfile ?? library.FirstOrDefault();
        var content = BeginProjectPage(server.name, server.author, server.description, server.icon, null, server.url);
        if (server.address is { } address)
            content.Children.Add(new TextBlock { Text = address, IsTextSelectionEnabled = true });
        if (library.Length == 0)
        {
            ProjectStickyAction.Content = null;
            content.Children.Add(new TextBlock { Text = Tr("Створіть профіль, щоб додати або приєднатися до сервера.") });
            return Task.CompletedTask;
        }
        var picker = new ComboBox
        {
            Header = Tr("Профіль"),
            ItemsSource = library,
            DisplayMemberPath = nameof(Profile.name),
            SelectedItem = defaultProfile,
            MinWidth = 220,
        };
        content.Children.Add(picker);
        Profile? ChosenProfile() => picker.SelectedItem as Profile;
        bool CanAct() => ChosenProfile() is { running: false, quarantined: false } && !string.IsNullOrWhiteSpace(server.address);
        var add = new Button { Content = Tr("Додати сервер"), IsEnabled = CanAct() };
        var join = new Button { Content = Tr("Приєднатися"), IsEnabled = CanAct() };
        if (Application.Current.Resources.TryGetValue("AccentButtonStyle", out var accentStyle) && accentStyle is Style style)
            join.Style = style;
        var stickyJoin = new Button { Content = Tr("Приєднатися"), IsEnabled = CanAct() };
        if (accentStyle is Style stickyStyle)
            stickyJoin.Style = stickyStyle;
        ProjectStickyAction.Content = stickyJoin;
        void UpdateButtons()
        {
            var enabled = CanAct();
            add.IsEnabled = join.IsEnabled = stickyJoin.IsEnabled = enabled;
        }
        picker.SelectionChanged += (_, _) => UpdateButtons();
        Task AddServer() => DiscoverAction(async () =>
        {
            if (ChosenProfile() is not { } chosen || !add.IsEnabled || ProjectPage.Visibility != Visibility.Visible) return;
            add.IsEnabled = join.IsEnabled = stickyJoin.IsEnabled = false;
            try
            {
                await core.Call<JsonElement>(new { method = "save_server", id = chosen.id, name = server.name, address = server.address });
                serverViewKey = null;
                if (projectNotice is { } notice) notice.Text = Tr("Сервер додано.");
            }
            catch { UpdateButtons(); throw; }
        });
        Task JoinServer() => DiscoverAction(async () =>
        {
            if (ChosenProfile() is not { } chosen || !join.IsEnabled || ProjectPage.Visibility != Visibility.Visible) return;
            add.IsEnabled = join.IsEnabled = stickyJoin.IsEnabled = false;
            try
            {
                await core.Call<JsonElement>(new { method = "join_server_address", id = chosen.id, address = server.address });
                if (projectNotice is { } notice) notice.Text = Tr("Запускаємо Minecraft…");
            }
            finally { UpdateButtons(); }
        });
        add.Click += async (_, _) => await AddServer();
        join.Click += async (_, _) => await JoinServer();
        stickyJoin.Click += async (_, _) => await JoinServer();
        var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        actions.Children.Add(add);
        actions.Children.Add(join);
        content.Children.Add(actions);
        return Task.CompletedTask;
    }

    private async void OpenLinkClick(object sender, RoutedEventArgs e)
    {
        var input = new TextBox { PlaceholderText = "https://modrinth.com/modpack/…" };
        await DiscoverAction(async () =>
        {
            if (await ShowDialogAsync(Editor(Tr("Відкрити посилання Modrinth"), input, Tr("Відкрити"))) == ContentDialogResult.Primary)
                await ResolveAndShowLink(input.Text);
        });
    }

    internal Task OpenProjectLink(string url) => DiscoverAction(() => ResolveAndShowLink(url));

    private async Task ResolveAndShowLink(string url)
    {
        ShowDiscoverPage();
        DiscoverStatus.Text = Tr("Відкриваємо посилання…");
        var linked = await core.Call<LinkedProject>(new { method = "discover", action = "resolve_link", url });
        await ShowProject(linked.id, linked.name, linked.kind,
            linked.kind == "modpack" ? null : SelectedProfile?.id, linked.preferred_version);
    }

    private TextBlock? projectNotice;
    private bool projectHeaderShown;
    private Storyboard? projectHeaderAnimation;

    private void ProjectScrollChanged(object sender, ScrollViewerViewChangedEventArgs e)
    {
        var threshold = ProjectContent.Children.FirstOrDefault() is FrameworkElement hero ? hero.ActualHeight : 350;
        var show = ProjectScroll.VerticalOffset >= threshold && threshold > 0;
        if (show == projectHeaderShown) return;
        projectHeaderShown = show;
        projectHeaderAnimation?.Stop();
        projectHeaderAnimation = null;
        ProjectStickyHeader.IsHitTestVisible = show;

        if (!UiSettings.AnimationsEnabled)
        {
            ProjectStickyHeader.Visibility = show ? Visibility.Visible : Visibility.Collapsed;
            return;
        }

        if (show) ProjectStickyHeader.Visibility = Visibility.Visible;
        Timeline fade = show ? new FadeInThemeAnimation() : new FadeOutThemeAnimation();
        Storyboard.SetTarget(fade, ProjectStickyHeader);
        var storyboard = new Storyboard();
        storyboard.Children.Add(fade);
        projectHeaderAnimation = storyboard;
        storyboard.Completed += (_, _) =>
        {
            if (projectHeaderAnimation != storyboard) return;
            if (!projectHeaderShown) ProjectStickyHeader.Visibility = Visibility.Collapsed;
            storyboard.Stop();
            projectHeaderAnimation = null;
        };
        storyboard.Begin();
    }

    private StackPanel BeginProjectPage(string title, string? subtitle, string description, string? icon, string? banner, string? url)
    {
        discoverScrollOffset = FindScrollViewer(ActiveDiscoverResults)?.VerticalOffset ?? 0;
        ProjectContent.Children.Clear();
        DiscoverPage.Visibility = Visibility.Collapsed;
        ProjectPage.Visibility = Visibility.Visible;
        projectHeaderAnimation?.Stop();
        projectHeaderAnimation = null;
        projectHeaderShown = false;
        ProjectStickyHeader.Visibility = Visibility.Collapsed;
        ProjectScroll.ChangeView(null, 0, null, true);
        ProjectStickyTitle.Text = title;
        ProjectStickyLink.Content = ModrinthIconLink(url);
        ProjectStickySubtitle.Text = subtitle ?? "";
        ProjectStickyIcon.Source = ProjectImage(icon, 88)?.Source;
        ProjectStickyIcon.Visibility = ProjectStickyIcon.Source is null ? Visibility.Collapsed : Visibility.Visible;
        ProjectStickyAction.Content = null;
        FadeIn(ProjectPage);
        var hasBanner = Uri.TryCreate(banner, UriKind.Absolute, out var artwork) && artwork.Scheme == Uri.UriSchemeHttps;
        var hero = new Grid { MinHeight = hasBanner ? 350 : 0, CornerRadius = new CornerRadius(16), Background = ProjectPage.Background };
        if (hasBanner)
        {
            hero.Background = new ImageBrush
            {
                ImageSource = new BitmapImage(artwork),
                Stretch = Stretch.UniformToFill, AlignmentX = AlignmentX.Center, AlignmentY = AlignmentY.Center,
            };
            var shade = (ProjectPage.Background as SolidColorBrush)?.Color
                ?? (ProjectPage.ActualTheme == ElementTheme.Dark ? Microsoft.UI.Colors.Black : Microsoft.UI.Colors.White);
            var fade = new LinearGradientBrush
            {
                StartPoint = new Windows.Foundation.Point(0, 0),
                EndPoint = new Windows.Foundation.Point(1, 0),
            };
            fade.GradientStops.Add(new GradientStop { Color = shade, Offset = 0 });
            fade.GradientStops.Add(new GradientStop { Color = Windows.UI.Color.FromArgb(232, shade.R, shade.G, shade.B), Offset = .45 });
            fade.GradientStops.Add(new GradientStop { Color = Windows.UI.Color.FromArgb(0, shade.R, shade.G, shade.B), Offset = 1 });
            hero.Children.Add(new Border { Background = fade, IsHitTestVisible = false });
        }
        var header = new StackPanel { Spacing = 10, Padding = hasBanner ? new Thickness(0, 24, 24, 24) : new Thickness(0), MaxWidth = 540,
            HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Bottom };
        if (ProjectImage(icon, 88) is { } logo)
        {
            logo.Width = logo.Height = 68;
            logo.HorizontalAlignment = HorizontalAlignment.Left;
            header.Children.Add(logo);
        }
        var titleRow = new Grid { ColumnSpacing = 6, HorizontalAlignment = HorizontalAlignment.Left };
        titleRow.ColumnDefinitions.Add(new ColumnDefinition());
        titleRow.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        titleRow.Children.Add(new TextBlock { Text = title, FontSize = 32, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
            TextWrapping = TextWrapping.Wrap, VerticalAlignment = VerticalAlignment.Center });
        if (ModrinthIconLink(url) is { } projectLink)
        {
            Grid.SetColumn(projectLink, 1);
            titleRow.Children.Add(projectLink);
        }
        header.Children.Add(titleRow);
        if (!string.IsNullOrWhiteSpace(subtitle)) header.Children.Add(new TextBlock { Text = subtitle });
        header.Children.Add(new TextBlock { Text = description, TextWrapping = TextWrapping.Wrap });
        var notice = new TextBlock { TextWrapping = TextWrapping.Wrap };
        projectNotice = notice;
        ProjectStickyStatus.Text = "";
        ProjectStickyStatus.Visibility = Visibility.Collapsed;
        notice.RegisterPropertyChangedCallback(TextBlock.TextProperty, (_, _) =>
        {
            if (projectNotice != notice) return;
            ProjectStickyStatus.Text = notice.Text;
            ProjectStickyStatus.Visibility = string.IsNullOrEmpty(notice.Text) ? Visibility.Collapsed : Visibility.Visible;
        });
        header.Children.Add(projectNotice);
        hero.Children.Add(header);
        ProjectContent.Children.Add(hero);
        return header;
    }

    private static ScrollViewer ProjectMetadata(ProjectDetails details)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 14 };
        void Add(Symbol symbol, string value, string label)
        {
            var item = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 5 };
            item.Children.Add(new SymbolIcon(symbol));
            item.Children.Add(new TextBlock { Text = value, VerticalAlignment = VerticalAlignment.Center });
            ToolTipService.SetToolTip(item, label);
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(item, label);
            row.Children.Add(item);
        }

        var downloads = FormatCompactCount(details.downloads);
        Add(Symbol.Download, downloads, Tr("{0:N0} завантажень", details.downloads));
        Add(Symbol.Document, details.license_id ?? Tr("Ліцензія"), Tr("Ліцензія: {0}", details.license));
        Add(Symbol.Calendar, details.updated, Tr("Оновлено {0}", details.updated));
        return new ScrollViewer
        {
            Content = row, HorizontalScrollMode = ScrollMode.Enabled,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Hidden,
            VerticalScrollMode = ScrollMode.Disabled, VerticalScrollBarVisibility = ScrollBarVisibility.Disabled
        };
    }

    private static HyperlinkButton? ModrinthIconLink(string? address)
    {
        if (!Uri.TryCreate(address, UriKind.Absolute, out var url) || url.Scheme != Uri.UriSchemeHttps)
            return null;

        var link = new HyperlinkButton
        {
            NavigateUri = url, Content = new SymbolIcon(Symbol.Link),
            Padding = new Thickness(6), VerticalAlignment = VerticalAlignment.Center
        };
        var label = Tr("Відкрити на Modrinth");
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(link, label);
        ToolTipService.SetToolTip(link, label);
        return link;
    }

    private static Image? ProjectImage(string? url, int decodeWidth) =>
        Uri.TryCreate(url, UriKind.Absolute, out var uri) && uri.Scheme == Uri.UriSchemeHttps
            ? new Image { Source = new BitmapImage(uri) { DecodePixelWidth = decodeWidth },
                Stretch = Microsoft.UI.Xaml.Media.Stretch.UniformToFill } : null;

    private async Task ShowProject(string id, string name, string kind, string? profile,
        string? preferredVersion, string? author = null)
    {
        DiscoverStatus.Text = Tr("Завантажуємо проєкт…");
        var details = await core.Call<ProjectDetails>(new { method = "discover", action = "project", project = id, kind });
        var isModpack = kind == "modpack";
        var versions = isModpack
            ? await core.Call<DiscoverVersion[]>(new { method = "discover", action = "versions", project = id, kind, profile })
            : Array.Empty<DiscoverVersion>();
        if (DiscoverPage.Visibility != Visibility.Visible) return;
        var header = BeginProjectPage(name, author, details.description, details.icon,
            details.gallery ?? details.gallery_images?.FirstOrDefault(), details.url);
        var notice = projectNotice!;
        header.Children.Add(ProjectMetadata(details));
        if (!isModpack)
        {
            if (library.Length == 0)
            {
                notice.Text = Tr("Профілів ще немає.");
            }
            else
            {
                var install = new Button { Content = Tr("Встановити") };
                if (Application.Current.Resources.TryGetValue("AccentButtonStyle", out var accentStyle) && accentStyle is Style style)
                    install.Style = style;
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(install, Tr("Встановити"));
                var stickyInstall = new Button { Content = Tr("Встановити") };
                if (accentStyle is Style stickyStyle)
                    stickyInstall.Style = stickyStyle;
                ProjectStickyAction.Content = stickyInstall;
                install.Click += async (_, _) => await ShowInstallProfileModalAsync(id, name, kind, preferredVersion);
                stickyInstall.Click += async (_, _) => await ShowInstallProfileModalAsync(id, name, kind, preferredVersion);
                header.Children.Add(new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0, 24, 0, 0), Children = { install } });
            }
        }
        else if (versions.Length == 0)
        {
            notice.Text = Tr("Сумісних версій немає.");
        }
        else
        {
            var picker = new ComboBox { ItemsSource = versions, DisplayMemberPath = "Label", HorizontalAlignment = HorizontalAlignment.Stretch };
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(picker, Tr("Версія"));
            picker.SelectedItem = preferredVersion is null ? versions.FirstOrDefault() : versions.FirstOrDefault(item => item.id == preferredVersion);
            if (picker.SelectedItem is null) notice.Text = Tr("Версія за посиланням недоступна. Можна вибрати іншу.");
            var install = new Button { Content = Tr("Встановити"), IsEnabled = picker.SelectedItem is not null };
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(install, Tr("Встановити"));
            var stickyInstall = new Button { Content = Tr("Встановити") };
            if (Application.Current.Resources.TryGetValue("AccentButtonStyle", out var accentStyle) && accentStyle is Style accent)
                install.Style = stickyInstall.Style = accent;
            ProjectStickyAction.Content = stickyInstall;
            var progress = new ProgressRing
            {
                Width = 24, Height = 24, Visibility = Visibility.Collapsed,
                HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Center
            };
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(progress, Tr("Встановлюємо…"));
            var installArea = new Grid { HorizontalAlignment = HorizontalAlignment.Left };
            installArea.Children.Add(install);
            installArea.Children.Add(progress);
            void ShowVersion()
            {
                stickyInstall.IsEnabled = install.IsEnabled = picker.SelectedItem is not null;
                ToolTipService.SetToolTip(picker, (picker.SelectedItem as DiscoverVersion)?.Label);
            }
            picker.SelectionChanged += (_, _) => ShowVersion();
            ShowVersion();
            Task InstallVersion() => DiscoverAction(async () =>
            {
                if (!install.IsEnabled || picker.SelectedItem is not DiscoverVersion version ||
                    ProjectPage.Visibility != Visibility.Visible || projectNotice != notice) return;
                picker.IsEnabled = install.IsEnabled = stickyInstall.IsEnabled = false;
                stickyInstall.Content = Tr("Встановлюємо…");
                notice.Text = Tr("Встановлюємо…");
                install.Opacity = 0;
                progress.Visibility = Visibility.Visible;
                progress.IsActive = true;
                FadeIn(progress);
                try
                {
                    await core.Call<JsonElement>(new { method = "discover", action = "install", project = id, version = version.id, kind, profile });
                    loadedTab = null;
                    notice.Text = "";
                    ShowAppToast(Tr("Модпак додано до черги."));
                }
                finally
                {
                    progress.IsActive = false;
                    progress.Visibility = Visibility.Collapsed;
                    install.Opacity = 1;
                    FadeIn(install);
                    picker.IsEnabled = true;
                    stickyInstall.Content = Tr("Встановити");
                    ShowVersion();
                }
            });
            install.Click += async (_, _) => await InstallVersion();
            stickyInstall.Click += async (_, _) => await InstallVersion();
            var controls = new Grid { ColumnSpacing = 8, MaxWidth = 492 };
            controls.ColumnDefinitions.Add(new ColumnDefinition());
            controls.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            Grid.SetColumn(installArea, 1);
            controls.Children.Add(picker);
            controls.Children.Add(installArea);
            controls.Margin = new Thickness(0, 24, 0, 0);
            header.Children.Add(controls);
        }

        var gallery = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12 };
        var originals = details.gallery_originals ?? [];
        var galleryItems = (details.gallery_images ?? [])
            .Select((address, index) => (
                Thumbnail: address,
                Original: index < originals.Length
                    && Uri.TryCreate(originals[index], UriKind.Absolute, out var origUri)
                    && origUri.Scheme == Uri.UriSchemeHttps
                    ? originals[index]
                    : address))
            .Where(item => Uri.TryCreate(item.Thumbnail, UriKind.Absolute, out var uri) && uri.Scheme == Uri.UriSchemeHttps)
            .ToArray();
        var screenshots = galleryItems.Select(item => item.Original).ToArray();
        for (var index = 0; index < screenshots.Length; index++)
        {
            var position = index;
            var image = ProjectImage(galleryItems[position].Thumbnail, 480)!;
            image.Width = 280;
            image.Height = 156;
            var thumbnail = new Button { Content = image, Padding = new Thickness(0) };
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(thumbnail, Tr("Відкрити скриншот {0}", position + 1));
            thumbnail.Click += async (_, _) =>
            {
                try { await ViewProjectScreenshots(screenshots, position); }
                catch (Exception ex)
                {
                    Program.WriteCrashLog("ViewProjectScreenshots", ex);
                    ShowAppToast(ex.Message, InfoBarSeverity.Error);
                }
            };
            gallery.Children.Add(thumbnail);
        }
        if (gallery.Children.Count > 0)
        {
            ProjectContent.Children.Add(new TextBlock { Text = Tr("Скриншоти"), FontSize = 20 });
            ProjectContent.Children.Add(new ScrollViewer { Content = gallery, HorizontalScrollMode = ScrollMode.Enabled,
                HorizontalScrollBarVisibility = ScrollBarVisibility.Auto, VerticalScrollMode = ScrollMode.Disabled });
        }
        if (!string.IsNullOrWhiteSpace(details.body))
        {
            ProjectContent.Children.Add(new TextBlock { Text = Tr("Опис"), FontSize = 20 });
            Uri.TryCreate(details.url, UriKind.Absolute, out var projectUrl);
            ProjectContent.Children.Add(ProjectMarkdown.Render(details.body, projectUrl, ApplyResourceStyle));
        }
        DiscoverStatus.Text = "";
    }

    private async Task ShowInstallProfileModalAsync(string projectId, string projectName, string kind, string? preferredVersion)
    {
        var errorText = new TextBlock
        {
            TextWrapping = TextWrapping.Wrap,
            Visibility = Visibility.Collapsed
        };
        ApplyResourceStyle(errorText, "DynamicCriticalTextStyle");
        var rows = new StackPanel { Spacing = 8 };
        foreach (var profile in library.OrderBy(p => p.name, NaturalComparer.Instance))
        {
            var grid = new Grid { ColumnSpacing = 12 };
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

            var iconBox = new Border
            {
                Width = 36,
                Height = 36,
                CornerRadius = new CornerRadius(8),
                VerticalAlignment = VerticalAlignment.Center
            };
            ApplyResourceStyle(iconBox, "DynamicSubtleBorderStyle");
            iconBox.Child = profile.IconSource is { } img
                ? new Image { Source = img, Stretch = Stretch.UniformToFill }
                : new TextBlock
                {
                    Text = profile.Initials, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
                    Foreground = new SolidColorBrush(Microsoft.UI.Colors.White),
                    HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center
                };
            if (profile.IconSource is null) iconBox.Background = profile.TileBrush;
            grid.Children.Add(iconBox);

            var info = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Spacing = 2 };
            info.Children.Add(new TextBlock
            {
                Text = profile.name,
                FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
                TextTrimming = TextTrimming.CharacterEllipsis
            });
            info.Children.Add(new TextBlock
            {
                Text = $"{profile.version} · {FormatLoaderName(profile.loader)}",
                FontSize = 12,
                Opacity = 0.68
            });
            Grid.SetColumn(info, 1);
            grid.Children.Add(info);

            FrameworkElement trailing;
            if (profile.running)
            {
                trailing = new TextBlock { Text = Tr("Запущено"), Opacity = 0.65, VerticalAlignment = VerticalAlignment.Center };
            }
            else if (profile.quarantined)
            {
                trailing = new TextBlock { Text = Tr("Несумісно"), Opacity = 0.65, VerticalAlignment = VerticalAlignment.Center };
            }
            else
            {
                var btn = new Button { Content = Tr("Встановити"), VerticalAlignment = VerticalAlignment.Center };
                if (Application.Current.Resources.TryGetValue("AccentButtonStyle", out var accentStyle) && accentStyle is Style style)
                    btn.Style = style;
                btn.Click += async (_, _) =>
                {
                    btn.IsEnabled = false;
                    btn.Content = Tr("Встановлюємо…");
                    errorText.Text = "";
                    errorText.Visibility = Visibility.Collapsed;
                    try
                    {
                        var versions = await core.Call<DiscoverVersion[]>(new
                        {
                            method = "discover", action = "versions", project = projectId, kind, profile = profile.id
                        });
                        var chosen = preferredVersion is not null
                            ? versions.FirstOrDefault(v => v.id == preferredVersion) ?? versions.FirstOrDefault()
                            : versions.FirstOrDefault();
                        if (chosen is null)
                        {
                            btn.Content = Tr("Несумісно");
                            return;
                        }
                        await core.Call<JsonElement>(new
                        {
                            method = "discover", action = "install", project = projectId, version = chosen.id, kind, profile = profile.id
                        });
                        loadedTab = null;
                        btn.Content = Tr("Встановлено");
                        ShowAppToast(Tr("Контент встановлено."));
                    }
                    catch (Exception ex)
                    {
                        btn.IsEnabled = true;
                        btn.Content = Tr("Встановити");
                        errorText.Text = ex.Message;
                        errorText.Visibility = Visibility.Visible;
                    }
                };
                trailing = btn;
            }
            Grid.SetColumn(trailing, 2);
            grid.Children.Add(trailing);

            var card = new Border
            {
                BorderThickness = new Thickness(1),
                CornerRadius = new CornerRadius(8),
                Padding = new Thickness(12, 10, 12, 10),
                Child = grid
            };
            ApplyResourceStyle(card, "DynamicCardBorderStyle");
            rows.Children.Add(card);
        }

        var container = new StackPanel { Spacing = 10, MinWidth = 420 };
        container.Children.Add(errorText);
        container.Children.Add(new ScrollViewer { MaxHeight = 400, Content = rows });

        var dialog = new ContentDialog
        {
            RequestedTheme = Layout.ActualTheme,
            XamlRoot = Layout.XamlRoot,
            Title = Tr("Встановити {0}", projectName),
            Content = container,
            CloseButtonText = Tr("Закрити"),
        };
        await ShowDialogAsync(dialog);
    }

    // Локальні файли дозволені лише для скриншотів профілю: адреси з каталогу приходять з мережі.
    private async Task ViewProjectScreenshots(string[] screenshots, int position, bool localFiles = false)
    {
        var scheme = localFiles ? Uri.UriSchemeFile : Uri.UriSchemeHttps;
        var validScreenshots = screenshots
            .Select(path => Uri.TryCreate(path, UriKind.Absolute, out var uri) && uri.Scheme == scheme ? uri : null)
            .Where(uri => uri is not null)
            .Select(uri => uri!)
            .ToArray();
        if (validScreenshots.Length == 0) return;
        position = Math.Clamp(position, 0, validScreenshots.Length - 1);
        var root = Layout.XamlRoot;
        var flipView = new FlipView
        {
            ItemsSource = validScreenshots.Select(uri => new Image
            {
                Source = new BitmapImage(uri),
                Stretch = Stretch.Uniform
            }).ToArray(),
            SelectedIndex = position
        };

        var count = new TextBlock { VerticalAlignment = VerticalAlignment.Center, Opacity = 0.75 };
        var thumbRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        var thumbBorders = new List<Border>(validScreenshots.Length);
        for (var i = 0; i < validScreenshots.Length; i++)
        {
            var idx = i;
            var thumbImg = new Image
            {
                Source = new BitmapImage(validScreenshots[idx]) { DecodePixelWidth = 220 },
                Stretch = Stretch.UniformToFill
            };
            var thumbBtn = new Button
            {
                Content = thumbImg,
                Padding = new Thickness(0),
                Width = 88,
                Height = 50,
                CornerRadius = new CornerRadius(6)
            };
            thumbBtn.Click += (_, _) => flipView.SelectedIndex = idx;
            var border = new Border
            {
                CornerRadius = new CornerRadius(8),
                BorderThickness = new Thickness(2),
                Padding = new Thickness(1),
                Child = thumbBtn
            };
            thumbBorders.Add(border);
            thumbRow.Children.Add(border);
        }
        var filmstrip = new ScrollViewer
        {
            Content = thumbRow,
            HorizontalScrollMode = ScrollMode.Enabled,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Auto,
            VerticalScrollMode = ScrollMode.Disabled,
            Visibility = screenshots.Length > 1 ? Visibility.Visible : Visibility.Collapsed
        };

        var content = new Grid { RowSpacing = 12 };
        content.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        content.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        content.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        Grid.SetRow(flipView, 0);
        Grid.SetRow(filmstrip, 1);
        Grid.SetRow(count, 2);
        count.HorizontalAlignment = HorizontalAlignment.Center;
        content.Children.Add(flipView);
        content.Children.Add(filmstrip);
        content.Children.Add(count);

        var dialog = new ContentDialog
        {
            RequestedTheme = Layout.ActualTheme,
            XamlRoot = root,
            Title = Tr("Скриншоти"),
            Content = content,
            CloseButtonText = Tr("Закрити"),
            DefaultButton = ContentDialogButton.Close
        };
        dialog.Resources["ContentDialogMaxWidth"] = 1120d;

        void FitViewport()
        {
            content.Width = Math.Clamp(root.Size.Width - 96, 260, 1060);
            content.Height = Math.Clamp(root.Size.Height - 220, 180, 660);
        }
        void UpdateSelection()
        {
            var idx = Math.Clamp(flipView.SelectedIndex, 0, screenshots.Length - 1);
            count.Text = Tr("{0} із {1}", idx + 1, screenshots.Length);
            for (var i = 0; i < thumbBorders.Count; i++)
            {
                if (i == idx)
                    ApplyResourceStyle(thumbBorders[i], "DynamicAccentBorderStyle");
                else
                {
                    thumbBorders[i].Style = null;
                    thumbBorders[i].BorderBrush = new SolidColorBrush(Windows.UI.Color.FromArgb(0, 0, 0, 0));
                }
                thumbBorders[i].Opacity = i == idx ? 1.0 : 0.65;
            }
        }
        flipView.SelectionChanged += (_, _) => UpdateSelection();
        void OnRootChanged(XamlRoot sender, XamlRootChangedEventArgs args) => FitViewport();

        UpdateSelection();
        FitViewport();
        root.Changed += OnRootChanged;
        try { await ShowDialogAsync(dialog); }
        finally { root.Changed -= OnRootChanged; }
    }
}
