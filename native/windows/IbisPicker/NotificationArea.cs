using Microsoft.Win32;
using System.Runtime.InteropServices;
using Windows.Win32.Foundation;
using Windows.Win32.UI.Shell;
using Windows.Win32.UI.WindowsAndMessaging;
using static Windows.Win32.PInvoke;
using static Windows.Win32.UI.WindowsAndMessaging.MENU_ITEM_FLAGS;
using static Windows.Win32.UI.Shell.NOTIFY_ICON_DATA_FLAGS;
using static Windows.Win32.UI.Shell.NOTIFY_ICON_MESSAGE;
using static Windows.Win32.UI.WindowsAndMessaging.SYSTEM_METRICS_INDEX;
using static Windows.Win32.UI.WindowsAndMessaging.TRACK_POPUP_MENU_FLAGS;

namespace IbisPicker;

// Explorer owns the icon and the native menu handles mouse and keyboard input.
internal sealed partial class NotificationArea : IDisposable
{
    internal enum Command : uint
    {
        Open = 1, ChooseLibrary, Settings, Quit, LocateLibrary, ScreenSearch, OpenLibrary, ReloadLibrary,
        AllowFileAccess, IbisWindow, AddReference, ReviewAiAdditions, UndoProjectAppend, DecideProject,
        PausePaste, ResumePaste, PauseAi, ResumeAi, Help, Recent, ChoosePreviewFile, Preview, OpenQuote,
    }

    internal sealed record RecentPreview(WinPreviewTarget Target, string Title, string? LibraryFile);
    internal sealed record Selection(Command Command, UndoOffer? Append = null,
        RecentAction? Copy = null, TrayLibrary? Library = null, HelpItem? Help = null, RecentPreview? Preview = null,
        ProjectDecideRequest? Decide = null, DesktopQuotes.Choice? Quote = null);

    private const uint Callback = 0x8001;
    private const uint ContextMenu = 0x007B, Select = 0x0400, KeySelect = 0x0401;
    private readonly HWND window;
    private readonly Func<string?> openingLabel;
    private readonly Action<Selection, nint> invoke;
    private readonly uint taskbarCreated = RegisterWindowMessage("TaskbarCreated");
    private HICON icon;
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
    internal SystemActionResultAiStatus? AiStatus { get; set; }
    internal string? PendingAdditions { get; set; }
    internal UndoOffer? ProjectAppend { get; set; }
    /// <summary>Cited references that are not in their project's bibliography.</summary>
    internal ProjectOpenReference[] ProjectReferences { get; set; } = [];
    internal RecentCopy[] Recent { get; set; } = [];
    internal RecentPreview[] Previews { get; set; } = [];
    internal DesktopQuotes? Quotes { get; set; }

    internal NotificationArea(nint window, Func<string?> openingLabel, Action<Selection, nint> invoke) : this(window, openingLabel, invoke, register: true) { }

    private NotificationArea(nint window, Func<string?> openingLabel, Action<Selection, nint> invoke, bool register)
    {
        this.window = (HWND)window;
        this.openingLabel = openingLabel;
        this.invoke = invoke;
        if (register)
            Register();
    }

    private void Register()
    {
        var taskbar = FindWindow("Shell_TrayWnd", null);
        uint dpi = taskbar.IsNull ? GetDpiForSystem() : GetDpiForWindow(taskbar);
        // Explorer's theme is independent of the picker and the Windows app theme.
        bool light = Registry.GetValue(@"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
            "SystemUsesLightTheme", 0) is 1;
        if (dpi != 0 && (dpi != iconDpi || light != iconOnLight))
        {
            var replacement = LoadImage(default, Path.Combine(AppContext.BaseDirectory, "Assets", light ? "TrayLight.ico" : "TrayDark.ico"),
                GDI_IMAGE_TYPE.IMAGE_ICON, GetSystemMetricsForDpi(SM_CXSMICON, dpi), GetSystemMetricsForDpi(SM_CYSMICON, dpi),
                IMAGE_FLAGS.LR_LOADFROMFILE);
            if (!replacement.IsNull)
            {
                if (!icon.IsNull)
                    DestroyIcon(icon);
                icon = (HICON)(nint)replacement;
                iconDpi = dpi;
                iconOnLight = light;
            }
        }

        var data = Data();
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        data.uCallbackMessage = Callback;
        data.hIcon = icon;
        data.szTip = "Ibis";
        IsRegistered = !icon.IsNull && (Shell_NotifyIcon(NIM_MODIFY, data) || Shell_NotifyIcon(NIM_ADD, data));
        WasRegistered |= IsRegistered;
        data.uVersion = 4;
        version4 = IsRegistered && Shell_NotifyIcon(NIM_SETVERSION, data);
    }

    private NOTIFYICONDATAW Data() => new()
    {
        cbSize = (uint)Marshal.SizeOf<NOTIFYICONDATAW>(),
        hWnd = window,
        uID = 1,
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
        StatusCommand.OpenProjectReferences => ProjectReferences.Length > 0,
        StatusCommand.PasteAccess => Paste is not null,
        StatusCommand.AiAccess => AiStatus is { CanPause: true } or { LastRequestMs: not null } or { PdfIndex: not null },
        StatusCommand.Library => Library is not null,
        StatusCommand.OpenPreview or StatusCommand.AddReference => true,
        StatusCommand.Open or StatusCommand.SearchFromScreen or StatusCommand.IbisWindow
            or StatusCommand.Settings or StatusCommand.Help or StatusCommand.Quit => true,
    };

    // Win32 sends a numeric id. Resolve it only against the immutable choices of this popup.
    private Dictionary<uint, Selection> PopulateMenu(HMENU menu, Language language)
    {
        Dictionary<uint, Selection> choices = [];
        uint Bind(Selection selection)
        {
            uint id = (uint)choices.Count + 1;
            choices.Add(id, selection);
            return id;
        }
        string Text(string id) => SettingsDeclaration.Text(id, language);
        // A menu draws the marks that keep a name's direction as boxes, and takes a single & for a key.
        static string Label(string text) => text.Replace("\u2068", "").Replace("\u2069", "").Replace("&", "&&");
        // The menu as the engine declares it for every system: each place in its order, with a
        // separator before each group that shows anything.
        bool any = false, separated = false;
        void Item(Command id, string label, RecentAction? copy = null, TrayLibrary? library = null,
            DesktopQuotes.Choice? quote = null)
        {
            var selection = new Selection(id, id == Command.UndoProjectAppend ? ProjectAppend : null, copy, library, Quote: quote);
            AppendMenu(menu, 0, Bind(selection), Label(label));
            any = true;
            separated = false;
        }
        void Summary(string label)
        {
            AppendMenu(menu, MF_GRAYED, 0, Label(label));
            any = true;
            separated = false;
        }
        // Transfer ownership before filling the menu. DestroyMenu on the
        // parent then covers exceptions as well as the normal exit path.
        HMENU Submenu(string label)
        {
            HMENU child = CreatePopupMenu();
            if (child.IsNull) return default;
            if (AppendMenu(menu, MF_POPUP, (nuint)(nint)child, label)) return child;
            DestroyMenu(child);
            return default;
        }
        bool groupStart = false;
        foreach (StatusItem item in SettingsDeclaration.StatusMenu)
        {
            groupStart |= item.GroupStart;
            if (!Shows(item.Command))
                continue;
            if (groupStart && any && !separated)
            {
                AppendMenu(menu, MF_SEPARATOR, 0, default(PCWSTR));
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
                    if (Quotes?.Current is { } quote)
                        Item(Command.OpenQuote, quote.Label, quote: quote);
                    if (Previews.Length == 0)
                    {
                        Item(Command.ChoosePreviewFile, Text("preview-open"));
                        break;
                    }
                    HMENU previews = Submenu(Text("preview-recent"));
                    if (previews.IsNull) break;
                    AppendMenu(previews, 0, Bind(new(Command.ChoosePreviewFile)), Text("preview-choose-file"));
                    foreach (var preview in Previews)
                    {
                        string title = preview.Title.Length > 48 ? preview.Title[..48] + "…" : preview.Title;
                        AppendMenu(previews, 0, Bind(new(Command.Preview, Preview: preview)), Label(title));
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
                    HMENU help = Submenu(Text("app-tray-help"));
                    if (help.IsNull) break;
                    for (int index = 0; index < SettingsDeclaration.Help.Length; index++)
                    {
                        HelpItem entry = SettingsDeclaration.Help[index];
                        if (entry.GroupStart && index > 0)
                            AppendMenu(help, MF_SEPARATOR, 0, default(PCWSTR));
                        AppendMenu(help, 0, Bind(new(Command.Help, Help: entry)), Label(Text(entry.Label)));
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
                    Item(Command.UndoProjectAppend, ProjectAppend!.Label);
                    break;
                case StatusCommand.OpenProjectReferences:
                    foreach (var reference in ProjectReferences)
                    {
                        HMENU decisions = Submenu(Label(reference.Title));
                        if (decisions.IsNull) break;
                        AppendMenu(decisions, MF_GRAYED, 0, Label(reference.Text));
                        foreach (var choice in reference.Actions)
                            AppendMenu(decisions, 0, Bind(new(Command.DecideProject, Decide: new(choice.Decision, reference.Id))), Label(choice.Label));
                        any = true;
                        separated = false;
                    }
                    break;
                case StatusCommand.PasteAccess:
                    // Windows has no separate OS consent prompt.
                    Item(Paste!.Enabled ? Command.PausePaste : Command.ResumePaste, Paste.Label);
                    break;
                case StatusCommand.AiAccess:
                    if (AiStatus is { CanPause: true })
                        Item(AiPaused ? Command.ResumeAi : Command.PauseAi, Text(AiPaused ? "settings-resume-ai" : "settings-pause-ai"));
                    if (AiStatus?.LastRequestMs is { } ms)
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
        HMENU menu = CreatePopupMenu();
        if (menu.IsNull)
            return;
        Selection? selected;
        HWND previous = GetForegroundWindow();
        try
        {
            var choices = PopulateMenu(menu, SettingsDeclaration.Language);
            SetForegroundWindow(window);
            // Return the selected command and accept right-click selection.
            var command = TrackPopupMenuEx(menu, (uint)(TPM_RETURNCMD | TPM_RIGHTBUTTON), x, y, window, (TPMPARAMS?)null);
            selected = choices.GetValueOrDefault((uint)command.Value);
            PostMessage(window, 0, default, default); // Let Explorer dismiss the menu on a click away.
            if (selected?.Command == Command.ScreenSearch && !previous.IsNull && previous != window)
                SetForegroundWindow(previous);
            else if (selected is null && GetForegroundWindow() == window)
            {
                var data = Data();
                if (previous.IsNull || previous == window || !SetForegroundWindow(previous))
                    Shell_NotifyIcon(NIM_SETFOCUS, data);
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
    internal bool Notify(string message)
    {
        if (!IsRegistered)
            return false;
        var data = Data();
        data.uFlags = NIF_INFO;
        data.szInfo = message.Length < 256 ? message : message[..255];
        data.szInfoTitle = "Ibis";
        data.dwInfoFlags = NOTIFY_ICON_INFOTIP_FLAGS.NIIF_NOSOUND;
        return Shell_NotifyIcon(NIM_MODIFY, data);
    }

    public void Dispose()
    {
        if (WasRegistered)
        {
            var data = Data();
            Shell_NotifyIcon(NIM_DELETE, data);
        }
        WasRegistered = IsRegistered = false;
        if (!icon.IsNull)
        {
            DestroyIcon(icon);
            icon = default;
        }
    }
}
