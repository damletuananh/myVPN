using System;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Interop;
using System.Windows.Media;

namespace Pr4daVPN.App.Services;

public sealed class TrayIconManager : IDisposable
{
    private const int NIM_ADD = 0x00000000;
    private const int NIM_MODIFY = 0x00000001;
    private const int NIM_DELETE = 0x00000002;
    private const int NIM_SETVERSION = 0x00000004;

    private const int NIF_MESSAGE = 0x00000001;
    private const int NIF_ICON = 0x00000002;
    private const int NIF_TIP = 0x00000004;

    private const int NOTIFYICON_VERSION_4 = 4;

    private const int WM_USER = 0x0400;
    private const int WM_TRAYICON = WM_USER + 2048;

    private const int WM_LBUTTONUP = 0x0202;
    private const int WM_LBUTTONDBLCLK = 0x0203;
    private const int WM_RBUTTONUP = 0x0205;
    private const int WM_CONTEXTMENU = 0x007B;
    private const int NIN_SELECT = WM_USER + 0;

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct NOTIFYICONDATA
    {
        public int cbSize;
        public IntPtr hWnd;
        public int uID;
        public int uFlags;
        public int uCallbackMessage;
        public IntPtr hIcon;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)]
        public string szTip;
        public int dwState;
        public int dwStateMask;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 256)]
        public string szInfo;
        public int uTimeoutOrVersion;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 64)]
        public string szInfoTitle;
        public int dwInfoFlags;
        public Guid guidItem;
        public IntPtr hBalloonIcon;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct POINT
    {
        public int X;
        public int Y;
    }

    [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
    private static extern bool Shell_NotifyIcon(int dwMessage, ref NOTIFYICONDATA lpData);

    [DllImport("shell32.dll", CharSet = CharSet.Auto)]
    private static extern uint ExtractIconEx(string szFileName, int nIconIndex, IntPtr[]? phiconLarge, IntPtr[]? phiconSmall, uint nIcons);

    [DllImport("user32.dll")]
    private static extern IntPtr LoadIcon(IntPtr hInstance, IntPtr lpIconName);

    [DllImport("user32.dll", SetLastError = true, CharSet = CharSet.Auto)]
    private static extern IntPtr LoadImage(IntPtr hinst, string lpszName, uint uType, int cxDesired, int cyDesired, uint fuLoad);

    [DllImport("user32.dll")]
    private static extern bool DestroyIcon(IntPtr hIcon);

    [DllImport("user32.dll")]
    private static extern bool SetForegroundWindow(IntPtr hWnd);

    [DllImport("user32.dll")]
    private static extern bool GetCursorPos(out POINT lpPoint);

    private readonly Window _window;
    private readonly Action _onOpen;
    private readonly Action _onToggleTunnel;
    private readonly Action _onExit;

    private IntPtr _hwnd;
    private HwndSource? _hwndSource;
    private IntPtr _hIcon;
    private bool _isCustomIcon;
    private bool _isAdded;
    private bool _disposed;

    private ContextMenu? _contextMenu;
    private MenuItem? _statusItem;
    private MenuItem? _toggleItem;

    public TrayIconManager(Window window, Action onOpen, Action onToggleTunnel, Action onExit)
    {
        _window = window ?? throw new ArgumentNullException(nameof(window));
        _onOpen = onOpen ?? throw new ArgumentNullException(nameof(onOpen));
        _onToggleTunnel = onToggleTunnel ?? throw new ArgumentNullException(nameof(onToggleTunnel));
        _onExit = onExit ?? throw new ArgumentNullException(nameof(onExit));

        _hwnd = new WindowInteropHelper(_window).EnsureHandle();
        _hwndSource = HwndSource.FromHwnd(_hwnd);
        _hwndSource?.AddHook(WndProc);

        _hIcon = LoadAppIcon();
        CreateContextMenu();

        AddTrayIcon("Pr4daVPN - Chưa kết nối");
    }

    private IntPtr LoadAppIcon()
    {
        try
        {
            string icoPath = System.IO.Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "app.ico");
            if (System.IO.File.Exists(icoPath))
            {
                IntPtr hFileIcon = LoadImage(IntPtr.Zero, icoPath, 1 /* IMAGE_ICON */, 32, 32, 0x00000010 /* LR_LOADFROMFILE */);
                if (hFileIcon != IntPtr.Zero)
                {
                    _isCustomIcon = true;
                    return hFileIcon;
                }
            }

            if (!string.IsNullOrEmpty(Environment.ProcessPath))
            {
                IntPtr[] smallIcons = new IntPtr[1];
                if (ExtractIconEx(Environment.ProcessPath, 0, null, smallIcons, 1) > 0 && smallIcons[0] != IntPtr.Zero)
                {
                    _isCustomIcon = true;
                    return smallIcons[0];
                }
            }
        }
        catch { }

        // Fallback to standard application icon
        return LoadIcon(IntPtr.Zero, (IntPtr)32512); // IDI_APPLICATION
    }

    private void AddTrayIcon(string tooltip)
    {
        var nid = new NOTIFYICONDATA
        {
            cbSize = Marshal.SizeOf<NOTIFYICONDATA>(),
            hWnd = _hwnd,
            uID = 1001,
            uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage = WM_TRAYICON,
            hIcon = _hIcon,
            szTip = tooltip.Length > 127 ? tooltip[..127] : tooltip,
            uTimeoutOrVersion = NOTIFYICON_VERSION_4
        };

        _isAdded = Shell_NotifyIcon(NIM_ADD, ref nid);
        Shell_NotifyIcon(NIM_SETVERSION, ref nid);
    }

    public void UpdateStatus(bool isConnected, bool isConnecting, string? statusText = null)
    {
        if (_disposed || !_isAdded) return;

        string stateDesc = isConnected ? "Đã kết nối" : (isConnecting ? "Đang kết nối..." : "Chưa kết nối");
        string tip = $"Pr4daVPN - {stateDesc}";

        var nid = new NOTIFYICONDATA
        {
            cbSize = Marshal.SizeOf<NOTIFYICONDATA>(),
            hWnd = _hwnd,
            uID = 1001,
            uFlags = NIF_TIP,
            szTip = tip.Length > 127 ? tip[..127] : tip
        };

        Shell_NotifyIcon(NIM_MODIFY, ref nid);

        if (_statusItem != null)
        {
            _statusItem.Header = $"Trạng thái: {stateDesc}";
            if (isConnected)
            {
                _statusItem.Foreground = Application.Current.TryFindResource("AccentEmeraldBrush") as Brush ?? Brushes.LimeGreen;
            }
            else if (isConnecting)
            {
                _statusItem.Foreground = Application.Current.TryFindResource("AccentAmberBrush") as Brush ?? Brushes.Orange;
            }
            else
            {
                _statusItem.Foreground = Application.Current.TryFindResource("TextMutedBrush") as Brush ?? Brushes.Gray;
            }
        }

        if (_toggleItem != null)
        {
            _toggleItem.Header = isConnected ? "Ngắt kết nối VPN" : (isConnecting ? "Đang kết nối..." : "Kết nối VPN");
            _toggleItem.IsEnabled = !isConnecting;
        }
    }

    private void CreateContextMenu()
    {
        _contextMenu = new ContextMenu
        {
            PlacementTarget = _window,
            Style = Application.Current.TryFindResource("TrayContextMenuStyle") as Style
        };

        var itemStyle = Application.Current.TryFindResource("TrayMenuItemStyle") as Style;
        var sepStyle = Application.Current.TryFindResource("TrayMenuSeparatorStyle") as Style;

        // 1. Open App (Primary Action - Dynamic TextPrimaryBrush)
        var openItem = new MenuItem
        {
            Header = "Mở Pr4daVPN",
            FontWeight = FontWeights.SemiBold,
            Style = itemStyle
        };
        openItem.Click += (s, e) => _onOpen();
        _contextMenu.Items.Add(openItem);

        _contextMenu.Items.Add(new Separator { Style = sepStyle });

        // 2. Status item (Informative)
        _statusItem = new MenuItem
        {
            Header = "Trạng thái: Chưa kết nối",
            IsEnabled = false,
            Style = itemStyle
        };
        _contextMenu.Items.Add(_statusItem);

        // 3. Toggle tunnel
        _toggleItem = new MenuItem
        {
            Header = "Kết nối VPN",
            Style = itemStyle
        };
        _toggleItem.Click += (s, e) => _onToggleTunnel();
        _contextMenu.Items.Add(_toggleItem);

        _contextMenu.Items.Add(new Separator { Style = sepStyle });

        // 4. Exit
        var exitItem = new MenuItem
        {
            Header = "Thoát ứng dụng",
            Style = itemStyle
        };
        exitItem.Click += (s, e) => _onExit();
        _contextMenu.Items.Add(exitItem);
    }

    private void ShowContextMenu()
    {
        if (_contextMenu == null) return;

        GetCursorPos(out POINT pt);
        SetForegroundWindow(_hwnd);

        _contextMenu.PlacementTarget = _window;
        _contextMenu.Placement = PlacementMode.AbsolutePoint;
        _contextMenu.HorizontalOffset = pt.X;
        _contextMenu.VerticalOffset = pt.Y;
        _contextMenu.IsOpen = true;
    }

    private IntPtr WndProc(IntPtr hwnd, int msg, IntPtr wParam, IntPtr lParam, ref bool handled)
    {
        if (msg == WM_TRAYICON)
        {
            int eventId = lParam.ToInt32() & 0xFFFF;
            if (eventId == WM_LBUTTONUP || eventId == WM_LBUTTONDBLCLK || eventId == NIN_SELECT)
            {
                _onOpen();
                handled = true;
            }
            else if (eventId == WM_RBUTTONUP || eventId == WM_CONTEXTMENU)
            {
                ShowContextMenu();
                handled = true;
            }
        }

        return IntPtr.Zero;
    }

    public void Dispose()
    {
        if (_disposed) return;
        _disposed = true;

        if (_isAdded)
        {
            var nid = new NOTIFYICONDATA
            {
                cbSize = Marshal.SizeOf<NOTIFYICONDATA>(),
                hWnd = _hwnd,
                uID = 1001
            };
            Shell_NotifyIcon(NIM_DELETE, ref nid);
            _isAdded = false;
        }

        _hwndSource?.RemoveHook(WndProc);
        _hwndSource = null;

        if (_isCustomIcon && _hIcon != IntPtr.Zero)
        {
            DestroyIcon(_hIcon);
            _hIcon = IntPtr.Zero;
        }
    }
}
