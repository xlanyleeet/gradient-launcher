using System.Text.Json;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.Storage.Pickers;
using WinRT.Interop;

using static Gradient.InterfaceText;

namespace Gradient;

public sealed partial class MainWindow
{
    public sealed record Account(string id, string name, bool selected, string? avatar_url, string? avatar_png = null, bool needs_reauth = false)
    {
        public string Label
        {
            get
            {
                var label = selected ? Tr("{0} · Основний", name) : name;
                return needs_reauth ? $"{label}{Tr(" · Потрібен вхід")}" : label;
            }
        }
    }

    private ContentDialog Editor(string title, object content, string action) => new()
    {
        RequestedTheme = Layout.ActualTheme,
        XamlRoot = Layout.XamlRoot,
        Title = title,
        Content = content,
        PrimaryButtonText = action,
        CloseButtonText = Tr("Скасувати"),
        DefaultButton = ContentDialogButton.Primary
    };

    public sealed record Group(string id, string name, bool selected);
    private sealed record ShortcutProfile(string id, string name, bool quarantined);

    private async void CreateProfileShortcut(object sender, RoutedEventArgs e) => await Run(async () =>
    {
        if (SelectedProfile is not { } profile) return;
        var link = await core.Call<string>(new { method = "create_profile_shortcut", id = profile.id });
        if (!Uri.TryCreate(link, UriKind.Absolute, out var shortcutUri)
            || !string.Equals(shortcutUri.Scheme, "gradient-native", StringComparison.OrdinalIgnoreCase)
            || link.Contains('\r') || link.Contains('\n'))
            throw new InvalidOperationException(Tr("Некоректне посилання ярлика."));
        var picker = new FileSavePicker { SuggestedStartLocation = PickerLocationId.Desktop,
            SuggestedFileName = "Gradient Minecraft" };
        picker.FileTypeChoices.Add(Tr("Ярлик Gradient"), new[] { ".url" });
        InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(this));
        var destination = await picker.PickSaveFileAsync();
        if (destination is null) return;
        RegisterGradientScheme();
        await Windows.Storage.FileIO.WriteTextAsync(destination, $"[InternetShortcut]\r\nURL={link}\r\n");
        Status.Text = Tr("Ярлик профілю збережено.");
    }, waitForCore: true);

    private Task OpenProfileShortcut(string url) => Run(async () =>
    {
        ShowLibrary();
        var target = await core.Call<ShortcutProfile>(new { method = "resolve_profile_shortcut", url });
        Search.Text = "";
        await Update();
        var profile = library.FirstOrDefault(entry => entry.id == target.id);
        if (profile is not null)
        {
            ShowProfile(profile.id);
            FilterProfiles();
            await LoadSelected();
        }
        if (target.quarantined || profile?.running == true)
        {
            Status.Text = target.quarantined ? Tr("Цей профіль заблоковано.") : Tr("Minecraft уже запущено.");
            return;
        }
        var dialog = Editor(Tr("Запустити Minecraft?"), target.name, Tr("Грати"));
        if (await ShowDialogAsync(dialog) == ContentDialogResult.Primary)
            await ApplyProfileChange(new { method = "play", id = target.id });
    }, waitForCore: true);

    private sealed record SkinPreview(
        string preview,
        string variant,
        string? texture = null,
        string? player_name = null,
        string? cape_texture = null);
    private sealed record SkinEntry(
        string texture_key,
        string? name,
        string? section,
        string variant,
        string? cape_id,
        string source,
        bool is_equipped,
        string? preview = null,
        string? texture = null);
    private sealed record CapeEntry(
        string id,
        string name,
        bool is_equipped,
        string? preview = null,
        string? texture = null);
    private sealed record SkinLibraryData(bool online, SkinEntry[] skins, CapeEntry[] capes);

    private async void ManageSkin(object sender, RoutedEventArgs e)
    {
        try
        {
            await OpenSkinsPageAsync();
        }
        catch (Exception ex)
        {
            Program.WriteCrashLog("ManageSkin", ex);
            ShowAppToast(ex.Message, InfoBarSeverity.Error);
        }
    }

    private static Task SetSkinPreview(Image image, SkinPreview preview) => SetPngSource(image, preview.preview);

    private static async Task<Microsoft.UI.Xaml.Media.Imaging.SoftwareBitmapSource> CreatePngSourceAsync(string png)
    {
        using var stream = new Windows.Storage.Streams.InMemoryRandomAccessStream();
        using (var writer = new Windows.Storage.Streams.DataWriter(stream))
        {
            writer.WriteBytes(Convert.FromBase64String(png));
            await writer.StoreAsync();
            writer.DetachStream();
        }
        stream.Seek(0);
        var decoder = await Windows.Graphics.Imaging.BitmapDecoder.CreateAsync(stream);
        using var softwareBitmap = await decoder.GetSoftwareBitmapAsync(
            Windows.Graphics.Imaging.BitmapPixelFormat.Bgra8,
            Windows.Graphics.Imaging.BitmapAlphaMode.Premultiplied);
        var source = new Microsoft.UI.Xaml.Media.Imaging.SoftwareBitmapSource();
        await source.SetBitmapAsync(softwareBitmap);
        return source;
    }

    private static async Task SetPngSource(Image image, string png) =>
        image.Source = await CreatePngSourceAsync(png);

    private async void OpenProfileFolder(object sender, RoutedEventArgs e)
    {
        if (SelectedProfile is { } profile) await OpenProfileFolderAsync(profile);
    }

    // Лише читання: не чекає, поки ядро завершить запуск чи встановлення.
    private Task OpenProfileFolderAsync(Profile profile) => RunAction($"profile_folder/{profile.id}", async () =>
    {
        var path = await core.Call<string>(new { method = "profile_folder", id = profile.id });
        var folder = await Windows.Storage.StorageFolder.GetFolderFromPathAsync(path);
        if (!await Windows.System.Launcher.LaunchFolderAsync(folder))
            ShowAppToast(Tr("Не вдалося відкрити папку профілю."), InfoBarSeverity.Error);
    }, waitForCore: false);

    private async void ProfileGroups(object sender, RoutedEventArgs e)
    {
        try
        {
            if (SelectedProfile is not { } profile) return;
            Group[]? groups = null;
            await Run(async () =>
            {
                groups = await core.Call<Group[]>(new { method = "groups", id = profile.id });
            }, waitForCore: true);
            if (groups is null) return;

            var form = new StackPanel { Spacing = 8 };
            foreach (var group in groups)
                form.Children.Add(new CheckBox { Content = group.name, Tag = group.id, IsChecked = group.selected });
            var name = new TextBox { Header = Tr("Нова група"), PlaceholderText = Tr("Назва групи") };
            form.Children.Add(name);
            var dialog = Editor(Tr("Групи профілю"), new ScrollViewer { Content = form, MaxHeight = 380 }, Tr("Зберегти"));
            if (await ShowDialogAsync(dialog) != ContentDialogResult.Primary) return;
            var selected = form.Children.OfType<CheckBox>().Where(group => group.IsChecked == true)
                .Select(group => (string)group.Tag).ToList();
            await Run(async () =>
            {
                if (!string.IsNullOrWhiteSpace(name.Text))
                {
                    var group = await core.Call<Group>(new { method = "create_group", name = name.Text });
                    selected.Add(group.id);
                }
                await ApplyProfileChange(new { method = "set_groups", id = profile.id, groups = selected });
            }, waitForCore: true);
        }
        catch (Exception error)
        {
            Program.WriteCrashLog("ProfileGroups", error);
            ShowAppToast(error.Message, InfoBarSeverity.Error);
        }
    }

    private async void CreateProfile(object sender, RoutedEventArgs e)
    {
        try
        {
            ShowLibrary();
            string[]? versions = null;
            await Run(async () =>
            {
                versions = await core.Call<string[]>(new { method = "game_versions", include_snapshots = false });
            }, waitForCore: true);
            if (versions is null) return;

            var name = new TextBox { Header = Tr("Назва"), PlaceholderText = Tr("Мій профіль") };
            var snapshots = new CheckBox { Content = Tr("Показувати знімки (Snapshots)") };
            var version = new ComboBox { Header = "Minecraft", ItemsSource = versions, SelectedIndex = versions.Length == 0 ? -1 : 0, HorizontalAlignment = HorizontalAlignment.Stretch };
            var loaders = new[] { "Vanilla", "Fabric", "Forge", "NeoForge", "Quilt", "Horizon (Rust)" };
            var loader = new ComboBox { Header = Tr("Завантажувач"), ItemsSource = loaders, SelectedIndex = 0, HorizontalAlignment = HorizontalAlignment.Stretch };
            var loaderVersion = new ComboBox
            {
                Header = Tr("Версія завантажувача"),
                ItemsSource = new[] { Tr("Автоматично") },
                SelectedIndex = 0,
                IsEnabled = false,
                HorizontalAlignment = HorizontalAlignment.Stretch
            };
            var form = new StackPanel { Spacing = 12 };
            form.Children.Add(name);
            form.Children.Add(snapshots);
            form.Children.Add(version);
            form.Children.Add(loader);
            form.Children.Add(loaderVersion);
            var dialog = Editor(Tr("Новий профіль"), form, Tr("Створити"));
            void Validate() => dialog.IsPrimaryButtonEnabled = !string.IsNullOrWhiteSpace(name.Text) && version.SelectedItem is string;

            async Task ReloadLoaderVersions()
            {
                var rawLoader = (string)loader.SelectedItem;
                var selectedLoader = rawLoader.StartsWith("Horizon", StringComparison.OrdinalIgnoreCase)
                    ? "horizon"
                    : rawLoader.ToLowerInvariant();
                var selectedGame = version.SelectedItem as string;
                if (selectedLoader == "vanilla" || string.IsNullOrEmpty(selectedGame))
                {
                    loaderVersion.ItemsSource = new[] { Tr("Автоматично") };
                    loaderVersion.SelectedIndex = 0;
                    loaderVersion.IsEnabled = false;
                    return;
                }
                loaderVersion.IsEnabled = false;
                try
                {
                    var items = await core.Call<string[]>(new { method = "loader_versions", loader = selectedLoader, game_version = selectedGame });
                    loaderVersion.ItemsSource = items.Prepend(Tr("Автоматично")).ToArray();
                    loaderVersion.SelectedIndex = 0;
                    loaderVersion.IsEnabled = true;
                }
                catch (Exception error)
                {
                    loaderVersion.ItemsSource = new[] { Tr("Автоматично") };
                    loaderVersion.SelectedIndex = 0;
                    ShowAppToast(error.Message, InfoBarSeverity.Error);
                }
            }

            async Task ReloadGameVersions()
            {
                try
                {
                    var current = version.SelectedItem as string;
                    var list = await core.Call<string[]>(new { method = "game_versions", include_snapshots = snapshots.IsChecked == true });
                    version.ItemsSource = list;
                    version.SelectedItem = current is not null && list.Contains(current) ? current : list.FirstOrDefault();
                    Validate();
                    await ReloadLoaderVersions();
                }
                catch (Exception error) { ShowAppToast(error.Message, InfoBarSeverity.Error); }
            }

            name.TextChanged += (_, _) => Validate();
            snapshots.Checked += async (_, _) => await ReloadGameVersions();
            snapshots.Unchecked += async (_, _) => await ReloadGameVersions();
            version.SelectionChanged += async (_, _) =>
            {
                Validate();
                await ReloadLoaderVersions();
            };
            loader.SelectionChanged += async (_, _) => await ReloadLoaderVersions();
            Validate();
            if (await ShowDialogAsync(dialog) != ContentDialogResult.Primary) return;
            var chosenLoaderVersion = loaderVersion.SelectedIndex > 0 ? loaderVersion.SelectedItem as string : null;
            var selectedVersion = (string)version.SelectedItem;
            var rawLoaderName = (string)loader.SelectedItem;
            var selectedLoaderName = rawLoaderName.StartsWith("Horizon", StringComparison.OrdinalIgnoreCase)
                ? "horizon"
                : rawLoaderName.ToLowerInvariant();
            await Run(async () =>
            {
                await ApplyProfileChange(new
                {
                    method = "create_profile", name = name.Text, version = selectedVersion,
                    loader = selectedLoaderName,
                    loader_version = chosenLoaderVersion
                }, Tr("Профіль додано до черги."));
            }, waitForCore: true);
        }
        catch (Exception error)
        {
            Program.WriteCrashLog("CreateProfile", error);
            ShowAppToast(error.Message, InfoBarSeverity.Error);
        }
    }

    private async void RenameProfile(object sender, RoutedEventArgs e)
    {
        try
        {
            if (SelectedProfile is not { } profile) return;
            var name = new TextBox { Header = Tr("Назва"), Text = profile.name };
            var dialog = Editor(Tr("Перейменувати профіль"), name, Tr("Зберегти"));
            name.TextChanged += (_, _) => dialog.IsPrimaryButtonEnabled = !string.IsNullOrWhiteSpace(name.Text);
            if (await ShowDialogAsync(dialog) == ContentDialogResult.Primary)
                await Run(() => ApplyProfileChange(new { method = "rename_profile", id = profile.id, name = name.Text }), waitForCore: true);
        }
        catch (Exception error)
        {
            Program.WriteCrashLog("RenameProfile", error);
            ShowAppToast(error.Message, InfoBarSeverity.Error);
        }
    }

    private async void ChangeProfileIcon(object sender, RoutedEventArgs e) => await RunAction("profile_icon", async () =>
    {
        if (SelectedProfile is not { } profile) return;
        var picker = new FileOpenPicker();
        foreach (var extension in new[] { ".png", ".jpg", ".jpeg", ".webp" })
            picker.FileTypeFilter.Add(extension);
        InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(this));
        var file = await picker.PickSingleFileAsync();
        if (file is not null)
            await ApplyProfileChange(new { method = "profile_icon", id = profile.id, path = file.Path });
    });

    private async void DuplicateProfile(object sender, RoutedEventArgs e)
    {
        if (SelectedProfile is { } profile)
            await MutateProfile(new { method = "duplicate_profile", id = profile.id },
                Tr("Дублювання додано до черги."));
    }

    private CancellationTokenSource? appToastCts;

    private void ShowAppToast(string message, InfoBarSeverity severity = InfoBarSeverity.Success)
    {
        appToastCts?.Cancel();
        appToastCts?.Dispose();
        appToastCts = null;

        if (string.IsNullOrEmpty(message))
        {
            AppToast.IsOpen = false;
            AppToast.Visibility = Visibility.Collapsed;
            return;
        }

        AppToast.Severity = severity;
        AppToast.Message = message;
        AppToastCopyButton.Visibility = severity == InfoBarSeverity.Error ? Visibility.Visible : Visibility.Collapsed;
        AppToast.Visibility = Visibility.Visible;
        AppToast.IsOpen = true;

        // Помилку треба встигнути прочитати й скопіювати, підтвердження — лише помітити.
        var duration = severity switch
        {
            InfoBarSeverity.Error => TimeSpan.FromSeconds(20),
            InfoBarSeverity.Warning => TimeSpan.FromSeconds(7),
            _ => TimeSpan.FromSeconds(3),
        };
        var cts = new CancellationTokenSource();
        appToastCts = cts;
        _ = DismissAppToastAsync(duration, cts.Token);
    }

    private void CopyAppToast(object sender, RoutedEventArgs e)
    {
        var data = new Windows.ApplicationModel.DataTransfer.DataPackage();
        data.SetText(AppToast.Message);
        Windows.ApplicationModel.DataTransfer.Clipboard.SetContent(data);
    }

    private async Task DismissAppToastAsync(TimeSpan duration, CancellationToken token)
    {
        try
        {
            await Task.Delay(duration, token);
            if (!closed && !token.IsCancellationRequested)
            {
                AppToast.IsOpen = false;
                AppToast.Visibility = Visibility.Collapsed;
            }
        }
        catch (OperationCanceledException) { }
    }

    private void AppToastClosed(InfoBar sender, InfoBarClosedEventArgs args)
    {
        AppToast.Visibility = Visibility.Collapsed;
    }

    // Спрацьовує і від правої кнопки миші, і від клавіші меню чи Shift+F10: тоді джерело — сам елемент списку.
    private void LibraryContextRequested(UIElement sender, Microsoft.UI.Xaml.Input.ContextRequestedEventArgs args)
    {
        if (args.OriginalSource is not FrameworkElement anchor) return;
        if (((anchor as ContentControl)?.Content as Profile ?? anchor.DataContext as Profile) is not { } profile) return;
        args.Handled = true;

        var flyout = new MenuFlyout();
        var playStop = new MenuFlyoutItem
        {
            Text = profile.running ? Tr("Зупинити") : Tr("Грати"),
            Icon = new SymbolIcon(profile.running ? Symbol.Stop : Symbol.Play),
            IsEnabled = !profile.quarantined
        };
        playStop.Click += async (_, _) => await ToggleGameAsync(profile);

        var openFolder = new MenuFlyoutItem
        {
            Text = Tr("Відкрити папку профілю"),
            Icon = new SymbolIcon(Symbol.Folder)
        };
        openFolder.Click += async (_, _) => await OpenProfileFolderAsync(profile);

        var duplicate = new MenuFlyoutItem
        {
            Text = Tr("Дублювати"),
            Icon = new SymbolIcon(Symbol.Copy),
            IsEnabled = !profile.running
        };
        duplicate.Click += async (_, _) => await Run(() =>
            ApplyProfileChange(new { method = "duplicate_profile", id = profile.id },
                Tr("Дублювання додано до черги.")), waitForCore: true);

        var remove = new MenuFlyoutItem
        {
            Text = Tr("Видалити профіль"),
            Icon = new SymbolIcon(Symbol.Delete),
            IsEnabled = !profile.running
        };
        remove.Click += async (_, _) => await Run(() => ConfirmAndRemoveProfileAsync(profile), waitForCore: true);

        flyout.Items.Add(playStop);
        flyout.Items.Add(openFolder);
        flyout.Items.Add(duplicate);
        flyout.Items.Add(new MenuFlyoutSeparator());
        flyout.Items.Add(remove);
        var options = new Microsoft.UI.Xaml.Controls.Primitives.FlyoutShowOptions();
        if (args.TryGetPosition(anchor, out var position)) options.Position = position;
        flyout.ShowAt(anchor, options);
    }

    private async void RemoveProfile(object sender, RoutedEventArgs e)
    {
        if (SelectedProfile is { } profile)
            await RunAction($"remove_profile/{profile.id}", () => ConfirmAndRemoveProfileAsync(profile));
    }

    private async Task ConfirmAndRemoveProfileAsync(Profile profile)
    {
        var dialog = Editor(Tr("Видалити профіль?"), Tr("«{0}» і його локальні файли буде видалено.", profile.name), Tr("Видалити"));
        dialog.DefaultButton = ContentDialogButton.Close;
        if (await ShowDialogAsync(dialog) == ContentDialogResult.Primary)
        {
            await ApplyProfileChange(new { method = "remove_profile", id = profile.id });
            ShowLibrary();
            await LoadQuickPlay();
            ShowAppToast(Tr("Профіль «{0}» видалено.", profile.name));
        }
    }

    private string? lastAvatarAccountId;

    private async Task RefreshAccountAvatar()
    {
        var accounts = await core.Call<Account[]>(new { method = "accounts" });
        var active = accounts.FirstOrDefault(account => account.selected);
        if (active?.id != lastAvatarAccountId)
        {
            lastAvatarAccountId = active?.id;
            skinsPageLoaded = false;
        }
        if (active?.avatar_png is { } png)
            await SetPngSource(AccountAvatar, png);
        else
            AccountAvatar.Source = new Microsoft.UI.Xaml.Media.Imaging.BitmapImage(
                Uri.TryCreate(active?.avatar_url, UriKind.Absolute, out var avatar) && avatar.Scheme == Uri.UriSchemeHttps
                    ? avatar : DefaultAccountAvatar);
        var label = active is null ? Tr("Акаунти Minecraft") : Tr("Акаунти Minecraft · {0}", active.name);
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(AccountsButton, label);
        ToolTipService.SetToolTip(AccountsButton, label);
        if (active?.needs_reauth == true)
            Status.Text = Tr("Сесія Microsoft закінчилася або недоступна на цьому ПК. Увійдіть у Microsoft повторно.");
    }

    private static readonly Uri DefaultAccountAvatar = new("ms-appx:///Assets/PlayerHead.png");

    private void AccountAvatarFailed(object sender, ExceptionRoutedEventArgs args)
    {
        if (AccountAvatar.Source is Microsoft.UI.Xaml.Media.Imaging.BitmapImage source && source.UriSource != DefaultAccountAvatar)
            AccountAvatar.Source = new Microsoft.UI.Xaml.Media.Imaging.BitmapImage(DefaultAccountAvatar);
    }

    private async void ManageAccounts(object sender, RoutedEventArgs e)
    {
        try
        {
            Account[]? accounts = null;
            await Run(async () =>
            {
                accounts = await core.Call<Account[]>(new { method = "accounts" });
            }, waitForCore: true);
            if (accounts is null) return;
            if (accounts.Length == 0)
            {
                ShowAppToast(Tr("Акаунтів ще немає. Увійдіть у Microsoft або додайте офлайн-акаунт."), InfoBarSeverity.Informational);
                return;
            }

            var list = new ListView { ItemsSource = accounts, DisplayMemberPath = "Label",
                SelectedItem = accounts.FirstOrDefault(account => account.selected) ?? accounts[0], MaxHeight = 290 };
            var dialog = Editor(Tr("Акаунти Minecraft"), list, Tr("Зробити основним"));
            dialog.SecondaryButtonText = Tr("Видалити");
            var result = await ShowDialogAsync(dialog);
            if (list.SelectedItem is not Account account) return;
            if (result == ContentDialogResult.Primary)
            {
                await Run(async () =>
                {
                    await core.Call<JsonElement>(new { method = "use_account", id = account.id });
                    await RefreshAccountAvatar();
                    ShowAppToast(Tr("Основний акаунт · {0}", account.name));
                }, waitForCore: true);
            }
            else if (result == ContentDialogResult.Secondary)
            {
                var confirm = Editor(Tr("Видалити акаунт?"), account.name, Tr("Видалити"));
                confirm.DefaultButton = ContentDialogButton.Close;
                if (await ShowDialogAsync(confirm) == ContentDialogResult.Primary)
                {
                    await Run(async () =>
                    {
                        await core.Call<JsonElement>(new { method = "remove_account", id = account.id });
                        await RefreshAccountAvatar();
                    }, waitForCore: true);
                }
            }
        }
        catch (Exception error)
        {
            Program.WriteCrashLog("ManageAccounts", error);
            ShowAppToast(error.Message, InfoBarSeverity.Error);
        }
    }
}
