using System.Text.Json;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.ApplicationModel.DataTransfer;
using Windows.UI;

using static Gradient.InterfaceText;

namespace Gradient;

public sealed partial class MainWindow
{
    private sealed record ServerEntry(string id, string name, string address, bool editable);
    private sealed record ServerPing(string? motd, int? online, int? max, long? ping, string? version, string? favicon_png);
    private static readonly TimeSpan ServerPingCacheTtl = TimeSpan.FromSeconds(45);
    private readonly Dictionary<string, (DateTimeOffset Timestamp, ServerPing? Ping)> serverPingCache = new(StringComparer.OrdinalIgnoreCase);
    private CancellationTokenSource? serverPingCts;
    private ServerEntry[] loadedServers = [];
    private string? serverViewKey;

    private void CancelServerPings()
    {
        serverPingCts?.Cancel();
        serverPingCts?.Dispose();
        serverPingCts = null;
    }

    private async Task LoadServers(Profile profile, bool forceRefresh = false)
    {
        var key = $"{profile.id}/{profile.running}/{profile.quarantined}";
        if (!forceRefresh && serverViewKey == key) return;
        CancelServerPings();
        AddServerButton.IsEnabled = false;
        RefreshServersButton.IsEnabled = false;
        ServerRows.Children.Clear();
        ServerRows.Children.Add(new ProgressRing { IsActive = true, Width = 24, Height = 24, HorizontalAlignment = HorizontalAlignment.Left });
        ServerEntry[] servers;
        try { servers = await core.Call<ServerEntry[]>(new { method = "servers", id = profile.id }); }
        catch
        {
            if (SelectedProfile?.id == profile.id)
            {
                ShowLoadError(ServerRows, Tr("Не вдалося завантажити сервери."));
                serverViewKey = null;
                RefreshServersButton.IsEnabled = true;
            }
            throw;
        }
        if (SelectedProfile?.id != profile.id || !Equals(Details.SelectedItem, ServersTab)) return;
        ServerRows.Children.Clear();
        loadedServers = servers;
        AddServerButton.IsEnabled = !profile.running && !profile.quarantined;
        RefreshServersButton.IsEnabled = servers.Length > 0;
        if (servers.Length == 0) ServerRows.Children.Add(new TextBlock { Text = Tr("Серверів ще немає.") });
        var cts = serverPingCts = new CancellationTokenSource();
        var pingToken = cts.Token;
        var now = DateTimeOffset.UtcNow;
        foreach (var server in servers)
        {
            var placeholderIcon = new FontIcon
            {
                Glyph = "\uE774",
                FontSize = 20,
                Opacity = 0.6,
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center
            };
            var icon = new Image
            {
                Width = 48,
                Height = 48,
                Stretch = Stretch.UniformToFill,
                Visibility = Visibility.Collapsed
            };
            var iconContainer = new Grid { Width = 48, Height = 48 };
            iconContainer.Children.Add(placeholderIcon);
            iconContainer.Children.Add(icon);
            var iconFrame = new Border
            {
                Width = 48,
                Height = 48,
                CornerRadius = new CornerRadius(8),
                Child = iconContainer,
                VerticalAlignment = VerticalAlignment.Center
            };
            ApplyResourceStyle(iconFrame, "DynamicSubtleBorderStyle");

            var infoStack = new StackPanel { Spacing = 3, VerticalAlignment = VerticalAlignment.Center };
            infoStack.Children.Add(new TextBlock
            {
                Text = server.name,
                FontSize = 15,
                FontWeight = FontWeights.SemiBold,
                TextTrimming = TextTrimming.CharacterEllipsis
            });
            if (!server.name.Equals(server.address, StringComparison.OrdinalIgnoreCase))
            {
                infoStack.Children.Add(new TextBlock
                {
                    Text = server.address,
                    FontSize = 12,
                    Opacity = 0.65,
                    IsTextSelectionEnabled = true
                });
            }
            var versionText = new TextBlock
            {
                FontSize = 12,
                Opacity = 0.65,
                MaxLines = 1,
                TextTrimming = TextTrimming.CharacterEllipsis,
                Visibility = Visibility.Collapsed
            };
            var motdText = new TextBlock
            {
                FontSize = 12,
                Opacity = 0.78,
                MaxLines = 2,
                TextWrapping = TextWrapping.Wrap,
                TextTrimming = TextTrimming.CharacterEllipsis,
                Visibility = Visibility.Collapsed
            };
            infoStack.Children.Add(versionText);
            infoStack.Children.Add(motdText);

            var statusDot = new Ellipse
            {
                Width = 8,
                Height = 8,
                Fill = new SolidColorBrush(Color.FromArgb(255, 130, 130, 130)),
                VerticalAlignment = VerticalAlignment.Center
            };
            var statusText = new TextBlock
            {
                Text = Tr("Перевіряємо…"),
                FontSize = 12,
                Opacity = 0.85,
                VerticalAlignment = VerticalAlignment.Center
            };
            var pingText = new TextBlock
            {
                FontSize = 12,
                FontWeight = FontWeights.SemiBold,
                VerticalAlignment = VerticalAlignment.Center,
                Visibility = Visibility.Collapsed
            };
            var statusRow = new StackPanel
            {
                Orientation = Orientation.Horizontal,
                Spacing = 6,
                HorizontalAlignment = HorizontalAlignment.Right
            };
            statusRow.Children.Add(statusDot);
            statusRow.Children.Add(statusText);
            statusRow.Children.Add(pingText);

            var actions = new StackPanel
            {
                Orientation = Orientation.Horizontal,
                Spacing = 6,
                HorizontalAlignment = HorizontalAlignment.Right
            };
            if (!profile.running && !profile.quarantined)
            {
                var join = new Button { Content = Tr("Приєднатися") };
                if (Application.Current.Resources.TryGetValue("AccentButtonStyle", out var accentStyle) && accentStyle is Style style)
                    join.Style = style;
                join.Click += async (_, _) => await MutateProfile(new { method = "join_server", id = profile.id, server = server.id });
                actions.Children.Add(join);
            }

            var menu = new MenuFlyout();
            var copyItem = new MenuFlyoutItem
            {
                Text = Tr("Копіювати IP"),
                Icon = new FontIcon { Glyph = "\uE8C8" }
            };
            copyItem.Click += (_, _) => CopyServerAddress(server.address);
            menu.Items.Add(copyItem);

            if (!profile.running && !profile.quarantined && server.editable)
            {
                var editItem = new MenuFlyoutItem
                {
                    Text = Tr("Редагувати"),
                    Icon = new FontIcon { Glyph = "\uE70F" }
                };
                editItem.Click += async (_, _) => await RunAction("edit_server", () => EditServer(profile, server));
                var removeItem = new MenuFlyoutItem
                {
                    Text = Tr("Видалити"),
                    Icon = new FontIcon { Glyph = "\uE74D" }
                };
                removeItem.Click += async (_, _) => await RunAction("remove_server", async () =>
                {
                    var dialog = Editor(Tr("Видалити сервер?"), server.name, Tr("Видалити"));
                    dialog.DefaultButton = ContentDialogButton.Close;
                    if (await ShowDialogAsync(dialog) == ContentDialogResult.Primary)
                        await SaveServerChange(new { method = "remove_server", id = profile.id, server = server.id });
                });
                menu.Items.Add(editItem);
                menu.Items.Add(removeItem);
            }
            var moreButton = new Button
            {
                Content = new FontIcon { Glyph = "\uE712", FontSize = 14 },
                Flyout = menu
            };
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(moreButton, Tr("Дії"));
            ToolTipService.SetToolTip(moreButton, Tr("Дії"));
            actions.Children.Add(moreButton);

            var rightStack = new StackPanel
            {
                Spacing = 8,
                VerticalAlignment = VerticalAlignment.Center,
                HorizontalAlignment = HorizontalAlignment.Right
            };
            rightStack.Children.Add(statusRow);
            rightStack.Children.Add(actions);

            var cardGrid = new Grid { ColumnSpacing = 14 };
            cardGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            cardGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            cardGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            Grid.SetColumn(iconFrame, 0);
            Grid.SetColumn(infoStack, 1);
            Grid.SetColumn(rightStack, 2);
            cardGrid.Children.Add(iconFrame);
            cardGrid.Children.Add(infoStack);
            cardGrid.Children.Add(rightStack);

            var card = new Border
            {
                CornerRadius = new CornerRadius(10),
                Padding = new Thickness(14, 12, 14, 12),
                BorderThickness = new Thickness(1),
                Margin = new Thickness(0, 0, 0, 4),
                Child = cardGrid
            };
            ApplyResourceStyle(card, "DynamicCardBorderStyle");

            ServerRows.Children.Add(card);

            if (!forceRefresh && serverPingCache.TryGetValue(server.address, out var cached) &&
                now - cached.Timestamp < ServerPingCacheTtl)
            {
                _ = ApplyServerPingAsync(cached.Ping, icon, placeholderIcon, statusDot, statusText, pingText, versionText, motdText);
            }
            else
            {
                _ = PingServerAsync(profile.id, server.address, icon, placeholderIcon, statusDot, statusText, pingText, versionText, motdText, pingToken);
            }
        }
        serverViewKey = key;
    }

    private static string CleanMotd(string raw) =>
        string.Join("\n", raw.Split('\n').Select(line => line.Trim()).Where(line => !string.IsNullOrEmpty(line)));

    private static Color PingColor(long? ping, bool online)
    {
        if (!online) return Color.FromArgb(255, 130, 130, 130);
        if (ping is null or < 60) return Color.FromArgb(255, 67, 181, 129);
        if (ping < 150) return Color.FromArgb(255, 250, 166, 26);
        return Color.FromArgb(255, 240, 71, 71);
    }

    private void CopyServerAddress(string address)
    {
        var data = new DataPackage();
        data.SetText(address);
        Clipboard.SetContent(data);
        Status.Text = Tr("Адресу сервера скопійовано: {0}", address);
    }

    private async Task ApplyServerPingAsync(
        ServerPing? result,
        Image icon,
        FontIcon placeholderIcon,
        Ellipse statusDot,
        TextBlock statusText,
        TextBlock pingText,
        TextBlock versionText,
        TextBlock motdText)
    {
        if (result is null)
        {
            statusDot.Fill = new SolidColorBrush(PingColor(null, online: false));
            statusText.Text = Tr("Офлайн");
            pingText.Visibility = Visibility.Collapsed;
            return;
        }
        var color = PingColor(result.ping, online: true);
        statusDot.Fill = new SolidColorBrush(Color.FromArgb(255, 67, 181, 129));
        statusText.Text = result.online is int on && result.max is int max
            ? $"{on:N0}/{max:N0}"
            : Tr("Онлайн");
        if (result.ping is long ms)
        {
            pingText.Text = $"· {Tr("{0} мс", ms)}";
            ApplyResourceStyle(pingText, ms < 60
                ? "DynamicSuccessTextStyle"
                : ms < 150
                    ? "DynamicCautionTextStyle"
                    : "DynamicCriticalTextStyle");
            pingText.Visibility = Visibility.Visible;
        }
        else
        {
            pingText.Visibility = Visibility.Collapsed;
        }
        if (!string.IsNullOrWhiteSpace(result.version))
        {
            versionText.Text = result.version.Trim();
            versionText.Visibility = Visibility.Visible;
        }
        if (!string.IsNullOrWhiteSpace(result.motd))
        {
            var cleaned = CleanMotd(result.motd);
            if (!string.IsNullOrEmpty(cleaned))
            {
                motdText.Text = cleaned;
                motdText.Visibility = Visibility.Visible;
            }
        }
        if (!string.IsNullOrWhiteSpace(result.favicon_png))
        {
            await SetPngSource(icon, result.favicon_png);
            icon.Visibility = Visibility.Visible;
            placeholderIcon.Visibility = Visibility.Collapsed;
        }
    }

    private async Task PingServerAsync(
        string profileId,
        string address,
        Image icon,
        FontIcon placeholderIcon,
        Ellipse statusDot,
        TextBlock statusText,
        TextBlock pingText,
        TextBlock versionText,
        TextBlock motdText,
        CancellationToken token)
    {
        try
        {
            var result = await core.Call<ServerPing>(new { method = "ping_server", address });
            serverPingCache[address] = (DateTimeOffset.UtcNow, result);
            if (token.IsCancellationRequested || SelectedProfile?.id != profileId || !Equals(Details.SelectedItem, ServersTab)) return;
            await ApplyServerPingAsync(result, icon, placeholderIcon, statusDot, statusText, pingText, versionText, motdText);
        }
        catch
        {
            serverPingCache[address] = (DateTimeOffset.UtcNow, null);
            if (!token.IsCancellationRequested && SelectedProfile?.id == profileId && Equals(Details.SelectedItem, ServersTab))
            {
                statusDot.Fill = new SolidColorBrush(PingColor(null, online: false));
                statusText.Text = Tr("Офлайн");
                pingText.Visibility = Visibility.Collapsed;
            }
        }
    }

    private async void RefreshServers(object sender, RoutedEventArgs e)
    {
        if (SelectedProfile is not { } profile) return;
        foreach (var server in loadedServers)
            serverPingCache.Remove(server.address);
        serverViewKey = null;
        await RunAction("load_servers", () => SelectedProfile?.id == profile.id ? LoadServers(profile, forceRefresh: true) : Task.CompletedTask);
    }

    private async void AddServer(object sender, RoutedEventArgs e)
    {
        if (SelectedProfile is { } profile) await RunAction("edit_server", () => EditServer(profile, null));
    }

    private async Task EditServer(Profile profile, ServerEntry? server)
    {
        var name = new TextBox { Header = Tr("Назва"), Text = server?.name ?? "" };
        var address = new TextBox { Header = Tr("Адреса"), Text = server?.address ?? "" };
        var form = new StackPanel { Spacing = 10 };
        form.Children.Add(name);
        form.Children.Add(address);
        var dialog = Editor(server is null ? Tr("Додати сервер") : Tr("Редагувати сервер"), form, Tr("Зберегти"));
        void Validate() => dialog.IsPrimaryButtonEnabled = !string.IsNullOrWhiteSpace(name.Text) && !string.IsNullOrWhiteSpace(address.Text);
        name.TextChanged += (_, _) => Validate();
        address.TextChanged += (_, _) => Validate();
        Validate();
        if (await ShowDialogAsync(dialog) == ContentDialogResult.Primary)
            await SaveServerChange(new { method = "save_server", id = profile.id, server = server?.id, name = name.Text, address = address.Text });
    }

    private async Task SaveServerChange(object request)
    {
        await core.Call<JsonElement>(request);
        serverViewKey = null;
        await Update();
    }
}
