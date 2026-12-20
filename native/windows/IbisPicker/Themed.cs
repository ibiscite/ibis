using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace IbisPicker;

/// <summary>
/// Elements whose colours follow the theme of wherever they are shown. A brush read from the application's
/// resources keeps the system's theme, which leaves dark ink on a dark surface when Ibis's own theme differs.
/// </summary>
internal static class Themed
{
    internal static TextBlock SecondaryText(string style = "BodyTextBlockStyle") =>
        new() { Style = (Style)Application.Current.Resources["Secondary" + style] };

    internal static CornerRadius FullRadius(double diameter) => new(diameter / 2);

    /// <summary>A band under a 1 px divider, as Fluent separates a footer.</summary>
    internal static Border Divided() => new() { Style = (Style)Application.Current.Resources["DividedBand"], Padding = new Thickness(0, DesignTokens.GapRelated, 0, 0) };
}
