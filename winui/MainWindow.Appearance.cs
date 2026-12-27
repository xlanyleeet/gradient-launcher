using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Input;
using Windows.Foundation;
using Windows.Graphics;
using Windows.UI;
using Windows.UI.ViewManagement;
using static Gradient.InterfaceText;

namespace Gradient;

public sealed partial class MainWindow
{
    private void ApplyResourceStyle(FrameworkElement element, string key)
    {
        if (Layout.Resources.TryGetValue(key, out var resource) && resource is Style style)
            element.Style = style;
    }

    private void UpdateSegmentedControl(params (Button Button, Border Indicator, bool Selected)[] segments)
    {
        foreach (var (button, indicator, selected) in segments)
        {
            ApplyResourceStyle(button, selected ? "SegmentedActiveItemButtonStyle" : "SegmentedItemButtonStyle");
            indicator.Visibility = selected ? Visibility.Visible : Visibility.Collapsed;
        }
    }

    private InterfacePreferences appearance = InterfacePreferences.Load();
    private int SidebarLimit => Math.Clamp(appearance.SidebarProfiles, 1, 30);

    private RectInt32[] titleBarInputRegions = [];

    private void UpdateTitleBar()
    {
        try
        {
            if (closed || Layout.XamlRoot is not { } root || !AppWindow.IsVisible) return;
            if (AppWindow.Presenter is Microsoft.UI.Windowing.OverlappedPresenter
                {
                    State: Microsoft.UI.Windowing.OverlappedPresenterState.Minimized
                })
                return;

            var scale = root.RasterizationScale;
            if (!double.IsFinite(scale) || scale <= 0) return;
            var actualWidth = Layout.ActualWidth;
            if (!double.IsFinite(actualWidth) || actualWidth <= 0) return;

            var left = Math.Max(0, AppWindow.TitleBar.LeftInset / scale);
            var right = Math.Max(0, AppWindow.TitleBar.RightInset / scale);
            if (!double.IsFinite(left) || !double.IsFinite(right)) return;

            if (CaptionLeftSpace.Width.Value != left) CaptionLeftSpace.Width = new GridLength(left);
            if (CaptionRightSpace.Width.Value != right) CaptionRightSpace.Width = new GridLength(right);
            var offlineWidth = OfflineBadge.Visibility == Visibility.Visible && OfflineBadge.ActualWidth > 0
                ? OfflineBadge.ActualWidth + 8
                : 0;
            var spaceBesideSearch = Math.Max(left + 124, right + 48 + offlineWidth) + 12;
            var searchWidth = Math.Clamp(actualWidth - 2 * spaceBesideSearch, 0, 760);
            if (double.IsFinite(searchWidth) && Search.Width != searchWidth) Search.Width = searchWidth;

            var regions = new List<RectInt32>(5);
            foreach (var element in new FrameworkElement[] { PaneButton, BackButton, Search, OfflineBadge, AccountsButton })
            {
                if (element.Visibility != Visibility.Visible || element.ActualWidth <= 0 || element.ActualHeight <= 0) continue;
                Rect bounds;
                try
                {
                    bounds = element.TransformToVisual(Layout).TransformBounds(new Rect(0, 0, element.ActualWidth, element.ActualHeight));
                }
                catch (ArgumentException)
                {
                    continue;
                }
                if (!double.IsFinite(bounds.Left) || !double.IsFinite(bounds.Right) ||
                    !double.IsFinite(bounds.Top) || !double.IsFinite(bounds.Bottom))
                    continue;

                var x = (int)Math.Ceiling(Math.Max(left, bounds.Left) * scale);
                var end = (int)Math.Floor(Math.Min(actualWidth - right, bounds.Right) * scale);
                var top = (int)Math.Floor(bounds.Top * scale);
                var bottom = (int)Math.Ceiling(bounds.Bottom * scale);
                if (end <= x || bottom <= top) continue;
                regions.Add(new RectInt32(x, top, end - x, bottom - top));
            }
            if (titleBarInputRegions.SequenceEqual(regions)) return;
            titleBarInputRegions = regions.ToArray();
            var nonClient = InputNonClientPointerSource.GetForWindowId(AppWindow.Id);
            if (titleBarInputRegions.Length == 0)
                nonClient.ClearRegionRects(NonClientRegionKind.Passthrough);
            else
                nonClient.SetRegionRects(NonClientRegionKind.Passthrough, titleBarInputRegions);
        }
        catch (Exception error)
        {
            Program.WriteCrashLog("UpdateTitleBar", error);
        }
    }

    private void InitializeAppearance()
    {
        ThemeSetting.SelectedIndex = appearance.Theme switch { "light" => 1, "dark" => 2, _ => 0 };
        LanguageSetting.SelectedIndex = appearance.Language == "en" ? 1 : 0;
        SidebarLimitSetting.Value = SidebarLimit;
        SelectByTag(LibraryLoaderFilter, appearance.LibraryFilter);
        SelectByTag(LibrarySort, appearance.LibrarySort);
        ApplyLibraryViewMode(appearance.LibraryViewMode, save: false);
        ApplyDiscoverViewMode(appearance.DiscoverViewMode, save: false);
        ApplyContentViewMode(appearance.ContentViewMode, save: false);
        Layout.ActualThemeChanged += (_, _) => ApplyPalette();
        ApplyTheme();
    }

    private static void SelectByTag(ComboBox picker, string tag)
    {
        if (picker.Items.OfType<ComboBoxItem>().FirstOrDefault(item => Equals(item.Tag, tag)) is { } item)
            picker.SelectedItem = item;
    }

    private void ApplyTheme()
    {
        Layout.RequestedTheme = appearance.Theme switch
        {
            "light" => ElementTheme.Light,
            "dark" => ElementTheme.Dark,
            _ => ElementTheme.Default,
        };
        ApplyPalette();
    }

    private void ApplyPalette()
    {
        var dark = Layout.ActualTheme == ElementTheme.Dark;
        // Той самий фон, що й на решті сторінок (ApplicationPageBackgroundThemeBrush).
        var surface = dark ? Color.FromArgb(255, 32, 32, 32) : Color.FromArgb(255, 243, 243, 243);
        var chrome = dark ? Color.FromArgb(255, 20, 31, 39) : Color.FromArgb(255, 244, 248, 247);
        var highContrast = new AccessibilitySettings().HighContrast;
        if (highContrast)
            surface = chrome = new UISettings().GetColorValue(UIColorType.Background);

        LibrarySurface.Background = new SolidColorBrush(surface);
        Layout.Background = WindowTitleBar.Background = Navigation.Background = new SolidColorBrush(chrome);
        ApplyCaptionColors(dark, highContrast);
        OverlayPaneBrush.Color = ExpandedPaneBrush.Color = chrome;
        CoverClear.Color = Color.FromArgb(0, surface.R, surface.G, surface.B);
        CoverFade.Color = Color.FromArgb(179, surface.R, surface.G, surface.B);
        CoverSolid.Color = surface;
        HighlightLog();
    }

    private void ApplyCaptionColors(bool dark, bool highContrast)
    {
        if (!Microsoft.UI.Windowing.AppWindowTitleBar.IsCustomizationSupported()) return;
        var caption = AppWindow.TitleBar;
        Color foreground = dark ? Microsoft.UI.Colors.White : Color.FromArgb(255, 28, 40, 39);
        Color inactive = dark ? Color.FromArgb(255, 174, 184, 190) : Color.FromArgb(255, 86, 100, 98);
        caption.ButtonForegroundColor = highContrast ? null : foreground;
        caption.ButtonInactiveForegroundColor = highContrast ? null : inactive;
        caption.ButtonBackgroundColor = highContrast ? null : Microsoft.UI.Colors.Transparent;
        caption.ButtonInactiveBackgroundColor = highContrast ? null : Microsoft.UI.Colors.Transparent;
        caption.ButtonHoverForegroundColor = highContrast ? null : foreground;
        caption.ButtonPressedForegroundColor = highContrast ? null : foreground;
        caption.ButtonHoverBackgroundColor = highContrast ? null :
            dark ? Color.FromArgb(24, 255, 255, 255) : Color.FromArgb(20, 0, 0, 0);
        caption.ButtonPressedBackgroundColor = highContrast ? null :
            dark ? Color.FromArgb(40, 255, 255, 255) : Color.FromArgb(34, 0, 0, 0);
    }

    private void ChangeAppearance(object sender, SelectionChangedEventArgs e)
    {
        if (!ready || ThemeSetting.SelectedItem is not ComboBoxItem theme ||
            LanguageSetting.SelectedItem is not ComboBoxItem language) return;

        var next = appearance with { Theme = (string)theme.Tag, Language = (string)language.Tag };
        try
        {
            next.Save();
            appearance = next;
            ApplyTheme();
            SetSettingsStatus(AppearanceStatus, appearance.Language != InterfaceText.Language
                ? Tr("Перезапустіть Gradient, щоб змінити мову.")
                : "");
        }
        catch (Exception error) { SetSettingsStatus(AppearanceStatus, error.Message); }
    }

    private void ChangeSidebarLimit(NumberBox sender, NumberBoxValueChangedEventArgs args)
    {
        if (!ready || double.IsNaN(args.NewValue)) return;
        try
        {
            var next = appearance with { SidebarProfiles = Math.Clamp((int)args.NewValue, 1, 30) };
            next.Save();
            appearance = next;
            showAllProfiles = false;
            FilterProfiles();
        }
        catch (Exception error) { SetSettingsStatus(AppearanceStatus, error.Message); }
    }
}
