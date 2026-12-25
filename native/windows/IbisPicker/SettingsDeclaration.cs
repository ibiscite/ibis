using Microsoft.UI.Xaml;

namespace IbisPicker;

internal static partial class SettingsDeclaration
{
    internal static PickerEngine OpenEngine() => new(Path.Combine(AppContext.BaseDirectory, "ibis.exe"), useDaemon: true,
        interfaceLanguage: Language);

    /// The culture for dates and numbers: the interface language with the person's region.
    public static System.Globalization.CultureInfo Culture { get; } = NativeLanguage.Culture(Language);

    /// Which way the interface runs: the language's direction, or ar-XB's in a review build.
    public static FlowDirection Flow { get; } =
        NativeLanguage.RightToLeft(Language) ? FlowDirection.RightToLeft : FlowDirection.LeftToRight;

    /// Lays a window out in the interface's direction. Windows does not flip a window by itself
    /// when its language changes, and a Window has no FlowDirection, so its content takes it.
    internal static void Mirror(Window window)
    {
        if (window.Content is FrameworkElement root)
            root.FlowDirection = Flow;
    }
}
