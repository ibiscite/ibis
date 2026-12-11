using Microsoft.Win32;
using System.Runtime.InteropServices;

namespace IbisPicker;

// Explorer owns the icon and the native menu handles mouse and keyboard input.
internal sealed class NotificationArea : IDisposable
{
    internal enum Command : uint
    {
        Open = 1, ChooseLibrary, Settings, Quit, LocateLibrary, ScreenSearch, OpenLibrary, IbisWindow,
        /// <summary>The Help submenu's items count from here, in the order of <see cref="SettingsDeclaration.Help"/>.</summary>
        Help = 100,
    }

    private const uint Callback = 0x8001;
    private const uint Add = 0, Modify = 1, Delete = 2, SetFocus = 3, SetVersion = 4;
    private const uint ContextMenu = 0x007B, Select = 0x0400, KeySelect = 0x0401;
    private readonly nint window;
    private readonly Func<string?> openingLabel;
    private readonly Action<Command, nint> invoke;
    private readonly uint taskbarCreated = RegisterWindowMessage("TaskbarCreated");
    private nint icon;
    private uint iconDpi;
    private bool iconOnLight;
    internal bool WasRegistered { get; private set; }
    private bool version4;

    internal bool IsRegistered { get; private set; }
    internal string? FindLibraryLabel { get; set; }
    internal bool CanOpenLibrary { get; set; }

    internal NotificationArea(nint window, Func<string?> openingLabel, Action<Command, nint> invoke)
    {
        this.window = window;
        this.openingLabel = openingLabel;
        this.invoke = invoke;
        Register();
    }

    private void Register()
    {
        var taskbar = FindWindow("Shell_TrayWnd", null);
        uint dpi = taskbar == 0 ? GetDpiForSystem() : GetDpiForWindow(taskbar);
        // Explorer's theme is independent of the picker and the Windows app theme.
        bool light = Registry.GetValue(@"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
            "SystemUsesLightTheme", 0) is 1;
        if (dpi != 0 && (dpi != iconDpi || light != iconOnLight))
        {
            nint replacement = LoadImage(0, Path.Combine(AppContext.BaseDirectory, "Assets", light ? "TrayLight.ico" : "TrayDark.ico"),
                1, GetSystemMetricsForDpi(49, dpi), GetSystemMetricsForDpi(50, dpi),
                0x0010); // IMAGE_ICON, SM_CXSMICON, SM_CYSMICON, LR_LOADFROMFILE
            if (replacement != 0)
            {
                if (icon != 0)
                    DestroyIcon(icon);
                icon = replacement;
                iconDpi = dpi;
                iconOnLight = light;
            }
        }

        var data = Data();
        data.Flags = 0x01 | 0x02 | 0x04 | 0x80; // Message, icon, tip, standard tooltip.
        data.CallbackMessage = Callback;
        data.Icon = icon;
        data.Tip = "Ibis";
        IsRegistered = icon != 0 && (ShellNotifyIcon(Modify, ref data) || ShellNotifyIcon(Add, ref data));
        WasRegistered |= IsRegistered;
        data.Version = 4;
        version4 = IsRegistered && ShellNotifyIcon(SetVersion, ref data);
    }

    private IconData Data() => new()
    {
        Size = (uint)Marshal.SizeOf<IconData>(),
        Window = window,
        Id = 1,
    };

    internal bool HandleMessage(uint message, nuint key, nint data)
    {
        if (message == taskbarCreated)
        {
            Register();
            return true;
        }
        if (message is 0x02E0 or 0x007E or 0x001A or 0x031A) // DPI, display, settings or theme changed.
            Register();
        if (message != Callback)
            return false;

        switch ((uint)data & 0xffff)
        {
            case ContextMenu when version4:
                ShowMenu((short)(key & 0xffff), (short)(key >> 16));
                break;
            case 0x0205 when !version4: // WM_RBUTTONUP
                if (GetCursorPos(out var point))
                    ShowMenu(point.X, point.Y);
                break;
            case Select:
            case KeySelect:
            case 0x0405: // NIN_BALLOONUSERCLICK: a click on a receipt opens the picker, which shows it again.
            case 0x0202 when !version4: // WM_LBUTTONUP
                invoke(Command.Open, GetForegroundWindow());
                break;
        }
        return true;
    }

    private void ShowMenu(int x, int y)
    {
        nint menu = CreatePopupMenu();
        if (menu == 0)
            return;
        uint command;
        nint previous = GetForegroundWindow();
        try
        {
            if (FindLibraryLabel is { } find)
                AppendMenu(menu, 0, (nuint)Command.LocateLibrary, find.Replace("&", "&&"));
            string open = SettingsDeclaration.Text("open");
            AppendMenu(menu, 0, (nuint)Command.Open, openingLabel() is { } shortcut ? open + "\t" + shortcut : open);
            AppendMenu(menu, 0, (nuint)Command.ScreenSearch, SettingsDeclaration.Text("searchFromScreen"));
            AppendMenu(menu, 0, (nuint)Command.IbisWindow, SettingsDeclaration.Text("openIbisWindow"));
            AppendMenu(menu, 0x0800, 0, null); // MF_SEPARATOR
            // The library, as the Mac's menu gives it: open it where it lives, or choose another.
            if (CanOpenLibrary)
                AppendMenu(menu, 0, (nuint)Command.OpenLibrary, SettingsDeclaration.Text("openLibrary"));
            if (FindLibraryLabel is null)
                AppendMenu(menu, 0, (nuint)Command.ChooseLibrary, SettingsDeclaration.Text("choose"));
            AppendMenu(menu, 0, (nuint)Command.Settings, SettingsDeclaration.Text("settings"));
            AppendMenu(menu, 0x0800, 0, null);
            // Help, as the engine declares it for every system.
            nint help = CreatePopupMenu();
            for (int index = 0; index < SettingsDeclaration.Help.Length; index++)
            {
                HelpItem item = SettingsDeclaration.Help[index];
                if (item.GroupStart && index > 0)
                    AppendMenu(help, 0x0800, 0, null);
                AppendMenu(help, 0, (nuint)Command.Help + (nuint)index, SettingsDeclaration.Text(item.Label).Replace("&", "&&"));
            }
            AppendMenu(menu, 0x0010, (nuint)help, SettingsDeclaration.Text("app-tray-help")); // MF_POPUP
            AppendMenu(menu, 0x0800, 0, null);
            AppendMenu(menu, 0, (nuint)Command.Quit, SettingsDeclaration.Text("quit"));
            SetForegroundWindow(window);
            // Return the selected command and accept right-click selection.
            command = TrackPopupMenuEx(menu, 0x0102, x, y, window, 0);
            PostMessage(window, 0, 0, 0); // Let Explorer dismiss the menu on a click away.
            if (command == (uint)Command.ScreenSearch && previous != 0 && previous != window)
                SetForegroundWindow(previous);
            else if (command == 0 && GetForegroundWindow() == window)
            {
                var data = Data();
                if (previous == 0 || previous == window || !SetForegroundWindow(previous))
                    ShellNotifyIcon(SetFocus, ref data);
            }
        }
        finally
        {
            // Destroying the menu destroys the Help submenu attached to it.
            DestroyMenu(menu);
        }
        if (command != 0)
            invoke((Command)command, previous);
    }

    /// <summary>A quiet Windows notification from the icon, for news while the picker is hidden.</summary>
    internal void Notify(string message)
    {
        if (!IsRegistered)
            return;
        var data = Data();
        data.Flags = 0x10; // NIF_INFO
        data.Info = message.Length < 256 ? message : message[..255];
        data.InfoTitle = "Ibis";
        data.InfoFlags = 0x10; // NIIF_NOSOUND
        ShellNotifyIcon(Modify, ref data);
    }

    public void Dispose()
    {
        if (WasRegistered)
        {
            var data = Data();
            ShellNotifyIcon(Delete, ref data);
        }
        if (icon != 0)
            DestroyIcon(icon);
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct IconData
    {
        internal uint Size;
        internal nint Window;
        internal uint Id, Flags, CallbackMessage;
        internal nint Icon;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] internal string Tip;
        internal uint State, StateMask;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 256)] internal string Info;
        internal uint Version;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 64)] internal string InfoTitle;
        internal uint InfoFlags;
        internal Guid Guid;
        internal nint BalloonIcon;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Point
    {
        internal int X, Y;
    }

    [DllImport("shell32.dll", EntryPoint = "Shell_NotifyIconW")]
    private static extern bool ShellNotifyIcon(uint message, ref IconData data);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern uint RegisterWindowMessage(string message);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern nint LoadImage(nint instance, string path, uint type, int width, int height, uint flags);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern nint FindWindow(string className, string? windowName);

    [DllImport("user32.dll")]
    private static extern uint GetDpiForWindow(nint window);

    [DllImport("user32.dll")]
    private static extern uint GetDpiForSystem();

    [DllImport("user32.dll")]
    private static extern int GetSystemMetricsForDpi(int index, uint dpi);

    [DllImport("user32.dll")]
    private static extern nint GetForegroundWindow();

    [DllImport("user32.dll")]
    private static extern bool GetCursorPos(out Point point);

    [DllImport("user32.dll")]
    private static extern bool DestroyIcon(nint icon);

    [DllImport("user32.dll")]
    private static extern nint CreatePopupMenu();

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern bool AppendMenu(nint menu, uint flags, nuint id, string? label);

    [DllImport("user32.dll")]
    private static extern bool SetForegroundWindow(nint window);

    [DllImport("user32.dll")]
    private static extern uint TrackPopupMenuEx(nint menu, uint flags, int x, int y, nint window, nint parameters);

    [DllImport("user32.dll", EntryPoint = "PostMessageW")]
    private static extern bool PostMessage(nint window, uint message, nuint key, nint data);

    [DllImport("user32.dll")]
    private static extern bool DestroyMenu(nint menu);
}
