#if DEBUG
using Microsoft.UI.Windowing;

namespace IbisPicker;

public sealed partial class PickerWindow
{
    internal static void CheckCommandHandlers()
    {
        var display = new MonitorInfo
        {
            Bounds = new MonitorRect { Left = -1920, Top = 100 },
            Work = new MonitorRect { Left = -1920, Top = 140, Right = 0, Bottom = 1140 },
        };
        if (RestorePosition(display, [100, 600], 1.5, 900, 84) is not { X: -1770, Y: 1000 } ||
            RestorePosition(display, [100, 20], 1.5, 900, 84) is not null ||
            RestorePosition(display, [700, 100], 1.5, 900, 84) is not null ||
            RestorePosition(display, [100, 650], 1.5, 900, 84) is not null)
            throw new InvalidOperationException("Keep the display-relative corner only if the search row fits.");
        double needed = PeekWidth + PeekGap;
        if (ChoosePeekSide(needed, needed, PeekWidth) != PeekSide.Right ||
            ChoosePeekSide(needed, needed - 1, PeekWidth) != PeekSide.Left ||
            ChoosePeekSide(needed - 1, needed - 1, PeekWidth) != PeekSide.Inline)
            throw new InvalidOperationException("Peek needs the full paper width and gap beside the picker.");

        var picker = new PickerWindow(connectServices: false);
        try
        {
            picker.ShowScreen(null);
            if (picker.LibraryTool.Visibility != Microsoft.UI.Xaml.Visibility.Visible ||
                picker.ScreenSearchTool.Visibility != Microsoft.UI.Xaml.Visibility.Visible ||
                picker.LibraryTool.IsHitTestVisible || picker.ScreenSearchTool.IsHitTestVisible ||
                picker.DeliveryKey.Opacity != 0 || picker.ActionsKey.Text != PickerKeys.Shown(DefaultCommandsKey))
                throw new InvalidOperationException("Reserve the tools and show only the commands key before the first reply.");
            picker.Search.IsEnabled = true;
            picker.SetSearchText("Invented lanterns", select: true);
            if (picker.Search.SelectionLength != picker.Search.Text.Length)
                throw new InvalidOperationException("A restored search must be replaceable.");
            picker.SetSearchText("");
            long undo = picker.BeginInput();
            picker.Search.Text = "vale";
            picker.QueryChanged(picker.Search, null);
            if (picker.SearchAfterUndo(undo, "vale") != "vale" || picker.SearchAfterUndo(picker.inputRevision, "vale") != "")
                throw new InvalidOperationException("Only words typed after Undo follow the library switch.");
            picker.Search.Select(4, 0);
            picker.SetSearchText("vale", select: true);
            if (picker.Search.SelectionLength != 0 || picker.Search.SelectionStart != 4)
                throw new InvalidOperationException("Opening selected text typed into the picker.");
            var scopes = System.Text.Json.JsonSerializer.Deserialize<PickerScopeSuggestion[]>(
                """[{"label":"東京","query":"in:東京 "}]""");
            picker.ShowScopes(scopes, 17);
            if (picker.Scopes.Children[0] is not Microsoft.UI.Xaml.Controls.Button { Tag: PickerIntentCompleteScope { Index: 0, Shown: 17 } } choice ||
                Microsoft.UI.Xaml.Automation.AutomationProperties.GetName(choice) != "東京" ||
                picker.ScopeKey("Return", picker.Search, false) || picker.ScopeKey("Down", picker.Search, false) ||
                !picker.ScopeKey("Tab", picker.Search, false) || !picker.ScopeKey("Return", choice, true))
                throw new InvalidOperationException("Tab and Return belong to the shown scope.");
            picker.composing = true;
            if (picker.ScopeKey("Tab", picker.Search, false))
                throw new InvalidOperationException("The input method keeps Tab.");
            picker.composing = false;
            picker.ShowScopes(null, 18);
            if (picker.ScopeKey("Tab", picker.Search, false))
                throw new InvalidOperationException("The closed scope list kept Tab.");
            // This window has no engine action list. Exercise the native Escape path.
            picker.ClearSearch();
            if (picker.Search.Text.Length != 0 || picker.inputQuery.Length != 0)
                throw new InvalidOperationException("Clear Search did not clear the picker query.");

            if (picker.AppWindow.Presenter is not OverlappedPresenter presenter)
                throw new InvalidOperationException("The picker requires an overlapped presenter.");
            picker.ApplyPin(true);
            if (!presenter.IsAlwaysOnTop)
                throw new InvalidOperationException("Keep Open did not pin the picker.");
            picker.ApplyPin(false);
            if (presenter.IsAlwaysOnTop)
                throw new InvalidOperationException("Keep Open did not unpin the picker.");
        }
        finally
        {
            picker.Close();
        }
    }
}
#endif
