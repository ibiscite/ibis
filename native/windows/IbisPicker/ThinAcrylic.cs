using Microsoft.UI.Composition;
using Microsoft.UI.Composition.SystemBackdrops;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;

namespace IbisPicker;

/// <summary>Desktop Acrylic in the system's thin kind, as its own menus use it over content.</summary>
internal sealed partial class ThinAcrylic : SystemBackdrop
{
    private DesktopAcrylicController? controller;

    protected override void OnTargetConnected(ICompositionSupportsSystemBackdrop target, XamlRoot root)
    {
        base.OnTargetConnected(target, root);
        controller = new DesktopAcrylicController { Kind = DesktopAcrylicKind.Thin };
        Tint(root);
        if (root.Content is FrameworkElement content)
            content.ActualThemeChanged += (_, _) => Tint(root);
        controller.SetSystemBackdropConfiguration(GetDefaultSystemBackdropConfiguration(target, root));
        controller.AddSystemBackdropTarget(target);
    }

    private void Tint(XamlRoot root)
    {
        if (controller is null)
            return;
        bool dark = root.Content is FrameworkElement { ActualTheme: ElementTheme.Dark };
        controller.TintColor = dark ? Windows.UI.Color.FromArgb(0xFF, 0x20, 0x22, 0x26) : Windows.UI.Color.FromArgb(0xFF, 0xF7, 0xF9, 0xFC);
        controller.TintOpacity = dark ? 0.5f : 0.45f;
        controller.LuminosityOpacity = dark ? 0.75f : 0.72f;
    }

    protected override void OnTargetDisconnected(ICompositionSupportsSystemBackdrop target)
    {
        base.OnTargetDisconnected(target);
        controller?.RemoveSystemBackdropTarget(target);
        controller?.Dispose();
        controller = null;
    }
}
