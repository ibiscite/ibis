using Microsoft.UI;
using Microsoft.UI.Composition.SystemBackdrops;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace IbisPicker;

/// <summary>
/// WinUI owns the backdrop, drag region, caption insets and inactive appearance.
/// </summary>
internal static class WindowChrome
{
    // The system backdrops switch to solid colours in high contrast or with effects off.
    // Leave the themed XAML base in place on systems without the requested material.
    internal static void ApplyBackdrop(Window window, bool transient)
    {
        if (window.Content is not Panel root) return;
        if (transient)
        {
            if (!DesktopAcrylicController.IsSupported()) return;
            window.SystemBackdrop = new DesktopAcrylicBackdrop();
        }
        else
        {
            if (!OperatingSystem.IsWindowsVersionAtLeast(10, 0, 22000) || !MicaController.IsSupported()) return;
            window.SystemBackdrop = new MicaBackdrop();
        }
        root.ClearValue(Panel.BackgroundProperty);
    }

    internal static void Extend(Window window, TitleBar bar, string title, bool tall = false)
    {
        window.Title = title;
        bar.Title = title;
        AutomationProperties.SetName(bar, title);
        bar.IsTabStop = false;
        window.AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "Window.ico"));

        ApplyBackdrop(window, transient: false);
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
