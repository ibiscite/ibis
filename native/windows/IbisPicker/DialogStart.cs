using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace IbisPicker;

internal static class DialogStart
{
    /// <summary>
    /// The first time the dialog opens, the keyboard starts in this control. WinUI gives it to the dialog's first
    /// control just before Loaded. Opened mostly comes after that, but on a slow computer before it, when nothing can
    /// take the keyboard yet. So the control asks at both.
    /// </summary>
    internal static void StartIn(this ContentDialog dialog, Control control)
    {
        dialog.Loaded += Loaded;
        dialog.Opened += Opened;
        void Loaded(object sender, RoutedEventArgs args)
        {
            dialog.Loaded -= Loaded;
            control.Focus(FocusState.Programmatic);
        }
        void Opened(ContentDialog sender, ContentDialogOpenedEventArgs args)
        {
            dialog.Opened -= Opened;
            control.Focus(FocusState.Programmatic);
        }
    }
}
