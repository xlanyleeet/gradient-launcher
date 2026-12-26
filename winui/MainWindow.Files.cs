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
        FileRows.Children.Clear();
        FileRows.Children.Add(new ProgressRing { IsActive = true, Width = 24, Height = 24, HorizontalAlignment = HorizontalAlignment.Left });
        FileEntry[] entries;
        try { entries = await core.Call<FileEntry[]>(new { method = "files", id = profile.id, path }); }
        catch
        {
            if (SelectedProfile?.id == profile.id)
            {
                // Попередній список того самого профілю ще дійсний, тож повертаємо його.
                if (fileProfile == profile.id) RenderFileRows(profile);
                else
                {
                    fileProfile = null;
                    directoryPath = "";
                    ParentDirectoryButton.IsEnabled = false;
                    RenderFileBreadcrumbs(profile, "");
                    ShowLoadError(FileRows, Tr("Не вдалося відкрити папку."));
                }
            }
            throw;
        }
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

    // Замінює індикатор завантаження: сама помилка показується окремим повідомленням.
    private static void ShowLoadError(Panel rows, string message)
    {
        rows.Children.Clear();
        rows.Children.Add(new TextBlock { Text = message, Opacity = 0.72, TextWrapping = TextWrapping.Wrap });
    }

    private void ChangeFileSearch(object sender, TextChangedEventArgs args)
    {
        if (ready && SelectedProfile is { } profile && fileProfile == profile.id && Equals(Details.SelectedItem, FilesTab))
            RenderFileRows(profile);
    }

    private async void RefreshFiles(object sender, RoutedEventArgs e)
    {
        if (SelectedProfile is not { } profile) return;
        await RunAction("load_directory", () => OpenDirectory(profile, fileProfile == profile.id ? directoryPath : ""));
    }

    private async void ParentDirectory(object sender, RoutedEventArgs e)
    {
        if (SelectedProfile is not { } profile || fileProfile != profile.id) return;
        int separator = directoryPath.LastIndexOf('/');
        var parent = separator < 0 ? "" : directoryPath[..separator];
        await RunAction("load_directory", () => OpenDirectory(profile, parent));
    }

    // Поки перехід чекав на ядро, користувач міг відкрити інший профіль.
    private Task OpenDirectory(Profile profile, string path) =>
        SelectedProfile?.id == profile.id ? LoadDirectory(profile, path) : Task.CompletedTask;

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
            button.Click += async (_, _) => await RunAction("load_directory", () => OpenDirectory(profile, targetPath));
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
                ApplyResourceStyle(badge, "DynamicSubtleBorderStyle");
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
        ApplyResourceStyle(row, "DynamicCardButtonStyle");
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
        ApplyResourceStyle(border, "DynamicCardBorderStyle");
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
        if (entry.type == "directory")
        {
            await RunAction("load_directory", () => OpenDirectory(profile, entry.path));
            return;
        }
        if (entry.type != "file") return;

        string? preview = null;
        bool editable = !entry.readOnly && !profile.running && !profile.quarantined;
        await Run(async () =>
        {
            try { preview = await core.Call<string>(new { method = "preview_file", id = profile.id, path = entry.path }); }
            catch (InvalidOperationException error) { preview = error.Message; editable = false; }
        }, waitForCore: true);
        if (preview is null) return;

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
        var result = await ShowDialogAsync(dialog);
        if (editable && result == ContentDialogResult.Primary)
        {
            await Run(async () =>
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
                ShowAppToast(Tr("Файл збережено."));
            }, waitForCore: true);
            return;
        }
        if (result != (editable ? ContentDialogResult.Secondary : ContentDialogResult.Primary)) return;

        var picker = new FileSavePicker { SuggestedFileName = entry.name };
        picker.FileTypeChoices.Add(Tr("Файл"), new[] { "*" });
        InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(this));
        var destination = await picker.PickSaveFileAsync();
        if (destination is null) return;
        await Run(async () =>
        {
            await core.Call<JsonElement>(new { method = "copy_file", id = profile.id, path = entry.path, destination = destination.Path });
            Status.Text = Tr("Копію файлу збережено.");
            ShowAppToast(Tr("Копію файлу збережено."));
        }, waitForCore: true);
    }
}
