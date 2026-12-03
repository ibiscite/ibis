using System.Runtime.InteropServices;

namespace IbisPicker;

// Explorer owns the icon and the native menu handles mouse and keyboard input.
internal sealed class NotificationArea : IDisposable
{
    internal enum Command : uint { Open = 1, ChooseLibrary, Settings, Quit }

    private const uint Callback = 0x8001;
    private const uint Add = 0, Delete = 2, SetVersion = 4;
    private const uint ContextMenu = 0x007B, Select = 0x0400, KeySelect = 0x0401;
    private readonly nint window;
    private readonly bool shortcutRegistered;
    private readonly Action<Command> invoke;
    private readonly uint taskbarCreated = RegisterWindowMessage("TaskbarCreated");
    private readonly nint icon;
    private bool version4;

    internal bool IsRegistered { get; private set; }

    internal NotificationArea(nint window, bool shortcutRegistered, Action<Command> invoke)
    {
        this.window = window;
        this.shortcutRegistered = shortcutRegistered;
        this.invoke = invoke;
        icon = LoadImage(0, Path.Combine(AppContext.BaseDirectory, "Assets", "Tray.ico"),
            1, 0, 0, 0x0050); // IMAGE_ICON, LR_LOADFROMFILE | LR_DEFAULTSIZE
        Register();
    }

    private void Register()
    {
        var data = Data();
        data.Flags = 0x01 | 0x02 | 0x04 | 0x80; // Message, icon, tip, standard tooltip.
        data.CallbackMessage = Callback;
        data.Icon = icon;
        data.Tip = "Ibis";
        IsRegistered = icon != 0 && ShellNotifyIcon(Add, ref data);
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
            case 0x0202 when !version4: // WM_LBUTTONUP
                invoke(Command.Open);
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
        try
        {
            string open = SettingsDeclaration.Text("open");
            AppendMenu(menu, 0, (nuint)Command.Open, shortcutRegistered ? open + "\tCtrl+Shift+Y" : open);
            AppendMenu(menu, 0, (nuint)Command.ChooseLibrary, SettingsDeclaration.Text("choose"));
            AppendMenu(menu, 0, (nuint)Command.Settings, SettingsDeclaration.Text("settings"));
            AppendMenu(menu, 0x0800, 0, null); // MF_SEPARATOR
            AppendMenu(menu, 0, (nuint)Command.Quit, SettingsDeclaration.Text("quit"));
            SetForegroundWindow(window);
            // Return the selected command and accept right-click selection.
            command = TrackPopupMenuEx(menu, 0x0102, x, y, window, 0);
            PostMessage(window, 0, 0, 0); // Let Explorer dismiss the menu on a click away.
        }
        finally
        {
            DestroyMenu(menu);
        }
        if (command != 0)
            invoke((Command)command);
    }

    public void Dispose()
    {
        if (IsRegistered)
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
