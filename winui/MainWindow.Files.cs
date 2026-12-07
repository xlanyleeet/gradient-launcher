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
    public sealed record FileEntry(string name, string path, string type, ulong? size, bool readOnly);

    private string? fileProfile;
    private string directoryPath = "";
    private FileEntry[] loadedFiles = [];

    private async Task LoadDirectory(Profile profile, string path)
    {
        var entries = await core.Call<FileEntry[]>(new { method = "files", id = profile.id, path });
        if (SelectedProfile?.id != profile.id || !Equals(Details.SelectedItem, FilesTab)) return;
        bool navigated = fileProfile != profile.id || !string.Equals(directoryPath, path, StringComparison.Ordinal);
        fileProfile = profile.id;
        directoryPath = path;
        loadedFiles = entries
            .OrderByDescending(entry => entry.type == "directory")
            .ThenBy(entry => entry.name, StringComparer.CurrentCultureIgnoreCase)
            .ToArray();
        if (navigated && !string.IsNullOrEmpty(FileSearch.Text))
            FileSearch.Text = "";
        ParentDirectoryButton.IsEnabled = path.Length > 0;
        RenderFileBreadcrumbs(profile, path);
        RenderFileRows(profile);
    }

    private void ChangeFileSearch(object sender, TextChangedEventArgs args)
    {
        if (ready && SelectedProfile is { } profile && fileProfile == profile.id && Equals(Details.SelectedItem, FilesTab))
            RenderFileRows(profile);
    }

    private async void RefreshFiles(object sender, RoutedEventArgs e)
    {
        if (SelectedProfile is not { } profile) return;
        await Run(() => LoadDirectory(profile, fileProfile == profile.id ? directoryPath : ""));
    }

    private async void ParentDirectory(object sender, RoutedEventArgs e)
    {
        if (SelectedProfile is not { } profile || fileProfile != profile.id) return;
        int separator = directoryPath.LastIndexOf('/');
        await Run(() => LoadDirectory(profile, separator < 0 ? "" : directoryPath[..separator]));
    }

    private void RenderFileBreadcrumbs(Profile profile, string path)
    {
        FileBreadcrumbs.Children.Clear();
        FileBreadcrumbs.Children.Add(BreadcrumbButton(profile, Tr("Корінь"), "", path.Length == 0));

        if (string.IsNullOrEmpty(path)) return;
        var parts = path.Split('/', StringSplitOptions.RemoveEmptyEntries);
        var current = "";
        for (int i = 0; i < parts.Length; i++)
        {
            current = i == 0 ? parts[i] : $"{current}/{parts[i]}";
            FileBreadcrumbs.Children.Add(new FontIcon
            {
                Glyph = "\uE76C",
                FontSize = 10,
                Opacity = 0.5,
                VerticalAlignment = VerticalAlignment.Center,
                Margin = new Thickness(2, 0, 2, 0)
            });
            FileBreadcrumbs.Children.Add(BreadcrumbButton(profile, parts[i], current, i == parts.Length - 1));
        }
    }

    private Button BreadcrumbButton(Profile profile, string label, string targetPath, bool isCurrent)
    {
        var button = new Button
        {
            Content = label,
            Padding = new Thickness(8, 4, 8, 4),
            MinHeight = 28,
            BorderThickness = new Thickness(0),
            Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent),
            FontWeight = isCurrent ? FontWeights.SemiBold : FontWeights.Normal,
            Opacity = isCurrent ? 1.0 : 0.78
        };
        if (!isCurrent)
            button.Click += async (_, _) => await Run(() => LoadDirectory(profile, targetPath));
        return button;
    }

    private void RenderFileRows(Profile profile)
    {
        FileRows.Children.Clear();
        var query = FileSearch.Text.Trim();
        var filtered = string.IsNullOrEmpty(query)
            ? loadedFiles
            : loadedFiles.Where(entry => entry.name.Contains(query, StringComparison.CurrentCultureIgnoreCase)).ToArray();

        foreach (var entry in filtered)
            FileRows.Children.Add(FileRow(profile, entry));

        if (FileRows.Children.Count == 0)
            FileRows.Children.Add(BuildFilesEmptyState(profile, loadedFiles.Length > 0));
    }

    private Button FileRow(Profile profile, FileEntry entry)
    {
        var grid = new Grid { ColumnSpacing = 12 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        grid.Children.Add(new FontIcon
        {
            Glyph = FileGlyphForEntry(entry),
            FontSize = 16,
            Opacity = 0.85,
            VerticalAlignment = VerticalAlignment.Center
        });

        var title = new TextBlock
        {
            Text = entry.name,
            FontWeight = entry.type == "directory" ? FontWeights.SemiBold : FontWeights.Normal,
            TextTrimming = TextTrimming.CharacterEllipsis,
            VerticalAlignment = VerticalAlignment.Center
        };
        Grid.SetColumn(title, 1);
        grid.Children.Add(title);

        var trailing = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = 10,
            VerticalAlignment = VerticalAlignment.Center
        };
        if (entry.type == "directory")
        {
            trailing.Children.Add(new FontIcon
            {
                Glyph = "\uE76C",
                FontSize = 11,
                Opacity = 0.55,
                VerticalAlignment = VerticalAlignment.Center
            });
        }
        else
        {
            if (entry.readOnly)
            {
                var badge = new Border
                {
                    CornerRadius = new CornerRadius(10),
                    Padding = new Thickness(8, 2, 8, 2),
                    Child = new TextBlock
                    {
                        Text = Tr("Тільки читання"),
                        FontSize = 11,
                        Opacity = 0.8
                    }
                };
                if (Application.Current.Resources.TryGetValue("SubtleFillColorSecondaryBrush", out var badgeBg) && badgeBg is Brush badgeBrush)
                    badge.Background = badgeBrush;
                trailing.Children.Add(badge);
            }
            if (entry.size is ulong bytes)
            {
                trailing.Children.Add(new TextBlock
                {
                    Text = FormatBytes(bytes),
                    Opacity = 0.65,
                    FontSize = 12,
                    VerticalAlignment = VerticalAlignment.Center
                });
            }
        }
        Grid.SetColumn(trailing, 2);
        grid.Children.Add(trailing);

        var row = new Button
        {
            Content = grid,
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            Padding = new Thickness(12, 9, 12, 9),
            CornerRadius = new CornerRadius(8),
            BorderThickness = new Thickness(1),
            IsEnabled = entry.type != "symlink"
        };
        if (Application.Current.Resources.TryGetValue("CardBackgroundFillColorDefaultBrush", out var cardBg) && cardBg is Brush bgBrush)
            row.Background = bgBrush;
        if (Application.Current.Resources.TryGetValue("CardStrokeColorDefaultBrush", out var cardStroke) && cardStroke is Brush strokeBrush)
            row.BorderBrush = strokeBrush;
        row.Click += async (_, _) => await OpenFileEntryAsync(profile, entry);
        return row;
    }

    private Border BuildFilesEmptyState(Profile profile, bool hasAnyFiles)
    {
        var stack = new StackPanel
        {
            Spacing = 8,
            HorizontalAlignment = HorizontalAlignment.Center
        };
        stack.Children.Add(new FontIcon
        {
            Glyph = hasAnyFiles ? "\uE721" : "\uE8B7",
            FontSize = 28,
            Opacity = 0.7,
            HorizontalAlignment = HorizontalAlignment.Center
        });
        stack.Children.Add(new TextBlock
        {
            Text = hasAnyFiles ? Tr("Нічого не знайдено.") : Tr("Порожня папка."),
            FontSize = 16,
            FontWeight = FontWeights.SemiBold,
            TextAlignment = TextAlignment.Center
        });

        if (hasAnyFiles)
        {
            var reset = new Button
            {
                Content = Tr("Скинути фільтри"),
                HorizontalAlignment = HorizontalAlignment.Center,
                Margin = new Thickness(0, 4, 0, 0)
            };
            reset.Click += (_, _) => FileSearch.Text = "";
            stack.Children.Add(reset);
        }
        else
        {
            stack.Children.Add(new TextBlock
            {
                Text = Tr("У цій папці немає файлів або підпапок."),
                Opacity = 0.72,
                TextWrapping = TextWrapping.Wrap,
                TextAlignment = TextAlignment.Center,
                MaxWidth = 420
            });
            if (!string.IsNullOrEmpty(directoryPath))
            {
                var up = new Button
                {
                    Content = Tr("На рівень вище"),
                    HorizontalAlignment = HorizontalAlignment.Center,
                    Margin = new Thickness(0, 4, 0, 0)
                };
                up.Click += (_, _) => ParentDirectory(this, new RoutedEventArgs());
                stack.Children.Add(up);
            }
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

    private static string FileGlyphForEntry(FileEntry entry)
    {
        if (entry.type == "directory") return "\uE8B7";
        return Path.GetExtension(entry.name).ToLowerInvariant() switch
        {
            ".json" or ".json5" or ".toml" or ".cfg" or ".conf" or ".properties" or ".yml" or ".yaml" or ".ini" => "\uE943",
            ".log" or ".txt" or ".md" => "\uE8A5",
            ".jar" or ".zip" or ".gz" or ".tar" or ".mrpack" => "\uF012",
            ".png" or ".jpg" or ".jpeg" or ".webp" or ".gif" => "\uEB9F",
            _ => "\uE7C3",
        };
    }

    private async Task OpenFileEntryAsync(Profile profile, FileEntry entry)
    {
        if (SelectedProfile?.id != profile.id || fileProfile != profile.id) return;
        await Run(async () =>
        {
            if (entry.type == "directory")
            {
                await LoadDirectory(profile, entry.path);
                return;
            }
            if (entry.type != "file") return;

            string preview;
            bool editable = !entry.readOnly && !profile.running && !profile.quarantined;
            try { preview = await core.Call<string>(new { method = "preview_file", id = profile.id, path = entry.path }); }
            catch (InvalidOperationException error) { preview = error.Message; editable = false; }
            var text = new TextBox
            {
                Text = preview,
                IsReadOnly = !editable,
                AcceptsReturn = true,
                TextWrapping = TextWrapping.Wrap,
                FontFamily = new FontFamily("Cascadia Mono, Consolas"),
                MinHeight = 160,
                MaxHeight = 420
            };
            var dialog = Editor(entry.name, text, editable ? Tr("Зберегти зміни") : Tr("Зберегти копію"));
            if (editable) dialog.SecondaryButtonText = Tr("Зберегти копію");
            var result = await dialog.ShowAsync();
            if (editable && result == ContentDialogResult.Primary)
            {
                await core.Call<JsonElement>(new
                {
                    method = "save_profile_text",
                    id = profile.id,
                    path = entry.path,
                    before = preview,
                    text = text.Text
                });
                Status.Text = Tr("Файл збережено.");
                return;
            }
            if (result != (editable ? ContentDialogResult.Secondary : ContentDialogResult.Primary)) return;

            var picker = new FileSavePicker { SuggestedFileName = entry.name };
            picker.FileTypeChoices.Add(Tr("Файл"), new[] { "*" });
            InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(this));
            var destination = await picker.PickSaveFileAsync();
            if (destination is null) return;
            await core.Call<JsonElement>(new { method = "copy_file", id = profile.id, path = entry.path, destination = destination.Path });
            Status.Text = Tr("Копію файлу збережено.");
        });
    }
}
