using System.Text.Json;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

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
        var servers = await core.Call<ServerEntry[]>(new { method = "servers", id = profile.id });
        if (SelectedProfile?.id != profile.id || !Equals(Details.SelectedItem, ServersTab)) return;
        loadedServers = servers;
        AddServerButton.IsEnabled = !profile.running && !profile.quarantined;
        RefreshServersButton.IsEnabled = servers.Length > 0;
        if (servers.Length == 0) ServerRows.Children.Add(new TextBlock { Text = Tr("Серверів ще немає.") });
        var cts = serverPingCts = new CancellationTokenSource();
        var pingToken = cts.Token;
        var now = DateTimeOffset.UtcNow;
        foreach (var server in servers)
        {
            var icon = new Image { Width = 36, Height = 36, Visibility = Visibility.Collapsed };
            var statusText = new TextBlock { Text = Tr("Перевіряємо…"), TextWrapping = TextWrapping.Wrap, Opacity = 0.85 };
            var motdText = new TextBlock { TextWrapping = TextWrapping.Wrap, Visibility = Visibility.Collapsed, Opacity = 0.75 };

            var header = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 10 };
            header.Children.Add(icon);
            var titleStack = new StackPanel { Spacing = 2 };
            titleStack.Children.Add(new TextBlock { Text = server.name, FontSize = 17, TextWrapping = TextWrapping.Wrap });
            titleStack.Children.Add(new TextBlock { Text = server.address, TextWrapping = TextWrapping.Wrap, Opacity = 0.75 });
            header.Children.Add(titleStack);

            var row = new StackPanel { Spacing = 6, Margin = new Thickness(0, 0, 0, 8) };
            row.Children.Add(header);
            row.Children.Add(statusText);
            row.Children.Add(motdText);

            var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
            if (!profile.running && !profile.quarantined)
            {
                var join = new Button { Content = Tr("Приєднатися") };
                join.Click += async (_, _) => await MutateProfile(profile,
                    new { method = "join_server", id = profile.id, server = server.id });
                actions.Children.Add(join);
                if (server.editable)
                {
                    var edit = new Button { Content = Tr("Редагувати") };
                    edit.Click += async (_, _) => await Run(() => EditServer(profile, server));
                    var remove = new Button { Content = Tr("Видалити") };
                    remove.Click += async (_, _) => await Run(async () =>
                    {
                        var dialog = Editor(Tr("Видалити сервер?"), server.name, Tr("Видалити"));
                        dialog.DefaultButton = ContentDialogButton.Close;
                        if (await dialog.ShowAsync() == ContentDialogResult.Primary)
                            await SaveServerChange(new { method = "remove_server", id = profile.id, server = server.id });
                    });
                    actions.Children.Add(edit);
                    actions.Children.Add(remove);
                }
            }
            row.Children.Add(actions);
            ServerRows.Children.Add(row);

            if (!forceRefresh && serverPingCache.TryGetValue(server.address, out var cached) &&
                now - cached.Timestamp < ServerPingCacheTtl)
            {
                _ = ApplyServerPingAsync(cached.Ping, icon, statusText, motdText);
            }
            else
            {
                _ = PingServerAsync(profile.id, server.address, icon, statusText, motdText, pingToken);
            }
        }
        serverViewKey = key;
    }

    private async Task ApplyServerPingAsync(ServerPing? result, Image icon, TextBlock statusText, TextBlock motdText)
    {
        if (result is null)
        {
            statusText.Text = Tr("Офлайн");
            return;
        }
        var parts = new List<string>();
        if (result.online is int on && result.max is int max) parts.Add($"{on}/{max}");
        if (result.ping is long ms) parts.Add($"{ms} мс");
        if (!string.IsNullOrWhiteSpace(result.version)) parts.Add(result.version);
        statusText.Text = parts.Count > 0 ? string.Join(" · ", parts) : Tr("Онлайн");
        if (!string.IsNullOrWhiteSpace(result.motd))
        {
            motdText.Text = result.motd;
            motdText.Visibility = Visibility.Visible;
        }
        if (!string.IsNullOrWhiteSpace(result.favicon_png))
        {
            await SetPngSource(icon, result.favicon_png);
            icon.Visibility = Visibility.Visible;
        }
    }

    private async Task PingServerAsync(string profileId, string address, Image icon, TextBlock statusText, TextBlock motdText, CancellationToken token)
    {
        try
        {
            var result = await core.Call<ServerPing>(new { method = "ping_server", address });
            serverPingCache[address] = (DateTimeOffset.UtcNow, result);
            if (token.IsCancellationRequested || SelectedProfile?.id != profileId || !Equals(Details.SelectedItem, ServersTab)) return;
            await ApplyServerPingAsync(result, icon, statusText, motdText);
        }
        catch
        {
            serverPingCache[address] = (DateTimeOffset.UtcNow, null);
            if (!token.IsCancellationRequested && SelectedProfile?.id == profileId && Equals(Details.SelectedItem, ServersTab))
                statusText.Text = Tr("Офлайн");
        }
    }

    private async void RefreshServers(object sender, RoutedEventArgs e)
    {
        if (SelectedProfile is not { } profile) return;
        foreach (var server in loadedServers)
            serverPingCache.Remove(server.address);
        serverViewKey = null;
        await Run(() => LoadServers(profile, forceRefresh: true));
    }

    private async void AddServer(object sender, RoutedEventArgs e)
    {
        if (SelectedProfile is { } profile) await Run(() => EditServer(profile, null));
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
        if (await dialog.ShowAsync() == ContentDialogResult.Primary)
            await SaveServerChange(new { method = "save_server", id = profile.id, server = server?.id, name = name.Text, address = address.Text });
    }

    private async Task SaveServerChange(object request)
    {
        await core.Call<JsonElement>(request);
        serverViewKey = null;
        await Update();
    }
}
