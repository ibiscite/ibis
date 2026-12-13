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
            picker.SetSearchText("Invented lanterns");
            picker.Run(PickerActionId.ClearSearch);
            if (picker.Search.Text.Length != 0 || picker.inputQuery.Length != 0)
                throw new InvalidOperationException("Clear Search did not clear the picker query.");

            if (picker.AppWindow.Presenter is not OverlappedPresenter presenter)
                throw new InvalidOperationException("The picker requires an overlapped presenter.");
            picker.Run(PickerActionId.KeepOpen);
            if (!picker.keepOpen || !presenter.IsAlwaysOnTop)
                throw new InvalidOperationException("Keep Open did not pin the picker.");
            picker.Run(PickerActionId.KeepOpen);
            if (picker.keepOpen || presenter.IsAlwaysOnTop)
                throw new InvalidOperationException("Keep Open did not unpin the picker.");
        }
        finally
        {
            picker.Close();
        }
    }
}
#endif
