using Microsoft.UI;
using Microsoft.UI.Composition.SystemBackdrops;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace IbisPicker;

/// <summary>
/// The three long-lived windows share a backdrop and a WinUI title bar.
/// WinUI manages the drag region, caption insets and inactive appearance.
/// </summary>
internal static class WindowChrome
{
    internal static void Extend(Window window, TitleBar bar, string title, bool tall = false)
    {
        window.Title = title;
        bar.Title = title;
        AutomationProperties.SetName(bar, title);
        bar.IsTabStop = false;
        window.AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "Window.ico"));

        // Keep the themed solid base on Windows 10. Only uncover the backdrop once it's in place.
        if (OperatingSystem.IsWindowsVersionAtLeast(10, 0, 22000) && MicaController.IsSupported()
            && window.Content is Panel root)
        {
            window.SystemBackdrop = new MicaBackdrop();
            root.ClearValue(Panel.BackgroundProperty);
        }

        window.ExtendsContentIntoTitleBar = true;
        window.SetTitleBar(bar);
        if (AppWindowTitleBar.IsCustomizationSupported())
        {
            var caption = window.AppWindow.TitleBar;
            caption.PreferredHeightOption = tall ? TitleBarHeightOption.Tall : TitleBarHeightOption.Standard;
            caption.ButtonBackgroundColor = Colors.Transparent;
            caption.ButtonInactiveBackgroundColor = Colors.Transparent;
        }
    }
}
