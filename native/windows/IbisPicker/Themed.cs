using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace IbisPicker;

/// <summary>
/// Elements whose colours follow the theme of wherever they are shown. A brush read from the application's
/// resources keeps the system's theme, which leaves dark ink on a dark surface when Ibis's own theme differs.
/// </summary>
internal static class Themed
{
    internal static TextBlock Heading(string text) =>
        new()
        {
            Text = text,
            Style = (Style)Application.Current.Resources["SectionHeadingStyle"],
            Margin = new Thickness(0, DesignTokens.GapSection, 0, DesignTokens.GapTight),
        };

    internal static TextBlock SecondaryText(string style = "BodyTextBlockStyle") =>
        new() { Style = (Style)Application.Current.Resources["Secondary" + style] };

    internal static TextBlock Note(string text) =>
        new() { Text = text, TextWrapping = TextWrapping.Wrap, Style = (Style)Application.Current.Resources["SecondaryBodyTextBlockStyle"] };

    internal static CornerRadius FullRadius(double diameter) => new(diameter / 2);
}
