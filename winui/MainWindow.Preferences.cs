using System.Text.Json;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.Storage.Pickers;
using WinRT.Interop;
using static Gradient.InterfaceText;

namespace Gradient;

public sealed partial class MainWindow
{
    private sealed record LaunchHooks(string? pre_launch, string? wrapper, string? post_exit);
    private sealed record NativePreferences(
        bool compact_instance_cards,
        bool show_play_time,
        bool show_jump_in,
        bool hide_installed_modpacks,
        bool show_worlds_tab_in_instances,
        bool show_files_tab_in_instances,
        bool show_screenshots_tab_in_instances,
        bool show_skin_selector_in_sidebar,
        bool hide_on_process_start,
        bool refocus_on_game_close,
        bool warn_on_unknown_modpacks,
        bool always_show_copy_details,
        int max_concurrent_downloads, int max_concurrent_writes, string[][] custom_env_vars, LaunchHooks hooks);
    private sealed record DataLocations(string data, string backups);
    private sealed record StorageUsage(ulong unique_bytes, ulong shared_bytes, ulong unused_cache_bytes, ulong cache_limit_bytes);
    private sealed record StorageRepair(JsonElement[] issues);

    private NativePreferences? extraPreferences;

    private Task<T> PreferenceCall<T>(object request) =>
        core.Call<T>(new { method = "preferences", request });

    private void ApplyPreferences(NativePreferences preferences)
    {
        extraPreferences = preferences;
        RefreshCopyDetails();
        var mode = preferences.compact_instance_cards ? "list" : (appearance.LibraryViewMode == "tiles" ? "tiles" : "grid");
        ApplyLibraryViewMode(mode, save: false);
        int position = Details.Items.IndexOf(LogTab) + 1;
        foreach (var (tab, visible) in new[]
        {
            (WorldsTab, preferences.show_worlds_tab_in_instances),
            (ScreenshotsTab, preferences.show_screenshots_tab_in_instances),
            (FilesTab, preferences.show_files_tab_in_instances),
        })
        {
            if (visible)
            {
                if (!Details.Items.Contains(tab)) Details.Items.Insert(position, tab);
                position++;
            }
            else if (Details.Items.Contains(tab))
            {
                if (Equals(Details.SelectedItem, tab)) Details.SelectedItem = ContentTab;
                Details.Items.Remove(tab);
            }
        }
        SkinNavigation.Visibility = preferences.show_skin_selector_in_sidebar ? Visibility.Visible : Visibility.Collapsed;
        if (!preferences.show_jump_in) QuickSection.Visibility = Visibility.Collapsed;
        FilterProfiles();
    }

    private static Grid PreferenceRow(string label, FrameworkElement control)
    {
        var text = Tr(label);
        var row = new Grid { ColumnSpacing = 12, MinHeight = 44 };
        row.ColumnDefinitions.Add(new ColumnDefinition());
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.Children.Add(new TextBlock { Text = text, TextWrapping = TextWrapping.Wrap, VerticalAlignment = VerticalAlignment.Center });
        control.VerticalAlignment = VerticalAlignment.Center;
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(control, text);
        Grid.SetColumn(control, 1);
        row.Children.Add(control);
        return row;
    }

    private Task LoadBehaviorSettings() => Run(async () =>
    {
        if (BehaviorSection.Content is not null) return;
        var values = await PreferenceCall<NativePreferences>(new { action = "read" });
        var form = new StackPanel { Spacing = 8 };
        ToggleSwitch Toggle(string label, bool enabled)
        {
            var toggle = new ToggleSwitch { IsOn = enabled, MinWidth = 0, OnContent = "", OffContent = "", Margin = new Thickness(0, 0, -10, 0) };
            form.Children.Add(PreferenceRow(label, toggle));
            return toggle;
        }
        void Heading(string label) => form.Children.Add(new TextBlock { Text = Tr(label), FontSize = 18, Margin = new Thickness(0, 8, 0, 0) });

        Heading("Вигляд бібліотеки");
        var option1 = Toggle("Показувати час гри", values.show_play_time);
        var option2 = Toggle("Показувати швидкий перехід", values.show_jump_in);
        var option3 = Toggle("Приховувати встановлені модпаки в каталозі", values.hide_installed_modpacks);
        Heading("Вкладки профілю");
        var option4 = Toggle("Показувати вкладку «Світи»", values.show_worlds_tab_in_instances);
        var option5 = Toggle("Показувати вкладку «Файли»", values.show_files_tab_in_instances);
        var option6 = Toggle("Показувати вкладку «Скриншоти»", values.show_screenshots_tab_in_instances);
        var option7 = Toggle("Показувати кнопку вибору скіна в бічній панелі", values.show_skin_selector_in_sidebar);
        Heading("Поведінка Minecraft");
        var option8 = Toggle("Згортати лаунчер після запуску Minecraft", values.hide_on_process_start);
        var option9 = Toggle("Повертати вікно після виходу з Minecraft", values.refocus_on_game_close);
        var option10 = Toggle("Підтверджувати імпорт локальних модпаків", values.warn_on_unknown_modpacks);
        var option11 = Toggle("Показувати відомості для копіювання", values.always_show_copy_details);
        var status = new TextBlock { TextWrapping = TextWrapping.Wrap, Visibility = Visibility.Collapsed };
        var autoSave = CreateAutoSave(() => Run(async () =>
        {
            try
            {
                var current = extraPreferences ?? values;
                var next = current with
                {
                    show_play_time = option1.IsOn,
                    show_jump_in = option2.IsOn,
                    hide_installed_modpacks = option3.IsOn,
                    show_worlds_tab_in_instances = option4.IsOn,
                    show_files_tab_in_instances = option5.IsOn,
                    show_screenshots_tab_in_instances = option6.IsOn,
                    show_skin_selector_in_sidebar = option7.IsOn,
                    hide_on_process_start = option8.IsOn,
                    refocus_on_game_close = option9.IsOn,
                    warn_on_unknown_modpacks = option10.IsOn,
                    always_show_copy_details = option11.IsOn,
                };
                if (next == current) return;
                await PreferenceCall<JsonElement>(new { action = "save", values = next });
                ApplyPreferences(next);
                SetSettingsStatus(status, Tr("Збережено автоматично"));
            }
            catch (Exception error) { ShowPreferenceError(status, error.Message); }
        }, waitForCore: true));
        foreach (var toggle in new[] { option1, option2, option3, option4, option5, option6, option7, option8, option9, option10, option11 })
            toggle.Toggled += (_, _) => autoSave.Schedule();
        form.Children.Add(status);
        BehaviorSection.Content = form;
    }, waitForCore: true);

    private void ShowPreferenceError(TextBlock status, string message)
    {
        SetSettingsStatus(status, message);
        // Сторінку вже могли закрити, тоді рядка під формою ніхто не побачить.
        if (SettingsPage.Visibility != Visibility.Visible) ShowAppToast(message, InfoBarSeverity.Error);
    }

    private void ApplyLibraryViewMode(string mode, bool save)
    {
        var normalized = mode is "list" or "tiles" ? mode : "grid";
        libraryViewMode = normalized;
        CompactLibrary.Visibility = normalized == "list" ? Visibility.Visible : Visibility.Collapsed;
        LibraryCards.Visibility = normalized == "grid" ? Visibility.Visible : Visibility.Collapsed;
        LibraryTiles.Visibility = normalized == "tiles" ? Visibility.Visible : Visibility.Collapsed;
        UpdateSegmentedControl(
            (LibraryListViewButton, LibraryListViewIndicator, normalized == "list"),
            (LibraryCardsViewButton, LibraryCardsViewIndicator, normalized == "grid"),
            (LibraryTilesViewButton, LibraryTilesViewIndicator, normalized == "tiles"));
        if (save && appearance.LibraryViewMode != normalized)
        {
            appearance = appearance with { LibraryViewMode = normalized };
            try { appearance.Save(); }
            catch { }
        }
    }

    private async void SetLibraryCardsView(object sender, RoutedEventArgs e)
    {
        ApplyLibraryViewMode("grid", save: true);
        await SetCompactLibraryAsync(false);
    }

    private async void SetLibraryListView(object sender, RoutedEventArgs e)
    {
        ApplyLibraryViewMode("list", save: true);
        await SetCompactLibraryAsync(true);
    }

    private async void SetLibraryTilesView(object sender, RoutedEventArgs e)
    {
        ApplyLibraryViewMode("tiles", save: true);
        await SetCompactLibraryAsync(false);
    }

    private Task SetCompactLibraryAsync(bool compact) => Run(async () =>
    {
        var current = extraPreferences ?? await PreferenceCall<NativePreferences>(new { action = "read" });
        if (current.compact_instance_cards == compact)
            return;
        var next = current with { compact_instance_cards = compact };
        ApplyPreferences(next);
        await PreferenceCall<JsonElement>(new { action = "save", values = next });
    }, waitForCore: true);

    private Task LoadAdvancedLaunchSettings() => Run(async () =>
    {
        if (AdvancedLaunchSection.Content is not null) return;
        var values = await PreferenceCall<NativePreferences>(new { action = "read" });
        var form = new StackPanel { Spacing = 8 };
        TextBox Input(string label, string? value, bool multiline = false)
        {
            var field = new TextBox { Text = value ?? "", AcceptsReturn = multiline, TextWrapping = TextWrapping.Wrap };
            if (multiline)
            {
                field.Header = Tr(label);
                form.Children.Add(field);
            }
            else
            {
                field.Width = 144;
                form.Children.Add(PreferenceRow(label, field));
            }
            return field;
        }
        void Heading(string label) => form.Children.Add(new TextBlock { Text = Tr(label), FontSize = 18, Margin = new Thickness(0, 8, 0, 0) });

        var env = Input("Змінні середовища · NAME=VALUE", string.Join(Environment.NewLine, values.custom_env_vars.Select(pair => string.Join("=", pair))), true);
        var pre = Input("Перед запуском", values.hooks.pre_launch);
        var wrapper = Input("Команда-обгортка", values.hooks.wrapper);
        var post = Input("Після виходу", values.hooks.post_exit);
        pre.Width = wrapper.Width = post.Width = double.NaN;
        pre.MinWidth = wrapper.MinWidth = post.MinWidth = 240;
        Heading("Ліміти завантажень");
        var downloads = Input("Одночасні завантаження", values.max_concurrent_downloads.ToString());
        var writes = Input("Одночасні записи", values.max_concurrent_writes.ToString());
        form.Children.Add(new TextBlock { Text = Tr("Ліміти застосовуються після перезапуску Gradient."), TextWrapping = TextWrapping.Wrap });
        var status = new TextBlock { TextWrapping = TextWrapping.Wrap, Visibility = Visibility.Collapsed };
        var autoSave = CreateAutoSave(() => Run(async () =>
        {
            try
            {
                var variables = env.Text.Split(new[] { "\r\n", "\n", "\r" }, StringSplitOptions.RemoveEmptyEntries)
                    .Select(line => line.Split('=', 2)).ToArray();
                if (variables.Any(pair => pair.Length != 2))
                    throw new FormatException(Tr("Змінні середовища мають бути у форматі NAME=VALUE."));
                if (!int.TryParse(downloads.Text, out var downloadValue) || downloadValue < 1 ||
                    !int.TryParse(writes.Text, out var writeValue) || writeValue < 1)
                    throw new FormatException(Tr("Ліміти завантажень мають бути цілими числами ≥ 1."));
                static string? Command(string text) => string.IsNullOrWhiteSpace(text) ? null : text.Trim();
                var current = extraPreferences ?? values;
                var next = current with
                {
                    max_concurrent_downloads = downloadValue,
                    max_concurrent_writes = writeValue,
                    custom_env_vars = variables,
                    hooks = new LaunchHooks(Command(pre.Text), Command(wrapper.Text), Command(post.Text)),
                };
                // Масиви в записі порівнюються за посиланням, тому звіряємо вміст.
                if (JsonSerializer.Serialize(next) == JsonSerializer.Serialize(current))
                {
                    SetSettingsStatus(status, "");
                    return;
                }
                await PreferenceCall<JsonElement>(new { action = "save", values = next });
                ApplyPreferences(next);
                SetSettingsStatus(status, Tr("Збережено автоматично"));
            }
            catch (Exception error) { ShowPreferenceError(status, error.Message); }
        }, waitForCore: true));
        foreach (var field in new[] { env, pre, wrapper, post, downloads, writes })
            field.TextChanged += (_, _) => autoSave.Schedule();
        form.Children.Add(status);
        AdvancedLaunchSection.Content = form;
    }, waitForCore: true);

    private Task LoadStorageSettings() => Run(async () =>
    {
        if (StorageSection.Content is not null) return;
        var locations = await PreferenceCall<DataLocations>(new { action = "locations" });
        var usage = await PreferenceCall<StorageUsage>(new { action = "store_usage" });
        var form = new StackPanel { Spacing = 8 };
        var status = new TextBlock { TextWrapping = TextWrapping.Wrap };
        var space = new TextBlock { TextWrapping = TextWrapping.Wrap };
        var progress = new ProgressRing { Width = 22, Height = 22, HorizontalAlignment = HorizontalAlignment.Left, Visibility = Visibility.Collapsed };
        var working = false;
        void ShowUsage(StorageUsage value) => space.Text = string.Join(Environment.NewLine,
            Tr("Унікальний контент · {0}", FormatBytes(value.unique_bytes)),
            Tr("Спільний контент · {0}", FormatBytes(value.shared_bytes)),
            Tr("Невикористано · {0}", FormatBytes(value.unused_cache_bytes)));
        void AddAction(string label, Func<Task<bool>> action, bool refreshUsage = false)
        {
            var button = new Button { Content = Tr(label), HorizontalAlignment = HorizontalAlignment.Right };
            button.Click += async (_, _) =>
            {
                if (working) return;
                working = true;
                progress.Visibility = Visibility.Visible;
                progress.IsActive = true;
                form.IsHitTestVisible = false;
                button.IsEnabled = false;
                status.Text = "";
                var completed = false;
                try
                {
                    await Run(async () =>
                    {
                        try
                        {
                            completed = await action();
                            if (completed && refreshUsage) ShowUsage(await PreferenceCall<StorageUsage>(new { action = "store_usage" }));
                        }
                        catch (Exception error) { status.Text = error.Message; }
                    }, waitForCore: true);
                    if (completed && status.Text.Length == 0) status.Text = Tr("Дію виконано.");
                }
                catch (Exception error) { status.Text = error.Message; }
                finally
                {
                    working = false;
                    progress.IsActive = false;
                    progress.Visibility = Visibility.Collapsed;
                    button.IsEnabled = true;
                    form.IsHitTestVisible = true;
                }
            };
            form.Children.Add(button);
        }
        AddAction("Резервні копії бази", async () => { await OpenLocation(locations.backups); return true; });
        ShowUsage(usage);
        form.Children.Add(space);
        var limit = new NumberBox { Width = 144, Minimum = 0, Maximum = 1048576,
            Value = usage.cache_limit_bytes / (double)(1UL << 30), SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Inline };
        form.Children.Add(PreferenceRow("Ліміт кешу (ГіБ)", limit));
        AddAction("Зберегти ліміт", async () =>
        {
            if (!double.IsFinite(limit.Value)) throw new FormatException(Tr("Ліміт кешу (ГіБ)"));
            await PreferenceCall<JsonElement>(new { action = "store_limit", bytes = (ulong)(limit.Value * (1UL << 30)) });
            return true;
        }, true);
        AddAction("Очистити невикористаний контент", async () => { await PreferenceCall<ulong>(new { action = "store_cleanup" }); return true; }, true);
        AddAction("Перевірити й відновити файли", async () =>
        {
            var result = await PreferenceCall<StorageRepair>(new { action = "store_repair" });
            status.Text = Tr("Помилок під час перевірки: {0}", result.issues.Length);
            return true;
        }, true);
        AddAction("Очистити кеш каталогу", async () => { await PreferenceCall<JsonElement>(new { action = "clear_cache" }); return true; });
        form.Children.Add(new TextBlock { Text = Tr("Архів містить логи лаунчера й Minecraft."), TextWrapping = TextWrapping.Wrap });
        AddAction("Експорт діагностики…", async () =>
        {
            var picker = new FileSavePicker { SuggestedFileName = "gradient-diagnostics" };
            picker.FileTypeChoices.Add("ZIP", new[] { ".zip" });
            InitializeWithWindow.Initialize(picker, WindowNative.GetWindowHandle(this));
            var file = await picker.PickSaveFileAsync();
            if (file is null) return false;
            await PreferenceCall<bool>(new { action = "export_debug", path = file.Path });
            return true;
        });
        form.Children.Add(progress);
        form.Children.Add(status);
        StorageSection.Content = form;
    }, waitForCore: true);

    private static async Task OpenLocation(string path)
    {
        if (!Directory.Exists(path))
            throw new DirectoryNotFoundException(path);
        var folder = await Windows.Storage.StorageFolder.GetFolderFromPathAsync(path);
        if (!await Windows.System.Launcher.LaunchFolderAsync(folder))
            throw new InvalidOperationException(Tr("Не вдалося відкрити папку."));
    }

    private void RefreshCopyDetails()
    {
        var visibility = extraPreferences?.always_show_copy_details == true && !string.IsNullOrWhiteSpace(Status.Text)
            ? Visibility.Visible : Visibility.Collapsed;
        CopyLibraryDetails.Visibility = CopyProfileDetails.Visibility = visibility;
    }

    private void CopyStatusDetails(object sender, RoutedEventArgs e)
    {
        var data = new Windows.ApplicationModel.DataTransfer.DataPackage();
        data.SetText(Status.Text);
        Windows.ApplicationModel.DataTransfer.Clipboard.SetContent(data);
    }

    private void ObserveGameWindows(Profile[] next)
    {
        if (extraPreferences is not { } preferences || AppWindow.Presenter is not OverlappedPresenter presenter) return;
        var wasPlaying = library.Any(profile => profile.running);
        var isPlaying = next.Any(profile => profile.running);
        if (isPlaying && !wasPlaying && preferences.hide_on_process_start) presenter.Minimize();
        if (!isPlaying && wasPlaying && closeWhenIdle) return;
        if (!isPlaying && wasPlaying && preferences.refocus_on_game_close)
            RestoreFromBackground();
    }

    private void UseG1Preset(object sender, RoutedEventArgs e) => ArgumentsSetting.Text = "-XX:+UseG1GC";
    private void ResetJvmArguments(object sender, RoutedEventArgs e) => ArgumentsSetting.Text = "";
    private void UseShenandoahPreset(object sender, RoutedEventArgs e) => ArgumentsSetting.Text = "-XX:+UseShenandoahGC";
    private void UseZgcPreset(object sender, RoutedEventArgs e) => ArgumentsSetting.Text = "-XX:+UseZGC";
}
