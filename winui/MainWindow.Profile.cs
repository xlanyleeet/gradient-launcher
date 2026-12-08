using System.Text.Json;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.Storage.Pickers;
using WinRT.Interop;

using static Gradient.InterfaceText;

namespace Gradient;

public sealed partial class MainWindow
{
    private sealed record ContentEntry(string path, string name, string file, string? version,
        bool enabled, bool locked, bool synced, string kind, bool has_update, bool can_choose_version, bool pack_default);
    private sealed record InstalledModVersions(string? current_id, DiscoverVersion[] options);
    private sealed record WorldEntry(string id, string name, string? last_played);
    private sealed record UpdateAllResult(int updated, int failed);
    private string? loadedTab;
    private string? loadedTabTarget;
    private ContentEntry[] loadedContent = [];
    private bool showPackContent;

    private void ChangeContentSearch(object sender, TextChangedEventArgs args)
    {
        if (ready && SelectedProfile is { } profile && Equals(Details.SelectedItem, ContentTab))
            RenderContentRows(profile);
    }

    private void ChangeContentKindFilter(object sender, SelectionChangedEventArgs args)
    {
        if (ready && SelectedProfile is { } profile && Equals(Details.SelectedItem, ContentTab))
            RenderContentRows(profile);
    }

    private async void DetailChanged(object sender, SelectionChangedEventArgs e)
    {
        if (!ready || closed) return;
        try { await LoadSelected(); }
        catch (Exception error) { Status.Text = error.Message; }
    }

    private async Task LoadProfileTab(Profile profile)
    {
        bool content = Equals(Details.SelectedItem, ContentTab);
        var panel = content ? ContentRows : WorldRows;
        AddModButton.IsEnabled = !profile.running && !profile.quarantined;
        string key = $"{profile.id}/{profile.running}/{profile.quarantined}/{content}/{(content && profile.is_modpack && showPackContent)}";
        if (loadedTab == key && panel.Children.Count > 0) return;

        string target = $"{profile.id}/{content}";
        if (loadedTabTarget != target || panel.Children.Count == 0)
        {
            panel.Children.Clear();
            panel.Children.Add(new TextBlock { Text = Tr("Завантажуємо…") });
        }
        try
        {
            if (content)
            {
                var entries = await core.Call<ContentEntry[]>(new
                {
                    method = "content", id = profile.id, include_pack = profile.is_modpack && showPackContent
                });
                if (SelectedProfile?.id != profile.id || !Equals(Details.SelectedItem, ContentTab)) return;
                loadedContent = entries;
                RenderContentRows(profile);
            }
            else
            {
                var worlds = await core.Call<WorldEntry[]>(new { method = "worlds", id = profile.id });
                if (SelectedProfile?.id != profile.id || !Equals(Details.SelectedItem, WorldsTab)) return;
                panel.Children.Clear();
                foreach (var world in worlds) panel.Children.Add(WorldRow(profile, world));
                if (panel.Children.Count == 0)
                    panel.Children.Add(BuildWorldsEmptyState(profile));
            }

            loadedTab = key;
            loadedTabTarget = target;
        }
        catch
        {
            panel.Children.Clear();
            loadedTab = null;
            loadedTabTarget = null;
            throw;
        }
    }

    private readonly Dictionary<string, bool> unlockedPackProfiles = new();
    private bool IsPackEditingUnlocked(string profileId) =>
        unlockedPackProfiles.TryGetValue(profileId, out var unlocked) && unlocked;

    private void RefreshUpdateAllButton(Profile profile)
    {
        var unlocked = IsPackEditingUnlocked(profile.id);
        var hasUpdatable = loadedContent.Any(entry =>
            entry.has_update && !string.IsNullOrWhiteSpace(entry.path) &&
            (!(entry.locked || entry.synced || entry.pack_default) || unlocked));
        UpdateAllContentButton.Visibility = hasUpdatable ? Visibility.Visible : Visibility.Collapsed;
        UpdateAllContentButton.IsEnabled = hasUpdatable && !profile.running && !profile.quarantined;
    }

    private void RenderContentRows(Profile profile)
    {
        ContentRows.Children.Clear();
        var query = ContentSearch.Text.Trim();
        var filterTag = (ContentKindFilter.SelectedItem as ComboBoxItem)?.Tag as string ?? "all";
        RefreshUpdateAllButton(profile);

        var filtered = loadedContent.Where(entry =>
        {
            if (!string.IsNullOrEmpty(query) &&
                !entry.name.Contains(query, StringComparison.CurrentCultureIgnoreCase) &&
                !entry.file.Contains(query, StringComparison.CurrentCultureIgnoreCase))
                return false;
            return filterTag switch
            {
                "updates" => entry.has_update,
                "all" => true,
                _ => string.Equals(entry.kind, filterTag, StringComparison.OrdinalIgnoreCase),
            };
        });

        foreach (var entry in filtered)
            ContentRows.Children.Add(ContentRow(profile, entry));

        if (ContentRows.Children.Count == 0)
            ContentRows.Children.Add(BuildContentEmptyState(profile, loadedContent.Length > 0));
    }

    private Border BuildContentEmptyState(Profile profile, bool hasAnyContent)
    {
        var stack = new StackPanel
        {
            Spacing = 8,
            HorizontalAlignment = HorizontalAlignment.Center
        };
        stack.Children.Add(new FontIcon
        {
            Glyph = hasAnyContent ? "\uE721" : "\uE74C",
            FontSize = 28,
            Opacity = 0.7,
            HorizontalAlignment = HorizontalAlignment.Center
        });
        stack.Children.Add(new TextBlock
        {
            Text = hasAnyContent ? Tr("Нічого не знайдено.") : Tr("Контенту ще немає."),
            FontSize = 16,
            FontWeight = FontWeights.SemiBold,
            TextAlignment = TextAlignment.Center
        });

        if (!hasAnyContent)
        {
            stack.Children.Add(new TextBlock
            {
                Text = Tr("Перетягніть .jar або .zip сюди, додайте файл або відкрийте каталог."),
                Opacity = 0.72,
                TextWrapping = TextWrapping.Wrap,
                TextAlignment = TextAlignment.Center,
                MaxWidth = 420
            });
            var actions = new StackPanel
            {
                Orientation = Orientation.Horizontal,
                Spacing = 8,
                HorizontalAlignment = HorizontalAlignment.Center,
                Margin = new Thickness(0, 4, 0, 0)
            };
            var catalog = new Button { Content = Tr("Відкрити Каталог") };
            if (Application.Current.Resources.TryGetValue("AccentButtonStyle", out var accentStyle) && accentStyle is Style accent)
                catalog.Style = accent;
            catalog.Click += async (_, _) => await Run(OpenDiscover);
            var addFile = new Button
            {
                Content = Tr("Додати файл"),
                IsEnabled = !profile.running && !profile.quarantined
            };
            addFile.Click += (_, _) => AddModButton.Flyout?.ShowAt(AddModButton);
            actions.Children.Add(catalog);
            actions.Children.Add(addFile);
            stack.Children.Add(actions);
        }
        else
        {
            var reset = new Button
            {
                Content = Tr("Скинути фільтри"),
                HorizontalAlignment = HorizontalAlignment.Center,
                Margin = new Thickness(0, 4, 0, 0)
            };
            reset.Click += (_, _) =>
            {
                ContentSearch.Text = "";
                ContentKindFilter.SelectedIndex = 0;
            };
            stack.Children.Add(reset);
        }

        var border = new Border
        {
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(8),
            Padding = new Thickness(24, 28, 24, 28),
            Margin = new Thickness(0, 8, 0, 0),
            Child = stack
        };
        if (Application.Current.Resources.TryGetValue("CardBackgroundFillColorDefaultBrush", out var cardBg) && cardBg is Brush bgBrush)
            border.Background = bgBrush;
        if (Application.Current.Resources.TryGetValue("CardStrokeColorDefaultBrush", out var cardStroke) && cardStroke is Brush strokeBrush)
            border.BorderBrush = strokeBrush;
        return border;
    }

    private Border BuildWorldsEmptyState(Profile profile)
    {
        var stack = new StackPanel
        {
            Spacing = 8,
            HorizontalAlignment = HorizontalAlignment.Center
        };
        stack.Children.Add(new FontIcon
        {
            Glyph = "\uE909",
            FontSize = 28,
            Opacity = 0.7,
            HorizontalAlignment = HorizontalAlignment.Center
        });
        stack.Children.Add(new TextBlock
        {
            Text = Tr("Світів ще немає."),
            FontSize = 16,
            FontWeight = FontWeights.SemiBold,
            TextAlignment = TextAlignment.Center
        });
        stack.Children.Add(new TextBlock
        {
            Text = Tr("Запустіть Minecraft і створіть одиночний світ, щоб він з’явився тут."),
            Opacity = 0.72,
            TextWrapping = TextWrapping.Wrap,
            TextAlignment = TextAlignment.Center,
            MaxWidth = 420
        });
        var actions = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = 8,
            HorizontalAlignment = HorizontalAlignment.Center,
            Margin = new Thickness(0, 4, 0, 0)
        };
        var play = new Button
        {
            Content = Tr("Грати"),
            IsEnabled = !profile.running && !profile.quarantined && PlayButton.IsEnabled
        };
        if (Application.Current.Resources.TryGetValue("AccentButtonStyle", out var accentStyle) && accentStyle is Style accent)
            play.Style = accent;
        play.Click += (_, _) => Play(this, new RoutedEventArgs());
        var folder = new Button { Content = Tr("Відкрити папку профілю") };
        folder.Click += (_, _) => OpenProfileFolder(this, new RoutedEventArgs());
        actions.Children.Add(play);
        actions.Children.Add(folder);
        stack.Children.Add(actions);

        var border = new Border
        {
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(8),
            Padding = new Thickness(24, 28, 24, 28),
            Margin = new Thickness(0, 8, 0, 0),
            Child = stack
        };
        if (Application.Current.Resources.TryGetValue("CardBackgroundFillColorDefaultBrush", out var cardBg) && cardBg is Brush bgBrush)
            border.Background = bgBrush;
        if (Application.Current.Resources.TryGetValue("CardStrokeColorDefaultBrush", out var cardStroke) && cardStroke is Brush strokeBrush)
            border.BorderBrush = strokeBrush;
        return border;
    }

    private Border ContentRow(Profile profile, ContentEntry entry)
    {
        var grid = new Grid { ColumnSpacing = 12 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var glyph = entry.kind switch
        {
            "resourcepack" => "\uEB9F",
            "shaderpack" => "\uE706",
            "datapack" => "\uE8F1",
            _ => "\uE74C"
        };
        var iconBorder = new Border
        {
            Width = 36,
            Height = 36,
            CornerRadius = new CornerRadius(8),
            VerticalAlignment = VerticalAlignment.Center,
            Child = new FontIcon { Glyph = glyph, FontSize = 16, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center }
        };
        if (Application.Current.Resources.TryGetValue("SubtleFillColorSecondaryBrush", out var iconBg) && iconBg is Brush iconBgBrush)
            iconBorder.Background = iconBgBrush;
        grid.Children.Add(iconBorder);

        var info = new StackPanel { Spacing = 4, VerticalAlignment = VerticalAlignment.Center };
        info.Children.Add(new TextBlock { Text = entry.name, FontWeight = FontWeights.SemiBold, TextTrimming = TextTrimming.CharacterEllipsis });
        info.Children.Add(new TextBlock { Text = entry.file, FontSize = 12, Opacity = 0.65, TextTrimming = TextTrimming.CharacterEllipsis });

        var badges = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6, Margin = new Thickness(0, 2, 0, 0) };
        badges.Children.Add(MakeContentPill(entry.kind));
        if (!string.IsNullOrWhiteSpace(entry.version))
            badges.Children.Add(MakeContentPill(entry.version!));
        if (entry.locked || entry.synced)
            badges.Children.Add(MakeContentPill(Tr("Керований")));
        if (entry.has_update)
            badges.Children.Add(MakeContentPill(Tr("Оновлення"), accent: true));
        info.Children.Add(badges);
        Grid.SetColumn(info, 1);
        grid.Children.Add(info);

        var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6, VerticalAlignment = VerticalAlignment.Center };
        var hasPath = !string.IsNullOrWhiteSpace(entry.path);
        var isManaged = entry.locked || entry.synced || entry.pack_default;
        var canEdit = !profile.running && !profile.quarantined && hasPath && (!isManaged || IsPackEditingUnlocked(profile.id));
        var canUpdate = canEdit && entry.has_update;
        var lockTip = !hasPath
            ? Tr("Файл керується модпаком.")
            : (!canEdit && isManaged
                ? Tr("Увімкніть «Дозволити зміну стандартного контенту» в налаштуваннях профілю.")
                : null);

        var current = entry;
        Border? card = null;

        var updateBtn = new Button
        {
            Content = new FontIcon { Glyph = "\uE72C", FontSize = 14 },
            IsEnabled = canUpdate,
            Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent),
            BorderThickness = new Thickness(0)
        };
        if (canUpdate && Application.Current.Resources.TryGetValue("AccentTextFillColorPrimaryBrush", out var accFg) && accFg is Brush accBrush)
            updateBtn.Foreground = accBrush;
        ToolTipService.SetToolTip(updateBtn, canUpdate
            ? Tr("Оновити до сумісної версії")
            : (lockTip ?? Tr("Немає сумісного оновлення для цієї версії Minecraft.")));
        updateBtn.Click += async (_, _) =>
        {
            updateBtn.IsEnabled = false;
            var ok = false;
            await Run(async () =>
            {
                await core.Call<JsonElement>(new { method = "update_content", id = profile.id, path = current.path });
                ok = true;
            }, waitForCore: true);
            if (ok)
            {
                var updated = current with { has_update = false };
                var idx = Array.IndexOf(loadedContent, current);
                if (idx >= 0) loadedContent[idx] = updated;
                current = updated;
                updateBtn.ClearValue(Control.ForegroundProperty);
                ToolTipService.SetToolTip(updateBtn, Tr("Немає сумісного оновлення для цієї версії Minecraft."));
                RefreshUpdateAllButton(profile);
                ShowAppToast(Tr("Контент встановлено."));
            }
            else
            {
                updateBtn.IsEnabled = true;
            }
        };
        actions.Children.Add(updateBtn);

        if (entry.can_choose_version)
        {
            var version = new Button { Content = Tr("Версія"), IsEnabled = canEdit };
            version.Click += async (_, _) => await ChangeModVersion(profile, current);
            actions.Children.Add(version);
        }

        var toggle = new ToggleSwitch
        {
            IsOn = entry.enabled,
            IsEnabled = canEdit,
            OnContent = "",
            OffContent = "",
            MinWidth = 0,
            VerticalAlignment = VerticalAlignment.Center
        };
        if (lockTip is not null) ToolTipService.SetToolTip(toggle, lockTip);
        toggle.Toggled += async (_, _) =>
        {
            var nextEnabled = toggle.IsOn;
            if (nextEnabled == current.enabled) return;
            toggle.IsEnabled = false;
            var ok = false;
            await Run(async () =>
            {
                await core.Call<JsonElement>(new
                {
                    method = "set_content_enabled",
                    id = profile.id,
                    path = current.path,
                    action = nextEnabled ? "enable" : "disable"
                });
                ok = true;
            }, waitForCore: true);
            if (ok)
            {
                var nextPath = !nextEnabled
                    ? (current.path.EndsWith(".disabled", StringComparison.OrdinalIgnoreCase) ? current.path : $"{current.path}.disabled")
                    : (current.path.EndsWith(".disabled", StringComparison.OrdinalIgnoreCase) ? current.path[..^".disabled".Length] : current.path);
                var updated = current with { enabled = nextEnabled, path = nextPath };
                var idx = Array.IndexOf(loadedContent, current);
                if (idx >= 0) loadedContent[idx] = updated;
                current = updated;
            }
            else
            {
                toggle.IsOn = current.enabled;
            }
            toggle.IsEnabled = true;
        };
        actions.Children.Add(toggle);

        var remove = new Button
        {
            Content = new FontIcon { Glyph = "\uE74D", FontSize = 14 },
            IsEnabled = canEdit,
            Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent),
            BorderThickness = new Thickness(0)
        };
        ToolTipService.SetToolTip(remove, lockTip ?? Tr("Видалити"));
        remove.Click += async (_, _) => await Run(async () =>
        {
            if (SelectedProfile?.id != profile.id) return;
            var dialog = new ContentDialog
            {
                RequestedTheme = Layout.ActualTheme,
                XamlRoot = Layout.XamlRoot,
                Title = Tr("Видалити контент?"),
                Content = current.name,
                PrimaryButtonText = Tr("Видалити"),
                CloseButtonText = Tr("Скасувати")
            };
            if (await dialog.ShowAsync() != ContentDialogResult.Primary) return;
            remove.IsEnabled = false;
            try
            {
                await core.Call<JsonElement>(new { method = "remove_content", id = profile.id, path = current.path });
                loadedContent = loadedContent.Where(item => item != current).ToArray();
                if (card is not null) ContentRows.Children.Remove(card);
                RefreshUpdateAllButton(profile);
                if (ContentRows.Children.Count == 0)
                    ContentRows.Children.Add(BuildContentEmptyState(profile, loadedContent.Length > 0));
            }
            catch
            {
                remove.IsEnabled = true;
                throw;
            }
        });
        actions.Children.Add(remove);
        Grid.SetColumn(actions, 2);
        grid.Children.Add(actions);

        card = new Border
        {
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(8),
            Padding = new Thickness(14, 10, 14, 10),
            Child = grid
        };
        if (Application.Current.Resources.TryGetValue("CardBackgroundFillColorDefaultBrush", out var cardBg) && cardBg is Brush bgBrush)
            card.Background = bgBrush;
        if (Application.Current.Resources.TryGetValue("CardStrokeColorDefaultBrush", out var cardStroke) && cardStroke is Brush strokeBrush)
            card.BorderBrush = strokeBrush;
        return card;
    }

    private static Border MakeContentPill(string text, bool accent = false)
    {
        var pill = new Border
        {
            CornerRadius = new CornerRadius(6),
            Padding = new Thickness(7, 2, 7, 2),
            Child = new TextBlock { Text = text, FontSize = 11 }
        };
        var key = accent ? "SystemFillColorAttentionBackgroundBrush" : "SubtleFillColorSecondaryBrush";
        if (Application.Current.Resources.TryGetValue(key, out var bg) && bg is Brush brush)
            pill.Background = brush;
        return pill;
    }

    private Task ChangeModVersion(Profile profile, ContentEntry entry) => Run(async () =>
    {
        if (SelectedProfile?.id != profile.id) return;
        var versions = await core.Call<InstalledModVersions>(new
        {
            method = "installed_mod_versions", id = profile.id, path = entry.path
        });
        var picker = new ComboBox { Header = Tr("Версія"), ItemsSource = versions.options, DisplayMemberPath = "Label" };
        picker.SelectedItem = versions.options.FirstOrDefault(option => option.id == versions.current_id)
            ?? versions.options.FirstOrDefault();
        var content = new StackPanel { Spacing = 10 };
        content.Children.Add(new TextBlock { Text = Tr("Встановлено · {0}", entry.version ?? "—") });
        if (versions.options.Length > 0)
            content.Children.Add(picker);
        else
            content.Children.Add(new TextBlock { Text = Tr("Сумісних версій немає.") });
        var dialog = Editor(entry.name, content, Tr("Змінити версію"));
        void Validate() => dialog.IsPrimaryButtonEnabled =
            picker.SelectedItem is DiscoverVersion version && version.id != versions.current_id;
        picker.SelectionChanged += (_, _) => Validate();
        Validate();
        if (await dialog.ShowAsync() == ContentDialogResult.Primary && picker.SelectedItem is DiscoverVersion selected)
            await ApplyProfileChange(new { method = "switch_mod_version", id = profile.id, path = entry.path,
                version = selected.id }, Tr("Встановлено версію {0}.", selected.name));
    }, waitForCore: true);

    private Border WorldRow(Profile profile, WorldEntry world)
    {
        var grid = new Grid { ColumnSpacing = 12 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var iconBorder = new Border
        {
            Width = 36,
            Height = 36,
            CornerRadius = new CornerRadius(8),
            VerticalAlignment = VerticalAlignment.Center,
            Child = new FontIcon
            {
                Glyph = "\uE909",
                FontSize = 16,
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center
            }
        };
        if (Application.Current.Resources.TryGetValue("SubtleFillColorSecondaryBrush", out var iconBg) && iconBg is Brush iconBgBrush)
            iconBorder.Background = iconBgBrush;
        grid.Children.Add(iconBorder);

        var info = new StackPanel { Spacing = 3, VerticalAlignment = VerticalAlignment.Center };
        info.Children.Add(new TextBlock
        {
            Text = world.name,
            FontWeight = FontWeights.SemiBold,
            TextTrimming = TextTrimming.CharacterEllipsis
        });
        var lastPlayed = new TextBlock
        {
            Text = Tr("Остання гра · {0}", FormatRelativeDate(world.last_played)),
            FontSize = 12,
            Opacity = 0.72
        };
        if (!string.IsNullOrWhiteSpace(world.last_played))
            ToolTipService.SetToolTip(lastPlayed, world.last_played);
        info.Children.Add(lastPlayed);
        Grid.SetColumn(info, 1);
        grid.Children.Add(info);

        if (!profile.running && !profile.quarantined)
        {
            var actions = new StackPanel
            {
                Orientation = Orientation.Horizontal,
                Spacing = 8,
                VerticalAlignment = VerticalAlignment.Center
            };
            var play = new Button { Content = Tr("Відкрити світ") };
            if (Application.Current.Resources.TryGetValue("AccentButtonStyle", out var accentStyle) && accentStyle is Style accent)
                play.Style = accent;
            play.Click += async (_, _) => await MutateProfile(profile, new { method = "open_world", id = profile.id, world = world.id });
            var backup = new Button { Content = Tr("Резервна копія") };
            backup.Click += async (_, _) => await MutateProfile(profile,
                new { method = "backup_world", id = profile.id, world = world.id },
                Tr("Резервну копію створено."));
            actions.Children.Add(play);
            actions.Children.Add(backup);
            Grid.SetColumn(actions, 2);
            grid.Children.Add(actions);
        }

        var border = new Border
        {
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(8),
            Padding = new Thickness(12, 10, 12, 10),
            Child = grid
        };
        if (Application.Current.Resources.TryGetValue("CardBackgroundFillColorDefaultBrush", out var cardBg) && cardBg is Brush bgBrush)
            border.Background = bgBrush;
        if (Application.Current.Resources.TryGetValue("CardStrokeColorDefaultBrush", out var cardStroke) && cardStroke is Brush strokeBrush)
            border.BorderBrush = strokeBrush;
        return border;
    }

    private static StackPanel ProfileRow(string title, string subtitle)
    {
        var row = new StackPanel { Spacing = 5, Margin = new Thickness(0, 0, 0, 8) };
        row.Children.Add(new TextBlock { Text = title, FontSize = 17, TextWrapping = TextWrapping.Wrap });
        row.Children.Add(new TextBlock { Text = subtitle, TextWrapping = TextWrapping.Wrap });
        return row;
    }

    private async void AddContentFile(object sender, RoutedEventArgs e) => await Run(async () =>
    {
        if (sender is not FrameworkElement { Tag: string kind } || SelectedProfile is not { } profile) return;
        var picker = new FileOpenPicker();
        picker.FileTypeFilter.Add(kind == "mod" ? ".jar" : ".zip");
        InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(this));
        var file = await picker.PickSingleFileAsync();
        if (file is not null && SelectedProfile?.id == profile.id)
            await ApplyProfileChange(new { method = "add_content", id = profile.id, path = file.Path, kind });
    });

    private async void UpdateAllContent(object sender, RoutedEventArgs e) => await Run(async () =>
    {
        if (SelectedProfile is not { running: false, quarantined: false } profile) return;
        UpdateAllContentButton.IsEnabled = false;
        Status.Text = Tr("Оновлюємо контент…");
        var result = await core.Call<UpdateAllResult>(new { method = "update_all_content", id = profile.id });
        loadedTab = null;
        Status.Text = result.failed > 0
            ? Tr("Оновлено: {0}, помилок: {1}.", result.updated, result.failed)
            : Tr("Оновлено елементів: {0}.", result.updated);
        await Update();
    }, waitForCore: true);

    private async void UpdateModpack(object sender, RoutedEventArgs e) => await Run(async () =>
    {
        if (SelectedProfile is not { is_modpack: true, running: false, quarantined: false } profile) return;
        var versions = await core.Call<InstalledModVersions>(new { method = "modpack_versions", id = profile.id });
        var picker = new ComboBox { Header = Tr("Версія модпаку"), ItemsSource = versions.options, DisplayMemberPath = "Label", HorizontalAlignment = HorizontalAlignment.Stretch };
        picker.SelectedItem = versions.options.FirstOrDefault(option => option.id == versions.current_id)
            ?? versions.options.FirstOrDefault();
        var content = new StackPanel { Spacing = 10 };
        if (versions.options.Length == 0)
            content.Children.Add(new TextBlock { Text = Tr("Сумісних версій немає.") });
        else
            content.Children.Add(picker);
        var dialog = Editor(Tr("Оновити модпак"), content, Tr("Встановити"));
        void Validate() => dialog.IsPrimaryButtonEnabled =
            picker.SelectedItem is DiscoverVersion version && version.id != versions.current_id;
        picker.SelectionChanged += (_, _) => Validate();
        Validate();
        if (await dialog.ShowAsync() == ContentDialogResult.Primary && picker.SelectedItem is DiscoverVersion selected)
            await ApplyProfileChange(new { method = "update_modpack", id = profile.id, version = selected.id },
                Tr("Оновлення модпаку додано до черги."));
    }, waitForCore: true);

    private Task MutateProfile(Profile profile, object request, string message = "") => Run(async () =>
    {
        if (SelectedProfile?.id == profile.id)
            await ApplyProfileChange(request, message);
    });

    private async Task ApplyProfileChange(object request, string message = "")
    {
        await core.Call<JsonElement>(request);
        loadedTab = null;
        Status.Text = message;
        await Update();
    }
}
