using System.Runtime.InteropServices;

using static Gradient.InterfaceText;

namespace Gradient;

internal sealed class TrayIcon : IDisposable
{
    private const uint NIM_ADD = 0x00000000;
    private const uint NIM_MODIFY = 0x00000001;
    private const uint NIM_DELETE = 0x00000002;
    private const uint NIF_MESSAGE = 0x00000001;
    private const uint NIF_ICON = 0x00000002;
    private const uint NIF_TIP = 0x00000004;
    private const uint NIF_INFO = 0x00000010;
    private const uint NIIF_INFO = 0x00000001;
    private const uint NIIF_ERROR = 0x00000003;
    private const uint IMAGE_ICON = 1;
    private const uint LR_LOADFROMFILE = 0x00000010;
    private const uint LR_DEFAULTSIZE = 0x00000040;
    private const uint MF_STRING = 0x00000000;
    private const uint MF_SEPARATOR = 0x00000800;
    private const uint TPM_RETURNCMD = 0x0100;
    private const uint TPM_RIGHTBUTTON = 0x0002;
    private const uint WM_NULL = 0x0000;
    private const uint WM_APP = 0x8000;
    private const uint WM_TRAYICON = WM_APP + 0x42;
    private const uint WM_LBUTTONUP = 0x0202;
    private const uint WM_LBUTTONDBLCLK = 0x0203;
    private const uint WM_RBUTTONUP = 0x0205;
    private const uint WM_CONTEXTMENU = 0x007B;
    private const nuint SubclassId = 0x475244;
    private const uint CmdOpen = 1001;
    private const uint CmdExit = 1002;
    private const uint CmdProfileBase = 2000;

    private readonly nint hwnd;
    private readonly string iconPath;
    private readonly Action onOpen;
    private readonly Action onExit;
    private readonly Func<IReadOnlyList<(string id, string name)>>? getProfiles;
    private readonly Action<string>? onLaunchProfile;
    private readonly SubclassProc subclassProc;
    private nint hIcon;
    private bool subclassed;
    private bool visible;
    private bool disposed;

    public TrayIcon(
        nint hwnd,
        string iconPath,
        Action onOpen,
        Action onExit,
        Func<IReadOnlyList<(string id, string name)>>? getProfiles = null,
        Action<string>? onLaunchProfile = null)
    {
        this.hwnd = hwnd;
        this.iconPath = iconPath;
        this.onOpen = onOpen;
        this.onExit = onExit;
        this.getProfiles = getProfiles;
        this.onLaunchProfile = onLaunchProfile;
        subclassProc = WindowProc;
    }

    public void Show()
    {
        if (disposed || visible || hwnd == 0) return;
        EnsureSubclass();
        if (hIcon == 0 && File.Exists(iconPath))
            hIcon = LoadImageW(0, iconPath, IMAGE_ICON, 0, 0, LR_LOADFROMFILE | LR_DEFAULTSIZE);

        var data = CreateData();
        data.uFlags = NIF_MESSAGE | NIF_TIP | (hIcon != 0 ? NIF_ICON : 0);
        data.uCallbackMessage = WM_TRAYICON;
        data.hIcon = hIcon;
        data.szTip = "Gradient Launcher";
        visible = Shell_NotifyIconW(NIM_ADD, ref data);
    }

    public void Hide()
    {
        if (!visible || hwnd == 0) return;
        var data = CreateData();
        Shell_NotifyIconW(NIM_DELETE, ref data);
        visible = false;
    }

    public void ShowNotification(string title, string message, bool isError = false)
    {
        if (disposed || hwnd == 0) return;
        if (!visible) Show();
        if (!visible) return;
        var data = CreateData();
        data.uFlags = NIF_INFO;
        data.szInfoTitle = title.Length > 63 ? title[..63] : title;
        data.szInfo = message.Length > 255 ? message[..255] : message;
        data.dwInfoFlags = isError ? NIIF_ERROR : NIIF_INFO;
        Shell_NotifyIconW(NIM_MODIFY, ref data);
    }

    private NOTIFYICONDATAW CreateData() => new()
    {
        cbSize = (uint)Marshal.SizeOf<NOTIFYICONDATAW>(),
        hWnd = hwnd,
        uID = 1
    };

    private void EnsureSubclass()
    {
        if (subclassed || hwnd == 0) return;
        subclassed = SetWindowSubclass(hwnd, subclassProc, SubclassId, 0);
    }

    private nint WindowProc(nint hWnd, uint msg, nuint wParam, nint lParam, nuint idSubclass, nuint dwRefData)
    {
        try
        {
            if (msg == WM_TRAYICON)
            {
                var mouseMsg = (uint)(lParam.ToInt64() & 0xFFFF);
                if (mouseMsg is WM_LBUTTONUP or WM_LBUTTONDBLCLK)
                    onOpen();
                else if (mouseMsg is WM_RBUTTONUP or WM_CONTEXTMENU)
                    ShowContextMenu();
                return 0;
            }
            return DefSubclassProc(hWnd, msg, wParam, lParam);
        }
        catch (Exception ex)
        {
            Program.WriteCrashLog("TrayIcon.WindowProc", ex);
            return 0;
        }
    }

    private void ShowContextMenu()
    {
        var menu = CreatePopupMenu();
        if (menu == 0) return;
        try
        {
            AppendMenuW(menu, MF_STRING, CmdOpen, Tr("Відкрити Gradient"));
            var profiles = getProfiles?.Invoke();
            if (profiles is { Count: > 0 } && onLaunchProfile is not null)
            {
                AppendMenuW(menu, MF_SEPARATOR, 0, "");
                for (var i = 0; i < Math.Min(profiles.Count, 6); i++)
                    AppendMenuW(menu, MF_STRING, CmdProfileBase + (uint)i, profiles[i].name.Replace("&", "&&", StringComparison.Ordinal));
            }
            AppendMenuW(menu, MF_SEPARATOR, 0, "");
            AppendMenuW(menu, MF_STRING, CmdExit, Tr("Зупинити гру й вийти"));
            GetCursorPos(out var pt);
            SetForegroundWindow(hwnd);
            var cmd = TrackPopupMenuEx(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.X, pt.Y, hwnd, 0);
            PostMessageW(hwnd, WM_NULL, 0, 0);
            if (cmd == CmdOpen) onOpen();
            else if (cmd == CmdExit) onExit();
            else if (cmd >= CmdProfileBase && profiles is not null && onLaunchProfile is not null)
            {
                var idx = (int)(cmd - CmdProfileBase);
                if (idx >= 0 && idx < Math.Min(profiles.Count, 6))
                    onLaunchProfile(profiles[idx].id);
            }
        }
        finally
        {
            DestroyMenu(menu);
        }
    }

    public void Dispose()
    {
        if (disposed) return;
        disposed = true;
        Hide();
        if (subclassed && hwnd != 0)
        {
            RemoveWindowSubclass(hwnd, subclassProc, SubclassId);
            subclassed = false;
        }
        if (hIcon != 0)
        {
            DestroyIcon(hIcon);
            hIcon = 0;
        }
    }

    private delegate nint SubclassProc(nint hWnd, uint msg, nuint wParam, nint lParam, nuint idSubclass, nuint dwRefData);

    [StructLayout(LayoutKind.Sequential)]
    private struct POINT { public int X; public int Y; }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct NOTIFYICONDATAW
    {
        public uint cbSize;
        public nint hWnd;
        public uint uID;
        public uint uFlags;
        public uint uCallbackMessage;
        public nint hIcon;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)]
        public string szTip;
        public uint dwState;
        public uint dwStateMask;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 256)]
        public string szInfo;
        public uint uVersion;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 64)]
        public string szInfoTitle;
        public uint dwInfoFlags;
        public Guid guidItem;
        public nint hBalloonIcon;
    }

    [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool Shell_NotifyIconW(uint dwMessage, ref NOTIFYICONDATAW lpData);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern nint LoadImageW(nint hInst, string name, uint type, int cx, int cy, uint fuLoad);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool DestroyIcon(nint hIcon);

    [DllImport("user32.dll")]
    private static extern nint CreatePopupMenu();

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool AppendMenuW(nint hMenu, uint uFlags, nuint uIDNewItem, string lpNewItem);

    [DllImport("user32.dll")]
    private static extern uint TrackPopupMenuEx(nint hMenu, uint uFlags, int x, int y, nint hwnd, nint lptpm);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool DestroyMenu(nint hMenu);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool GetCursorPos(out POINT lpPoint);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool SetForegroundWindow(nint hWnd);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool PostMessageW(nint hWnd, uint msg, nuint wParam, nint lParam);

    [DllImport("comctl32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool SetWindowSubclass(nint hWnd, SubclassProc pfnSubclass, nuint uIdSubclass, nuint dwRefData);

    [DllImport("comctl32.dll")]
    private static extern nint DefSubclassProc(nint hWnd, uint msg, nuint wParam, nint lParam);

    [DllImport("comctl32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool RemoveWindowSubclass(nint hWnd, SubclassProc pfnSubclass, nuint uIdSubclass);
}
