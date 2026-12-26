using System.Text.Json;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.ApplicationModel.DataTransfer;
using Windows.Storage;
using Windows.Storage.Pickers;
using Windows.UI;

using static Gradient.InterfaceText;

namespace Gradient;

public sealed partial class MainWindow
{
    private bool skinWebViewReady;
    private readonly SemaphoreSlim skinWebViewGate = new(1, 1);
    private bool skinsPageLoaded;
    private bool skinsLoading;
    private string? skinDraftPath;
    private string? activeSkinTextureB64;
    private string? activeCapeTextureB64;
    private CancellationTokenSource? skinToastCts;

    private void ShowSkinToast(string message, InfoBarSeverity severity = InfoBarSeverity.Success, bool autoDismiss = true)
    {
        skinToastCts?.Cancel();
        skinToastCts?.Dispose();
        skinToastCts = null;

        if (string.IsNullOrEmpty(message))
        {
            SkinStatusToast.IsOpen = false;
            SkinStatusToast.Visibility = Visibility.Collapsed;
            return;
        }

        SkinStatusToast.Severity = severity;
        SkinStatusToast.Message = message;
        SkinStatusToast.Visibility = Visibility.Visible;
        SkinStatusToast.IsOpen = true;

        if (autoDismiss)
        {
            var cts = new CancellationTokenSource();
            skinToastCts = cts;
            _ = DismissSkinToastAsync(cts.Token);
        }
    }

    private async Task DismissSkinToastAsync(CancellationToken token)
    {
        try
        {
            await Task.Delay(3000, token);
            if (!closed && !token.IsCancellationRequested)
            {
                SkinStatusToast.IsOpen = false;
                SkinStatusToast.Visibility = Visibility.Collapsed;
            }
        }
        catch (OperationCanceledException) { }
    }

    private void SkinStatusToastClosed(InfoBar sender, InfoBarClosedEventArgs args)
    {
        SkinStatusToast.Visibility = Visibility.Collapsed;
    }

    private async Task OpenSkinsPageAsync()
    {
        RememberPage("skins");
        SettingsPage.Visibility = Visibility.Collapsed;
        ProfileSettingsPage.Visibility = Visibility.Collapsed;
        DiscoverPage.Visibility = Visibility.Collapsed;
        ProjectPage.Visibility = Visibility.Collapsed;
        LibraryPage.Visibility = Visibility.Collapsed;
        LibraryHome.Visibility = Visibility.Collapsed;
        DownloadsPage.Visibility = Visibility.Collapsed;
        SkinsPage.Visibility = Visibility.Visible;
        BackButton.Visibility = Visibility.Visible;
        Navigation.SelectedItem = SkinNavigation;
        AnimatePageEntrance(SkinsPage);

        await EnsureSkinWebViewAsync();
        if (!skinsPageLoaded && !skinsLoading)
            await RefreshSkinsPageAsync();
    }

    private async Task EnsureSkinWebViewAsync()
    {
        if (skinWebViewReady) return;
        await skinWebViewGate.WaitAsync();
        try
        {
            if (skinWebViewReady) return;
            await Skin3DWebView.EnsureCoreWebView2Async();
            var settings = Skin3DWebView.CoreWebView2.Settings;
            settings.AreDefaultContextMenusEnabled = false;
            settings.AreDevToolsEnabled = false;
            settings.AreHostObjectsAllowed = false;
            settings.IsStatusBarEnabled = false;
            settings.IsWebMessageEnabled = false;
            Skin3DWebView.CoreWebView2.NewWindowRequested += (_, e) => e.Handled = true;
            Skin3DWebView.CoreWebView2.NavigationStarting += (_, e) =>
            {
                if (!string.Equals(e.Uri, "about:blank", StringComparison.OrdinalIgnoreCase)
                    && !e.Uri.StartsWith("data:", StringComparison.OrdinalIgnoreCase))
                    e.Cancel = true;
            };
            Skin3DWebView.DefaultBackgroundColor = Windows.UI.Color.FromArgb(0, 0, 0, 0);
            var loaded = new TaskCompletionSource();
            void OnDone(Microsoft.Web.WebView2.Core.CoreWebView2 s, Microsoft.Web.WebView2.Core.CoreWebView2NavigationCompletedEventArgs e)
            {
                Skin3DWebView.CoreWebView2.NavigationCompleted -= OnDone;
                loaded.TrySetResult();
            }
            Skin3DWebView.CoreWebView2.NavigationCompleted += OnDone;
            Skin3DWebView.NavigateToString(SkinViewerHtml);
            await loaded.Task;
            skinWebViewReady = true;
        }
        catch (Exception ex)
        {
            Program.WriteCrashLog("EnsureSkinWebViewAsync", ex);
            ShowSkinToast(Tr("Не вдалося ініціалізувати 3D-перегляд скіна: {0}", ex.Message), InfoBarSeverity.Error, autoDismiss: false);
        }
        finally
        {
            skinWebViewGate.Release();
        }
    }

    private async Task UpdateSkin3DAsync()
    {
        if (!skinWebViewReady || string.IsNullOrEmpty(activeSkinTextureB64)) return;
        var skinArg = JsonSerializer.Serialize("data:image/png;base64," + activeSkinTextureB64);
        var capeArg = string.IsNullOrEmpty(activeCapeTextureB64)
            ? "null"
            : JsonSerializer.Serialize("data:image/png;base64," + activeCapeTextureB64);
        var slimArg = SkinModelPicker.SelectedIndex == 1 ? "true" : "false";
        await Skin3DWebView.ExecuteScriptAsync($"window.setSkin({skinArg}, {slimArg}, {capeArg});");
    }

    private async Task RefreshSkinsPageAsync()
    {
        if (skinsLoading) return;
        skinsLoading = true;
        ShowSkinToast(Tr("Завантаження…"), InfoBarSeverity.Informational, autoDismiss: false);
        SkinChooseButton.IsEnabled = SkinResetButton.IsEnabled = SkinModelPicker.IsEnabled = false;
        try
        {
            var previewTask = core.Call<SkinPreview?>(new { method = "current_skin_preview" });
            var libraryTask = core.Call<SkinLibraryData>(new { method = "skin_library" });
            await Task.WhenAll(previewTask, libraryTask);

            var active = await previewTask;
            if (active is not null)
            {
                SkinModelPicker.SelectedIndex = active.variant == "slim" ? 1 : 0;
                activeSkinTextureB64 = active.texture ?? active.preview;
                activeCapeTextureB64 = active.cape_texture;
                SkinsPlayerName.Text = string.IsNullOrWhiteSpace(active.player_name) ? "Minecraft" : active.player_name;
                await UpdateSkin3DAsync();
            }

            var lib = await libraryTask;
            RenderSkinSections(lib);
            skinsPageLoaded = true;
            ShowSkinToast("");
        }
        catch (Exception error)
        {
            ShowSkinToast(error.Message, InfoBarSeverity.Error, autoDismiss: false);
        }
        finally
        {
            skinsLoading = false;
            SkinChooseButton.IsEnabled = SkinResetButton.IsEnabled = SkinModelPicker.IsEnabled = true;
        }
    }

    private void RenderSkinSections(SkinLibraryData lib)
    {
        SkinSectionsHost.Children.Clear();

        var custom = lib.skins.Where(s => s.source is "custom" or "custom_external").ToArray();
        var savedCards = new List<UIElement> { BuildAddSkinCard() };
        savedCards.AddRange(custom.Select(BuildSkinCard));
        SkinSectionsHost.Children.Add(BuildSkinExpander(Tr("Збережені скіни"), savedCards));

        if (!lib.online)
        {
            SkinSectionsHost.Children.Add(new InfoBar
            {
                IsOpen = true,
                IsClosable = false,
                Severity = InfoBarSeverity.Informational,
                Title = Tr("Немає підключення до інтернету"),
                Message = Tr("Стандартні скіни та плащі з’являться, коли з’єднання відновиться."),
            });
            return;
        }

        var groups = lib.skins
            .Where(s => s.source is not ("custom" or "custom_external"))
            .GroupBy(s => string.IsNullOrWhiteSpace(s.section) ? Tr("Усталені скіни") : s.section!);
        foreach (var group in groups)
            SkinSectionsHost.Children.Add(BuildSkinExpander(group.Key, group.Select(BuildSkinCard)));

        if (lib.capes.Length > 0)
        {
            var capeCards = new List<UIElement> { BuildNoCapeCard(lib.capes.All(c => !c.is_equipped)) };
            capeCards.AddRange(lib.capes.Select(BuildCapeCard));
            SkinSectionsHost.Children.Add(BuildSkinExpander(Tr("Плащі"), capeCards));
        }
    }

    private static Expander BuildSkinExpander(string header, IEnumerable<UIElement> cards)
    {
        var wrap = new VariableSizedWrapGrid
        {
            Orientation = Orientation.Horizontal,
            ItemWidth = 132,
            ItemHeight = 168,
            MaximumRowsOrColumns = 6
        };
        foreach (var card in cards)
            wrap.Children.Add(card);

        return new Expander
        {
            Header = header,
            IsExpanded = true,
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            Content = wrap
        };
    }

    private Border BuildAddSkinCard()
    {
        var stack = new StackPanel
        {
            Spacing = 6,
            VerticalAlignment = VerticalAlignment.Center,
            HorizontalAlignment = HorizontalAlignment.Center
        };
        stack.Children.Add(new FontIcon { Glyph = "\uE710", FontSize = 22 });
        stack.Children.Add(new TextBlock
        {
            Text = Tr("Додати скін"),
            FontWeight = FontWeights.SemiBold,
            HorizontalAlignment = HorizontalAlignment.Center
        });
        stack.Children.Add(new TextBlock
        {
            Text = Tr("Перетягніть сюди"),
            FontSize = 11,
            Opacity = 0.65,
            HorizontalAlignment = HorizontalAlignment.Center
        });

        var button = new Button
        {
            Content = stack,
            HorizontalAlignment = HorizontalAlignment.Stretch,
            VerticalAlignment = VerticalAlignment.Stretch,
            AllowDrop = true
        };
        button.Click += ChooseSkinClick;
        button.DragOver += (_, args) =>
        {
            if (args.DataView.Contains(StandardDataFormats.StorageItems))
                args.AcceptedOperation = DataPackageOperation.Copy;
        };
        button.Drop += async (_, args) =>
        {
            try
            {
                if (!args.DataView.Contains(StandardDataFormats.StorageItems)) return;
                var items = await args.DataView.GetStorageItemsAsync();
                var png = items.OfType<StorageFile>()
                    .FirstOrDefault(f => Path.GetExtension(f.Path).Equals(".png", StringComparison.OrdinalIgnoreCase));
                if (png is not null) await LoadDraftSkinAsync(png.Path);
            }
            catch (Exception ex)
            {
                Program.WriteCrashLog("SkinDropButton.Drop", ex);
                ShowSkinToast(ex.Message, InfoBarSeverity.Error);
            }
        };

        return new Border
        {
            Margin = new Thickness(4),
            CornerRadius = new CornerRadius(10),
            Child = button
        };
    }

    private Border BuildSkinCard(SkinEntry skin)
    {
        var title = !string.IsNullOrWhiteSpace(skin.name) ? skin.name : skin.texture_key[..Math.Min(8, skin.texture_key.Length)];
        var preview = new Image
        {
            Width = 96,
            Height = 110,
            Stretch = Stretch.Uniform,
            HorizontalAlignment = HorizontalAlignment.Center
        };
        if (!string.IsNullOrEmpty(skin.preview))
            _ = SetPngSource(preview, skin.preview);

        var body = new StackPanel { Spacing = 6, HorizontalAlignment = HorizontalAlignment.Stretch };
        body.Children.Add(preview);
        body.Children.Add(new TextBlock
        {
            Text = title,
            FontSize = 12,
            TextTrimming = TextTrimming.CharacterEllipsis,
            HorizontalAlignment = HorizontalAlignment.Center
        });

        var btn = new Button
        {
            Content = body,
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            VerticalAlignment = VerticalAlignment.Stretch,
            IsEnabled = !skin.is_equipped,
            Padding = new Thickness(8)
        };
        btn.Click += async (_, _) => await EquipSkinAsync(skin);

        var root = new Grid();
        root.Children.Add(btn);
        if (skin.is_equipped)
        {
            root.Children.Add(new FontIcon
            {
                Glyph = "\uE73E",
                FontSize = 14,
                HorizontalAlignment = HorizontalAlignment.Right,
                VerticalAlignment = VerticalAlignment.Top,
                Margin = new Thickness(0, 6, 8, 0)
            });
        }
        else if (skin.source == "custom")
        {
            var del = new Button
            {
                Content = new FontIcon { Glyph = "\uE74D", FontSize = 11 },
                Padding = new Thickness(4),
                HorizontalAlignment = HorizontalAlignment.Right,
                VerticalAlignment = VerticalAlignment.Top,
                Margin = new Thickness(0, 4, 4, 0)
            };
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(del, Tr("Видалити"));
            ToolTipService.SetToolTip(del, Tr("Видалити"));
            del.Click += async (_, _) => await RemoveSkinAsync(skin);
            root.Children.Add(del);
        }

        var border = new Border
        {
            Margin = new Thickness(4),
            CornerRadius = new CornerRadius(10),
            BorderThickness = new Thickness(skin.is_equipped ? 2 : 0),
            Child = root
        };
        if (skin.is_equipped)
            ApplyResourceStyle(border, "DynamicAccentBorderStyle");
        return border;
    }

    private Border BuildNoCapeCard(bool equipped)
    {
        var body = new StackPanel { Spacing = 8, VerticalAlignment = VerticalAlignment.Center };
        body.Children.Add(new FontIcon { Glyph = "\uF140", FontSize = 24, HorizontalAlignment = HorizontalAlignment.Center });
        body.Children.Add(new TextBlock { Text = Tr("Без плаща"), FontSize = 12, HorizontalAlignment = HorizontalAlignment.Center });
        var btn = new Button
        {
            Content = body,
            HorizontalAlignment = HorizontalAlignment.Stretch,
            VerticalAlignment = VerticalAlignment.Stretch,
            IsEnabled = !equipped
        };
        btn.Click += async (_, _) => await EquipCapeAsync(null);
        return WrapCapeCard(btn, equipped);
    }

    private Border BuildCapeCard(CapeEntry cape)
    {
        var preview = new Image
        {
            Width = 96,
            Height = 104,
            Stretch = Stretch.Uniform,
            HorizontalAlignment = HorizontalAlignment.Center
        };
        if (!string.IsNullOrEmpty(cape.preview))
            _ = SetPngSource(preview, cape.preview);
        var body = new StackPanel { Spacing = 6 };
        body.Children.Add(preview);
        body.Children.Add(new TextBlock
        {
            Text = cape.name,
            FontSize = 12,
            TextTrimming = TextTrimming.CharacterEllipsis,
            HorizontalAlignment = HorizontalAlignment.Center
        });
        var btn = new Button
        {
            Content = body,
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            VerticalAlignment = VerticalAlignment.Stretch,
            IsEnabled = !cape.is_equipped,
            Padding = new Thickness(8)
        };
        btn.Click += async (_, _) => await EquipCapeAsync(cape.id);
        return WrapCapeCard(btn, cape.is_equipped);
    }

    private Border WrapCapeCard(Button btn, bool equipped)
    {
        var root = new Grid();
        root.Children.Add(btn);
        if (equipped)
        {
            root.Children.Add(new FontIcon
            {
                Glyph = "\uE73E",
                FontSize = 14,
                HorizontalAlignment = HorizontalAlignment.Right,
                VerticalAlignment = VerticalAlignment.Top,
                Margin = new Thickness(0, 6, 8, 0)
            });
        }
        var border = new Border
        {
            Margin = new Thickness(4),
            CornerRadius = new CornerRadius(10),
            BorderThickness = new Thickness(equipped ? 2 : 0),
            Child = root
        };
        if (equipped)
            ApplyResourceStyle(border, "DynamicAccentBorderStyle");
        return border;
    }

    private async void ChooseSkinClick(object sender, RoutedEventArgs e)
    {
        try
        {
            var picker = new FileOpenPicker { FileTypeFilter = { ".png" } };
            WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(this));
            var file = await picker.PickSingleFileAsync();
            if (file is not null) await LoadDraftSkinAsync(file.Path);
        }
        catch (Exception ex)
        {
            Program.WriteCrashLog("ChooseSkinClick", ex);
            ShowSkinToast(ex.Message, InfoBarSeverity.Error);
        }
    }

    private async Task LoadDraftSkinAsync(string path)
    {
        skinDraftPath = path;
        try
        {
            var variant = SkinModelPicker.SelectedIndex == 1 ? "slim" : "classic";
            var draft = await core.Call<SkinPreview>(new { method = "preview_skin", path, variant });
            activeSkinTextureB64 = draft.texture ?? draft.preview;
            SkinApplyButton.Visibility = Visibility.Visible;
            ShowSkinToast(Path.GetFileName(path), InfoBarSeverity.Informational);
            await UpdateSkin3DAsync();
        }
        catch (Exception error)
        {
            skinDraftPath = null;
            SkinApplyButton.Visibility = Visibility.Collapsed;
            ShowSkinToast(error.Message, InfoBarSeverity.Error, autoDismiss: false);
        }
    }

    private async void SkinModelChanged(object sender, SelectionChangedEventArgs e)
    {
        try
        {
            if (!ready || SkinsPage.Visibility != Visibility.Visible) return;
            if (skinDraftPath is not null)
                await LoadDraftSkinAsync(skinDraftPath);
            else
                await UpdateSkin3DAsync();
        }
        catch (Exception ex)
        {
            Program.WriteCrashLog("SkinModelChanged", ex);
            ShowSkinToast(ex.Message, InfoBarSeverity.Error);
        }
    }

    private async void ApplyDraftSkinClick(object sender, RoutedEventArgs e)
    {
        if (skinDraftPath is null) return;
        var variant = SkinModelPicker.SelectedIndex == 1 ? "slim" : "classic";
        await Run(async () =>
        {
            await core.Call<JsonElement>(new { method = "upload_skin", path = skinDraftPath, variant });
            skinDraftPath = null;
            SkinApplyButton.Visibility = Visibility.Collapsed;
            await RefreshSkinsPageAsync();
            await RefreshAccountAvatar();
            ShowSkinToast(Tr("Скін Minecraft застосовано."));
        }, waitForCore: true);
    }

    private async void ResetSkinClick(object sender, RoutedEventArgs e)
    {
        try
        {
            var dialog = Editor(Tr("Скинути скін і плащ?"), Tr("Minecraft повернеться до стандартного скіна."), Tr("Скинути"));
            dialog.DefaultButton = ContentDialogButton.Close;
            if (await ShowDialogAsync(dialog) != ContentDialogResult.Primary) return;
            await Run(async () =>
            {
                await core.Call<JsonElement>(new { method = "reset_skin" });
                skinDraftPath = null;
                SkinApplyButton.Visibility = Visibility.Collapsed;
                await RefreshSkinsPageAsync();
                await RefreshAccountAvatar();
                ShowSkinToast(Tr("Скін Minecraft скинуто."));
            }, waitForCore: true);
        }
        catch (Exception ex)
        {
            Program.WriteCrashLog("ResetSkinClick", ex);
            ShowSkinToast(ex.Message, InfoBarSeverity.Error);
        }
    }

    private async Task EquipSkinAsync(SkinEntry skin) => await Run(async () =>
    {
        await core.Call<JsonElement>(new { method = "equip_skin", texture_key = skin.texture_key, cape_id = skin.cape_id });
        skinDraftPath = null;
        SkinApplyButton.Visibility = Visibility.Collapsed;
        await RefreshSkinsPageAsync();
        await RefreshAccountAvatar();
        ShowSkinToast(Tr("Скін Minecraft застосовано."));
    }, waitForCore: true);

    private async Task RemoveSkinAsync(SkinEntry skin)
    {
        var title = string.IsNullOrWhiteSpace(skin.name) ? Tr("Видалити скін?") : Tr("Видалити скін «{0}»?", skin.name);
        var confirm = Editor(title, Tr("Цей скін буде видалено з вашої бібліотеки."), Tr("Видалити"));
        confirm.DefaultButton = ContentDialogButton.Close;
        if (await ShowDialogAsync(confirm) != ContentDialogResult.Primary) return;
        await Run(async () =>
        {
            await core.Call<JsonElement>(new { method = "remove_skin", texture_key = skin.texture_key });
            await RefreshSkinsPageAsync();
            ShowSkinToast(Tr("Скін видалено."));
        }, waitForCore: true);
    }

    private async Task EquipCapeAsync(string? capeId) => await Run(async () =>
    {
        await core.Call<JsonElement>(new { method = "equip_cape", cape_id = capeId });
        await RefreshSkinsPageAsync();
        await RefreshAccountAvatar();
        ShowSkinToast(Tr("Плащ оновлено."));
    }, waitForCore: true);

    private const string SkinViewerHtml = """
<!doctype html>
<html>
<head>
<meta charset="utf-8">
<style>
  html, body { margin: 0; width: 100%; height: 100%; overflow: hidden; background: transparent; user-select: none; }
  canvas { width: 100%; height: 100%; display: block; cursor: grab; }
  canvas:active { cursor: grabbing; }
</style>
</head>
<body>
<canvas id="c"></canvas>
<script>
const canvas = document.getElementById('c');
const gl = canvas.getContext('webgl', { alpha: true, antialias: true });
const vs = `
attribute vec3 aPos;
attribute vec2 aUv;
attribute vec3 aNorm;
uniform mat4 uMvp;
uniform mat4 uModel;
varying vec2 vUv;
varying float vLight;
void main() {
  gl_Position = uMvp * vec4(aPos, 1.0);
  vUv = aUv;
  vec3 n = normalize((uModel * vec4(aNorm, 0.0)).xyz);
  vLight = 0.68 + 0.32 * max(dot(n, normalize(vec3(0.35, 0.8, 0.55))), 0.0);
}`;
const fs = `
precision mediump float;
uniform sampler2D uTex;
varying vec2 vUv;
varying float vLight;
void main() {
  vec4 col = texture2D(uTex, vUv);
  if (col.a < 0.1) discard;
  gl_FragColor = vec4(col.rgb * vLight, col.a);
}`;
function sh(t, s) { const x = gl.createShader(t); gl.shaderSource(x, s); gl.compileShader(x); return x; }
const prog = gl.createProgram();
gl.attachShader(prog, sh(gl.VERTEX_SHADER, vs));
gl.attachShader(prog, sh(gl.FRAGMENT_SHADER, fs));
gl.linkProgram(prog);
gl.useProgram(prog);
const aPos = gl.getAttribLocation(prog, 'aPos');
const aUv = gl.getAttribLocation(prog, 'aUv');
const aNorm = gl.getAttribLocation(prog, 'aNorm');
const uMvp = gl.getUniformLocation(prog, 'uMvp');
const uModel = gl.getUniformLocation(prog, 'uModel');
gl.enable(gl.DEPTH_TEST);

function mul(a, b) {
  const r = new Float32Array(16);
  for (let i = 0; i < 4; i++) for (let j = 0; j < 4; j++) {
    let s = 0; for (let k = 0; k < 4; k++) s += a[k*4+j]*b[i*4+k]; r[i*4+j] = s;
  }
  return r;
}
function persp(fov, asp, n, f) {
  const t = 1/Math.tan(fov/2), nf = 1/(n-f);
  return new Float32Array([t/asp,0,0,0, 0,t,0,0, 0,0,(f+n)*nf,-1, 0,0,2*f*n*nf,0]);
}
function rotY(a){const c=Math.cos(a),s=Math.sin(a);return new Float32Array([c,0,-s,0, 0,1,0,0, s,0,c,0, 0,0,0,1]);}
function rotX(a){const c=Math.cos(a),s=Math.sin(a);return new Float32Array([1,0,0,0, 0,c,s,0, 0,-s,c,0, 0,0,0,1]);}
function trans(x,y,z){return new Float32Array([1,0,0,0, 0,1,0,0, 0,0,1,0, x,y,z,1]);}

function boxMesh(sx, sy, sz, cx, cy, cz, u, v, w, h, d, tw, th, rx = 0) {
  const hx=sx/2, hy=sy/2, hz=sz/2;
  const faces = [
    { p:[[-hx,-hy,hz],[hx,-hy,hz],[hx,hy,hz],[-hx,hy,hz]], n:[0,0,1], uv:[u+d, v+d, w, h] },
    { p:[[hx,-hy,-hz],[-hx,-hy,-hz],[-hx,hy,-hz],[hx,hy,-hz]], n:[0,0,-1], uv:[u+d+w+d, v+d, w, h] },
    { p:[[hx,-hy,hz],[hx,-hy,-hz],[hx,hy,-hz],[hx,hy,hz]], n:[1,0,0], uv:[u+d+w, v+d, d, h] },
    { p:[[-hx,-hy,-hz],[-hx,-hy,hz],[-hx,hy,hz],[-hx,hy,-hz]], n:[-1,0,0], uv:[u, v+d, d, h] },
    { p:[[-hx,hy,hz],[hx,hy,hz],[hx,hy,-hz],[-hx,hy,-hz]], n:[0,1,0], uv:[u+d, v, w, d] },
    { p:[[-hx,-hy,-hz],[hx,-hy,-hz],[hx,-hy,hz],[-hx,-hy,hz]], n:[0,-1,0], uv:[u+d+w, v, w, d] }
  ];
  const pos=[], uvs=[], norm=[], idx=[];
  const cr = Math.cos(rx), sr = Math.sin(rx);
  faces.forEach((f, fi) => {
    const base = fi * 4;
    const [ux, vy, uw, vh] = f.uv;
    const coords = [[ux/tw,(vy+vh)/th],[(ux+uw)/tw,(vy+vh)/th],[(ux+uw)/tw,vy/th],[ux/tw,vy/th]];
    for (let i=0; i<4; i++) {
      let [px, py, pz] = f.p[i];
      if (rx !== 0) { const ny = py*cr - pz*sr, nz = py*sr + pz*cr; py = ny; pz = nz; }
      pos.push(px+cx, py+cy, pz+cz);
      let [nx, ny, nz] = f.n;
      if (rx !== 0) { const rny = ny*cr - nz*sr, rnz = ny*sr + nz*cr; ny = rny; nz = rnz; }
      norm.push(nx, ny, nz);
      uvs.push(coords[i][0], coords[i][1]);
    }
    idx.push(base, base+1, base+2, base, base+2, base+3);
  });
  const mk = (arr, t) => { const b = gl.createBuffer(); gl.bindBuffer(t, b); gl.bufferData(t, arr, gl.STATIC_DRAW); return b; };
  return { pos: mk(new Float32Array(pos), gl.ARRAY_BUFFER), uv: mk(new Float32Array(uvs), gl.ARRAY_BUFFER), norm: mk(new Float32Array(norm), gl.ARRAY_BUFFER), idx: mk(new Uint16Array(idx), gl.ELEMENT_ARRAY_BUFFER), count: idx.length };
}

function buildSkinMeshes(slim, modern) {
  const th = modern ? 64 : 32, aw = (slim && modern) ? 3 : 4, ax = 4 + aw/2;
  const m = [
    boxMesh(8,8,8, 0,12,0, 0,0, 8,8,8, 64,th),
    boxMesh(8,12,4, 0,2,0, 16,16, 8,12,4, 64,th),
    boxMesh(aw,12,4, -ax,2,0, 40,16, aw,12,4, 64,th),
    boxMesh(4,12,4, -2,-10,0, 0,16, 4,12,4, 64,th),
  ];
  if (modern) {
    m.push(boxMesh(aw,12,4, ax,2,0, 32,48, aw,12,4, 64,64));
    m.push(boxMesh(4,12,4, 2,-10,0, 16,48, 4,12,4, 64,64));
    m.push(boxMesh(8.7,8.7,8.7, 0,12,0, 32,0, 8,8,8, 64,64));
    m.push(boxMesh(8.5,12.5,4.5, 0,2,0, 16,32, 8,12,4, 64,64));
    m.push(boxMesh(aw+0.5,12.5,4.5, -ax,2,0, 40,32, aw,12,4, 64,64));
    m.push(boxMesh(aw+0.5,12.5,4.5, ax,2,0, 48,48, aw,12,4, 64,64));
    m.push(boxMesh(4.5,12.5,4.5, -2,-10,0, 0,32, 4,12,4, 64,64));
    m.push(boxMesh(4.5,12.5,4.5, 2,-10,0, 0,48, 4,12,4, 64,64));
  } else {
    m.push(boxMesh(aw,12,4, ax,2,0, 40,16, aw,12,4, 64,32));
    m.push(boxMesh(4,12,4, 2,-10,0, 0,16, 4,12,4, 64,32));
  }
  return m;
}
const capeMesh = boxMesh(10,16,1, 0,0,-2.6, 0,0, 10,16,1, 64,32, -0.18);

let skinTex = null, capeTex = null, skinMeshes = [];
let yaw = 0.35, pitch = 0.08, dragging = false, lx = 0, ly = 0;

function loadTex(url, cb) {
  const img = new Image();
  img.onload = () => {
    const t = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, t);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, img);
    cb(t, img.height === 64);
  };
  img.src = url;
}

window.setSkin = (skinUrl, slim, capeUrl) => {
  loadTex(skinUrl, (t, modern) => {
    if (skinTex) gl.deleteTexture(skinTex);
    skinTex = t;
    for (const m of skinMeshes) {
      gl.deleteBuffer(m.pos);
      gl.deleteBuffer(m.uv);
      gl.deleteBuffer(m.norm);
      gl.deleteBuffer(m.idx);
    }
    skinMeshes = buildSkinMeshes(slim, modern);
    draw();
    requestAnimationFrame(draw);
  });
  if (capeUrl) loadTex(capeUrl, (t) => {
    if (capeTex) gl.deleteTexture(capeTex);
    capeTex = t;
    draw();
    requestAnimationFrame(draw);
  });
  else {
    if (capeTex) gl.deleteTexture(capeTex);
    capeTex = null;
    draw();
    requestAnimationFrame(draw);
  }
};

function drawMesh(m, tex) {
  gl.bindTexture(gl.TEXTURE_2D, tex);
  gl.bindBuffer(gl.ARRAY_BUFFER, m.pos); gl.enableVertexAttribArray(aPos); gl.vertexAttribPointer(aPos, 3, gl.FLOAT, false, 0, 0);
  gl.bindBuffer(gl.ARRAY_BUFFER, m.uv); gl.enableVertexAttribArray(aUv); gl.vertexAttribPointer(aUv, 2, gl.FLOAT, false, 0, 0);
  gl.bindBuffer(gl.ARRAY_BUFFER, m.norm); gl.enableVertexAttribArray(aNorm); gl.vertexAttribPointer(aNorm, 3, gl.FLOAT, false, 0, 0);
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, m.idx);
  gl.drawElements(gl.TRIANGLES, m.count, gl.UNSIGNED_SHORT, 0);
}

function draw() {
  const dpr = window.devicePixelRatio || 1;
  const w = Math.max(1, canvas.clientWidth * dpr), h = Math.max(1, canvas.clientHeight * dpr);
  if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; }
  gl.viewport(0, 0, w, h);
  gl.clearColor(0,0,0,0);
  gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
  const model = mul(rotX(pitch), rotY(yaw));
  const mvp = mul(persp(0.6, w/h, 1, 200), mul(trans(0, -1.5, -52), model));
  gl.uniformMatrix4fv(uMvp, false, mvp);
  gl.uniformMatrix4fv(uModel, false, model);
  if (skinTex) for (const m of skinMeshes) drawMesh(m, skinTex);
  if (capeTex) drawMesh(capeMesh, capeTex);
}

canvas.addEventListener('pointerdown', e => { dragging = true; lx = e.clientX; ly = e.clientY; canvas.setPointerCapture(e.pointerId); });
canvas.addEventListener('pointermove', e => {
  if (!dragging) return;
  yaw += (e.clientX - lx) * 0.015;
  pitch = Math.max(-0.35, Math.min(0.35, pitch + (e.clientY - ly) * 0.01));
  lx = e.clientX; ly = e.clientY;
  draw();
});
canvas.addEventListener('pointerup', () => { dragging = false; });
window.addEventListener('resize', draw);
</script>
</body>
</html>
""";
}
