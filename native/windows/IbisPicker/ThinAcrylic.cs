using Microsoft.UI.Composition;
using Microsoft.UI.Composition.SystemBackdrops;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;
using Windows.UI.ViewManagement;

namespace IbisPicker;

/// <summary>Desktop Acrylic in the system's thin kind, as its own menus use it over content.</summary>
internal sealed partial class ThinAcrylic(UISettings appearance, AccessibilitySettings accessibility) : SystemBackdrop
{
    private DesktopAcrylicController? controller;
    private FrameworkElement? content;

    protected override void OnTargetConnected(ICompositionSupportsSystemBackdrop target, XamlRoot root)
    {
        base.OnTargetConnected(target, root);
        controller = new DesktopAcrylicController { Kind = DesktopAcrylicKind.Thin };
        content = root.Content as FrameworkElement;
        if (content is not null)
            content.ActualThemeChanged += ThemeChanged;
        Tint();
        controller.SetSystemBackdropConfiguration(GetDefaultSystemBackdropConfiguration(target, root));
        controller.AddSystemBackdropTarget(target);
    }

    private void ThemeChanged(FrameworkElement sender, object args) => Tint();

    internal void Tint()
    {
        if (controller is null)
            return;
        if (accessibility.HighContrast)
        {
            controller.TintColor = appearance.UIElementColor(UIElementType.Window);
            controller.TintOpacity = 1;
            controller.LuminosityOpacity = 1;
            return;
        }
        bool dark = content?.ActualTheme == ElementTheme.Dark;
        controller.TintColor = dark ? Windows.UI.Color.FromArgb(0xFF, 0x1B, 0x1B, 0x1D) : Windows.UI.Color.FromArgb(0xFF, 0xF7, 0xF9, 0xFC);
        controller.TintOpacity = dark ? 0.8f : 0.45f;
        controller.LuminosityOpacity = dark ? 0.96f : 0.72f;
    }

    protected override void OnTargetDisconnected(ICompositionSupportsSystemBackdrop target)
    {
        if (content is not null)
            content.ActualThemeChanged -= ThemeChanged;
        content = null;
        base.OnTargetDisconnected(target);
        controller?.RemoveSystemBackdropTarget(target);
        controller?.Dispose();
        controller = null;
    }
}
