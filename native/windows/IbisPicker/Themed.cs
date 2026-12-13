using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Markup;

namespace IbisPicker;

/// <summary>
/// Elements whose colours follow the theme of wherever they are shown. A brush read from the application's
/// resources keeps the system's theme, which leaves dark ink on a dark surface when Ibis's own theme differs.
/// </summary>
internal static class Themed
{
    private const string Namespace = "xmlns='http://schemas.microsoft.com/winfx/2006/xaml/presentation'";

    internal static TextBlock SecondaryText(string style = "BodyTextBlockStyle") => (TextBlock)XamlReader.Load(
        $"<TextBlock {Namespace} Style='{{StaticResource {style}}}' Foreground='{{ThemeResource TextFillColorSecondaryBrush}}' />");

    internal static CornerRadius FullRadius(double diameter) => new(diameter / 2);

    /// <summary>A band under a 1 px divider, as Fluent separates a footer.</summary>
    internal static Border Divided()
    {
        var band = (Border)XamlReader.Load(
            $"<Border {Namespace} BorderThickness='0,1,0,0' BorderBrush='{{ThemeResource DividerStrokeColorDefaultBrush}}' />");
        band.Padding = new Thickness(0, DesignTokens.GapRelated, 0, 0);
        return band;
    }
}
