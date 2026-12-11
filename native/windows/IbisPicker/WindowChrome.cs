using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace IbisPicker;

/// <summary>
/// Ibis windows draw their own title bar, as Windows 11 Settings, Photos and Dev Home do: Mica runs under the
/// caption, and the window's TitleBar carries the icon, the name and, where the window has them, the back and
/// sidebar buttons. The system keeps the caption buttons and the drag area.
/// </summary>
internal static class WindowChrome
{
    /// <summary>The caption's height in epx, now inside the client area, which window sizes add on top.</summary>
    internal static double Height(bool tall = true) => tall ? 48 : 32;

    internal static void Extend(Window window, TitleBar bar, string title, bool tall = true)
    {
        bar.Title = title;
        window.ExtendsContentIntoTitleBar = true;
        window.SetTitleBar(bar);
        // Tall (48) where the bar holds a back or sidebar button, so the caption buttons line up with them.
        window.AppWindow.TitleBar.PreferredHeightOption = tall ? TitleBarHeightOption.Tall : TitleBarHeightOption.Standard;
    }
}
