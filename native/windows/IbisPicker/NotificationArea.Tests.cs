#if DEBUG
using System.Runtime.InteropServices;
using System.Text;

namespace IbisPicker;

internal sealed partial class NotificationArea
{
    // CI reads the same HMENU that Explorer would show, without registering a tray icon.
    internal static void CheckMenu()
    {
        if (Marshal.SizeOf<IconData>() != 976 || Marshal.OffsetOf<IconData>(nameof(IconData.Guid)).ToInt32() != 952)
            throw new InvalidOperationException("Unexpected x64 NOTIFYICONDATAW layout.");
        int opened = 0;
        using (var keyboard = new NotificationArea(0, () => null, (_, _) => opened++, register: false))
        {
            keyboard.version4 = true;
            keyboard.HandleMessage(Callback, 0, (nint)(KeySelect | 2 << 16));
            keyboard.HandleMessage(Callback, 0, (nint)(KeySelect | 1 << 16));
            if (opened != 1) throw new InvalidOperationException("Tray activation must match the registered icon.");
        }
        (Language Language, string Open, string Help, string Report)[] cases =
        [
            (Language.EnUS, "Open Ibis", "Help", "Report a Problem…"),
            (Language.Ar, "افتح Ibis", "المساعدة", "أبلغ عن مشكلة…"),
            (Language.ZhHans, "打开 Ibis", "帮助", "报告问题…"),
            (Language.Es, "Abrir Ibis", "Ayuda", "Informar de un problema…"),
            (Language.Ja, "Ibisを開く", "ヘルプ", "問題を報告…"),
        ];
        const Command separator = (Command)uint.MaxValue;
        foreach (var (language, open, help, report) in cases)
        {
            foreach (bool populated in new[] { false, true })
            {
                var id = new string('a', 64);
                var undo = new ProjectAppendUndo("Atlas", "Undo Atlas", id);
                var citation = new RecentCopy(new(false, id), "Invented citation");
                var entry = new RecentCopy(new(true, id), "Invented bibliography");
                var preview = new RecentPreview(WinPreviewTarget.Argument("atlas"), "Invented PDF", "atlas.bib");
                using var tray = new NotificationArea(0, () => null, (_, _) => { }, register: false)
                {
                    Previews = populated ? [preview] : [],
                    Recent = populated ? [citation, entry] : [],
                    Library = populated
                        ? new TrayLibrary(Actions: [new(TrayLibraryCommand.Open, "Open"), new(TrayLibraryCommand.Reload, "Reload"),
                            new(TrayLibraryCommand.Choose, "Switch")], File: "atlas.bib", Summary: "Atlas")
                        : new TrayLibrary(Actions: [new(TrayLibraryCommand.Choose, "Choose")], File: null, Summary: "No library"),
                    Paste = new TrayPaste(Enabled: populated, Label: populated ? "Pause" : "Resume", Allow: null),
                    ProjectAppend = populated ? undo : null,
                    PendingAdditions = populated ? "Invented addition" : null,
                    AiConnected = populated,
                };
                nint menu = CreatePopupMenu();
                if (menu == 0)
                    throw new InvalidOperationException("Could not create the tray menu.");
                try
                {
                    var choices = tray.PopulateMenu(menu, language);
                    // A delivery while the native menu tracks cannot retarget an earlier choice.
                    tray.ProjectAppend = undo with { Token = new string('b', 64) };
                    tray.Recent = [];
                    tray.Previews = [];
                    if (populated && (choices.Values.Single(item => item.Command == Command.UndoProjectAppend).Append != undo ||
                        choices.Values.Single(item => item.Command == Command.Preview).Preview != preview ||
                        !choices.Values.Where(item => item.Command == Command.Recent).Select(item => item.Copy)
                            .SequenceEqual(new[] { citation.Action, entry.Action })))
                        throw new InvalidOperationException("A tray action lost the identity shown on its menu.");
                    Command[] expected = populated
                        ? [Command.Open, Command.ScreenSearch, Command.IbisWindow, Command.Preview, Command.AddReference,
                           separator, 0, Command.Recent, Command.Recent, separator, 0, Command.OpenLibrary, Command.ReloadLibrary, Command.ChooseLibrary,
                           separator, 0, Command.ReviewAiAdditions, Command.UndoProjectAppend, separator, Command.PausePaste, Command.PauseAi,
                           separator, Command.Settings, separator, Command.Help, separator, Command.Quit]
                        : [Command.Open, Command.ScreenSearch, Command.IbisWindow, Command.ChoosePreviewFile, Command.AddReference,
                           separator, 0, Command.ChooseLibrary, separator, Command.ResumePaste, separator, Command.Settings,
                           separator, Command.Help, separator, Command.Quit];
                    string context = $"Windows tray ({language}, populated={populated})";
                    int count = GetMenuItemCount(menu);
                    if (count != expected.Length)
                        throw new InvalidOperationException($"{context}: expected {expected.Length} items, found {count}.");
                    for (int position = 0; position < count; position++)
                    {
                        nint child = GetSubMenu(menu, position);
                        var actual = child != 0
                            ? (choices.GetValueOrDefault(GetMenuItemID(child, 0))?.Command == Command.ChoosePreviewFile
                                ? Command.Preview : Command.Help)
                            : (GetMenuState(menu, (uint)position, 0x0400) & 0x0800) != 0
                                ? separator
                                : choices.GetValueOrDefault(GetMenuItemID(menu, position))?.Command ?? 0;
                        if (actual != expected[position])
                            throw new InvalidOperationException($"{context}: expected {expected[position]} at {position}, found {actual}.");
                    }
                    int helpPosition = Array.IndexOf(expected, Command.Help);
                    AssertMenuLabel(menu, 0, open, context);
                    if (populated)
                        AssertMenuLabel(menu, Array.IndexOf(expected, Command.Recent), "Invented citation", context);
                    AssertMenuLabel(menu, helpPosition, help, context);
                    nint submenu = GetSubMenu(menu, helpPosition);
                    int reportCommand = Array.FindIndex(SettingsDeclaration.Help, item => item.Command is HelpCommand.Feedback { Form: FeedbackKind.Problem });
                    if (reportCommand < 0)
                        throw new InvalidOperationException($"{context}: Report a Problem is missing from Help.");
                    for (int position = 0; position < GetMenuItemCount(submenu); position++)
                    {
                        if (choices.GetValueOrDefault(GetMenuItemID(submenu, position))?.Help?.Command is not HelpCommand.Feedback { Form: FeedbackKind.Problem })
                            continue;
                        AssertMenuLabel(submenu, position, report, context);
                        if (position == 0 || (GetMenuState(submenu, (uint)(position - 1), 0x0400) & 0x0800) == 0)
                            throw new InvalidOperationException($"{context}: the feedback group in Help needs a separator.");
                        reportCommand = -1;
                        break;
                    }
                    if (reportCommand != -1)
                        throw new InvalidOperationException($"{context}: Help is missing the Report a Problem menu item.");
                }
                finally
                {
                    DestroyMenu(menu);
                }
            }
        }
    }

    private static void AssertMenuLabel(nint menu, int position, string expected, string context)
    {
        var text = new StringBuilder(256);
        GetMenuString(menu, (uint)position, text, text.Capacity, 0x0400); // MF_BYPOSITION
        if (text.ToString() != expected)
            throw new InvalidOperationException($"{context}: expected “{expected}” at {position}, found “{text}”.");
    }

    [DllImport("user32.dll")]
    private static extern int GetMenuItemCount(nint menu);

    [DllImport("user32.dll")]
    private static extern uint GetMenuItemID(nint menu, int position);

    [DllImport("user32.dll")]
    private static extern uint GetMenuState(nint menu, uint item, uint flags);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetMenuString(nint menu, uint item, StringBuilder label, int length, uint flags);

    [DllImport("user32.dll")]
    private static extern nint GetSubMenu(nint menu, int position);
}
#endif
