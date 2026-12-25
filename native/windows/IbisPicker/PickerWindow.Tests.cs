#if DEBUG
using Microsoft.UI.Windowing;

namespace IbisPicker;

public sealed partial class PickerWindow
{
    internal static void CheckCommandHandlers()
    {
        var picker = new PickerWindow(connectServices: false);
        try
        {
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
