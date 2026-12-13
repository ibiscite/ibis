#if DEBUG
using System.Runtime.InteropServices;
using System.Text;

namespace IbisPicker;

internal sealed partial class NotificationArea
{
    // CI reads the same HMENU that Explorer would show, without registering a tray icon.
    internal static void CheckMenu()
    {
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
                using var tray = new NotificationArea(0, () => null, (_, _) => { }, register: false)
                {
                    RecentLabels = populated ? ["Invented citation"] : [],
                    CanOpenLibrary = populated,
                    PendingAdditions = populated ? "Invented addition" : null,
                    AiConnected = populated,
                };
                nint menu = CreatePopupMenu();
                if (menu == 0)
                    throw new InvalidOperationException("Could not create the tray menu.");
                try
                {
                    tray.PopulateMenu(menu, language);
                    Command[] expected = populated
                        ? [Command.Open, Command.ScreenSearch, Command.IbisWindow, Command.AddReference,
                           separator, Command.Recent, separator, Command.OpenLibrary, Command.ChooseLibrary,
                           separator, 0, Command.ReviewAiAdditions, separator, Command.PauseAi,
                           separator, Command.Settings, separator, Command.Help, separator, Command.Quit]
                        : [Command.Open, Command.ScreenSearch, Command.IbisWindow, Command.AddReference,
                           separator, Command.ChooseLibrary, separator, Command.Settings,
                           separator, Command.Help, separator, Command.Quit];
                    string context = $"Windows tray ({language}, populated={populated})";
                    int count = GetMenuItemCount(menu);
                    if (count != expected.Length)
                        throw new InvalidOperationException($"{context}: expected {expected.Length} items, found {count}.");
                    for (int position = 0; position < count; position++)
                    {
                        var actual = GetSubMenu(menu, position) != 0
                            ? Command.Help
                            : (GetMenuState(menu, (uint)position, 0x0400) & 0x0800) != 0
                                ? separator
                                : (Command)GetMenuItemID(menu, position);
                        if (actual != expected[position])
                            throw new InvalidOperationException($"{context}: expected {expected[position]} at {position}, found {actual}.");
                    }
                    int helpPosition = Array.IndexOf(expected, Command.Help);
                    AssertMenuLabel(menu, 0, open, context);
                    if (populated)
                        AssertMenuLabel(menu, Array.IndexOf(expected, Command.Recent), "Invented citation", context);
                    AssertMenuLabel(menu, helpPosition, help, context);
                    nint submenu = GetSubMenu(menu, helpPosition);
                    int reportCommand = Array.FindIndex(SettingsDeclaration.Help, item => item.Command == HelpCommand.ReportProblem);
                    if (reportCommand < 0)
                        throw new InvalidOperationException($"{context}: Report a Problem is missing from Help.");
                    for (int position = 0; position < GetMenuItemCount(submenu); position++)
                    {
                        if (GetMenuItemID(submenu, position) != (uint)Command.Help + (uint)reportCommand)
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
