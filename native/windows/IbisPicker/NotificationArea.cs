using Microsoft.Win32;
using System.Runtime.InteropServices;

namespace IbisPicker;

// Explorer owns the icon and the native menu handles mouse and keyboard input.
internal sealed partial class NotificationArea : IDisposable
{
    internal enum Command : uint
    {
        Open = 1, ChooseLibrary, Settings, Quit, LocateLibrary, ScreenSearch, OpenLibrary, ReloadLibrary,
        AllowFileAccess, IbisWindow, AddReference, ReviewAiAdditions, UndoProjectAppend,
        PausePaste, ResumePaste, PauseAi, ResumeAi, Help, Recent, ChoosePreviewFile, Preview,
    }

    internal sealed record RecentPreview(WinPreviewTarget Target, string Title, string? LibraryFile);
    internal sealed record Selection(Command Command, ProjectAppendUndo? Append = null,
        RecentAction? Copy = null, TrayLibrary? Library = null, HelpItem? Help = null, RecentPreview? Preview = null);

    private const uint Callback = 0x8001;
    private const uint Add = 0, Modify = 1, Delete = 2, SetFocus = 3, SetVersion = 4;
    private const uint ContextMenu = 0x007B, Select = 0x0400, KeySelect = 0x0401;
    private readonly nint window;
    private readonly Func<string?> openingLabel;
    private readonly Action<Selection, nint> invoke;
    private readonly uint taskbarCreated = RegisterWindowMessage("TaskbarCreated");
    private nint icon;
    private uint iconDpi;
    private bool iconOnLight;
    internal bool WasRegistered { get; private set; }
    private bool version4;

    internal bool IsRegistered { get; private set; }

    /// <summary>The engine's words for the newer version that waits, such as "Update to Ibis 0.5.0…".</summary>
    internal string? UpdateLabel { get; set; }
    internal TrayLibrary? Library { get; set; }
    internal TrayPaste? Paste { get; set; }
    internal bool AiPaused { get; set; }
    internal bool AiConnected { get; set; }
    internal SystemActionResultAiStatus? AiStatus { get; set; }
    internal string? PendingAdditions { get; set; }
    internal ProjectAppendUndo? ProjectAppend { get; set; }
    internal RecentCopy[] Recent { get; set; } = [];
    internal RecentPreview[] Previews { get; set; } = [];

    internal NotificationArea(nint window, Func<string?> openingLabel, Action<Selection, nint> invoke) : this(window, openingLabel, invoke, register: true) { }

    private NotificationArea(nint window, Func<string?> openingLabel, Action<Selection, nint> invoke, bool register)
    {
        this.window = window;
        this.openingLabel = openingLabel;
        this.invoke = invoke;
        if (register)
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
        if (taskbarCreated != 0 && message == taskbarCreated)
        {
            Register();
            return true;
        }
        if (message is 0x02E0 or 0x007E or 0x001A or 0x031A) // DPI, display, settings or theme changed.
            Register();
        if (message != Callback || (version4 ? ((uint)data >> 16) != 1 : key != 1))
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
                invoke(new(Command.Open), GetForegroundWindow());
                break;
        }
        return true;
    }

    /// <summary>Whether a declared place has anything to show now, so its group gets a separator.</summary>
    private bool Shows(StatusCommand command) => command switch
    {
        StatusCommand.RecentCitations => Recent.Length > 0,
        StatusCommand.Update => UpdateLabel is not null,
        StatusCommand.ReviewAiAdditions => PendingAdditions is not null,
        StatusCommand.UndoProjectAppend => ProjectAppend is not null,
        StatusCommand.PasteAccess => Paste is not null,
        StatusCommand.AiAccess => AiPaused || AiConnected || AiStatus?.LastRequestMs is not null || AiStatus?.PdfIndex is not null,
        StatusCommand.Library => Library is not null,
        StatusCommand.OpenPreview or StatusCommand.AddReference => true,
        StatusCommand.Open or StatusCommand.SearchFromScreen or StatusCommand.IbisWindow
            or StatusCommand.Settings or StatusCommand.Help or StatusCommand.Quit => true,
    };

    // Win32 sends a numeric id. Resolve it only against the immutable choices of this popup.
    private Dictionary<uint, Selection> PopulateMenu(nint menu, Language language)
    {
        Dictionary<uint, Selection> choices = [];
        uint Bind(Selection selection)
        {
            uint id = (uint)choices.Count + 1;
            choices.Add(id, selection);
            return id;
        }
        string Text(string id) => SettingsDeclaration.Text(id, language);
        // The menu as the engine declares it for every system: each place in its order, with a
        // separator before each group that shows anything.
        bool any = false, separated = false;
        void Item(Command id, string label, RecentAction? copy = null, TrayLibrary? library = null)
        {
            var selection = new Selection(id, id == Command.UndoProjectAppend ? ProjectAppend : null, copy, library);
            AppendMenu(menu, 0, Bind(selection), label.Replace("&", "&&"));
            any = true;
            separated = false;
        }
        void Summary(string label)
        {
            AppendMenu(menu, 0x0001, 0, label.Replace("&", "&&")); // MF_GRAYED
            any = true;
            separated = false;
        }
        // Transfer ownership before filling the menu. DestroyMenu on the
        // parent then covers exceptions as well as the normal exit path.
        nint Submenu(string label)
        {
            nint child = CreatePopupMenu();
            if (child == 0) return 0;
            if (AppendMenu(menu, 0x0010, (nuint)child, label)) return child;
            DestroyMenu(child);
            return 0;
        }
        bool groupStart = false;
        foreach (StatusItem item in SettingsDeclaration.StatusMenu)
        {
            groupStart |= item.GroupStart;
            if (!Shows(item.Command))
                continue;
            if (groupStart && any && !separated)
            {
                AppendMenu(menu, 0x0800, 0, null); // MF_SEPARATOR
                separated = true;
            }
            groupStart = false;
            switch (item.Command)
            {
                case StatusCommand.Open:
                    string open = Text("open");
                    Item(Command.Open, openingLabel() is { } shortcut ? open + "\t" + shortcut : open);
                    break;
                case StatusCommand.SearchFromScreen:
                    Item(Command.ScreenSearch, Text("searchFromScreen"));
                    break;
                case StatusCommand.IbisWindow:
                    Item(Command.IbisWindow, Text("openIbisWindow"));
                    break;
                case StatusCommand.OpenPreview:
                    if (Previews.Length == 0)
                    {
                        Item(Command.ChoosePreviewFile, Text("preview-open"));
                        break;
                    }
                    nint previews = Submenu(Text("preview-recent"));
                    if (previews == 0) break;
                    AppendMenu(previews, 0, Bind(new(Command.ChoosePreviewFile)), Text("preview-choose-file"));
                    foreach (var preview in Previews)
                    {
                        string title = preview.Title.Length > 48 ? preview.Title[..48] + "…" : preview.Title;
                        AppendMenu(previews, 0, Bind(new(Command.Preview, Preview: preview)), title.Replace("&", "&&"));
                    }
                    any = true;
                    separated = false;
                    break;
                case StatusCommand.RecentCitations:
                    Summary(Text("recentPickerCitations"));
                    foreach (var copy in Recent)
                        Item(Command.Recent, copy.Label, copy.Action);
                    break;
                case StatusCommand.Library:
                    var library = Library!;
                    Summary(library.Summary);
                    foreach (var action in library.Actions)
                        Item(action.Command switch
                        {
                            TrayLibraryCommand.Open => Command.OpenLibrary,
                            TrayLibraryCommand.Reload => Command.ReloadLibrary,
                            TrayLibraryCommand.Choose => Command.ChooseLibrary,
                            TrayLibraryCommand.Locate => Command.LocateLibrary,
                            TrayLibraryCommand.AllowFileAccess => Command.AllowFileAccess,
                        }, action.Label, library: library);
                    break;
                case StatusCommand.Settings:
                    Item(Command.Settings, Text("settings"));
                    break;
                case StatusCommand.Update:
                    // Only while a newer version waits; Settings has Install.
                    if (UpdateLabel is { } update)
                        Item(Command.Settings, update);
                    break;
                case StatusCommand.Help:
                    nint help = Submenu(Text("app-tray-help"));
                    if (help == 0) break;
                    for (int index = 0; index < SettingsDeclaration.Help.Length; index++)
                    {
                        HelpItem entry = SettingsDeclaration.Help[index];
                        if (entry.GroupStart && index > 0)
                            AppendMenu(help, 0x0800, 0, null);
                        AppendMenu(help, 0, Bind(new(Command.Help, Help: entry)), Text(entry.Label).Replace("&", "&&"));
                    }
                    any = true;
                    separated = false;
                    break;
                case StatusCommand.Quit:
                    Item(Command.Quit, Text("quit"));
                    break;
                case StatusCommand.AddReference:
                    Item(Command.AddReference, Text("addReferenceMenu"));
                    break;
                case StatusCommand.ReviewAiAdditions:
                    Summary(PendingAdditions!);
                    Item(Command.ReviewAiAdditions, Text("reviewAdditions"));
                    break;
                case StatusCommand.UndoProjectAppend:
                    Item(Command.UndoProjectAppend, ProjectAppend!.Title);
                    break;
                case StatusCommand.PasteAccess:
                    // Windows has no separate OS consent prompt.
                    Item(Paste!.Enabled ? Command.PausePaste : Command.ResumePaste, Paste.Label);
                    break;
                case StatusCommand.AiAccess:
                    if (AiPaused)
                        Item(Command.ResumeAi, Text("settings-resume-ai"));
                    else if (AiConnected)
                        Item(Command.PauseAi, Text("settings-pause-ai"));
                    if (!AiPaused && AiStatus?.LastRequestMs is { } ms)
                    {
                        var time = DateTimeOffset.FromUnixTimeMilliseconds((long)ms).ToLocalTime();
                        Summary(Text("lastAiRequest").Replace("{IBIS_VALUE}", time.ToString("g", NativeLanguage.Culture(language))));
                    }
                    if (AiStatus?.PdfIndex is { } progress)
                        foreach (string line in progress.Split('\n', StringSplitOptions.RemoveEmptyEntries))
                            Summary(line);
                    break;
            }
        }
        return choices;
    }

    private void ShowMenu(int x, int y)
    {
        nint menu = CreatePopupMenu();
        if (menu == 0)
            return;
        Selection? selected;
        nint previous = GetForegroundWindow();
        try
        {
            var choices = PopulateMenu(menu, SettingsDeclaration.Language);
            SetForegroundWindow(window);
            // Return the selected command and accept right-click selection.
            selected = choices.GetValueOrDefault(TrackPopupMenuEx(menu, 0x0102, x, y, window, 0));
            PostMessage(window, 0, 0, 0); // Let Explorer dismiss the menu on a click away.
            if (selected?.Command == Command.ScreenSearch && previous != 0 && previous != window)
                SetForegroundWindow(previous);
            else if (selected is null && GetForegroundWindow() == window)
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
        if (selected is not null)
            invoke(selected, previous);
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
        WasRegistered = IsRegistered = false;
        if (icon != 0)
        {
            DestroyIcon(icon);
            icon = 0;
        }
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
