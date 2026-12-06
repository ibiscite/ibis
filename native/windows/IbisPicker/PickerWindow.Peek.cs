using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;
using Windows.UI.Text;

namespace IbisPicker;

public sealed partial class PickerWindow
{
    private const double PeekWidth = 300;
    private const double PeekGap = 8;

    // Peek, as the Mac's Quick Look shows a file: a panel beside the picker that
    // never takes the keyboard, so typing goes on.
    private readonly Popup peekPopup = new() { ShouldConstrainToRootBounds = false };
    private ItemRef? peekItem;

    private void TogglePeek()
    {
        if (shownState is not { } state)
            return;
        ItemRef? reference = palette is null ? state.Highlight : state.Citation.LastOrDefault()?.Row.Id;
        if (reference is null)
            return;
        peekItem = peekItem == reference ? null : reference;
        UpdatePeek();
    }

    private void ClosePeek()
    {
        peekItem = null;
        peekPopup.IsOpen = false;
        peekPopup.Child = null;
    }

    /// <summary>Peek follows the highlight, as Quick Look follows the selection.</summary>
    private void UpdatePeek()
    {
        if (peekItem is null || shownState is not { } state || !AppWindow.IsVisible)
        {
            ClosePeek();
            return;
        }
        if (palette is null && state.Highlight is { } highlight && highlight != peekItem &&
            resultGroups.SelectMany(group => group).Any(result => result.Row.Id == highlight))
            peekItem = highlight;
        var row = resultGroups.SelectMany(group => group).Select(result => result.Row).FirstOrDefault(row => row.Id == peekItem)
            ?? state.Citation.Select(entry => entry.Row).FirstOrDefault(row => row.Id == peekItem);
        if (row is null)
        {
            ClosePeek();
            return;
        }

        var panel = PeekPanel(row);
        panel.RequestedTheme = Layout.ActualTheme;
        peekPopup.XamlRoot = Layout.XamlRoot;
        peekPopup.Child = panel;
        panel.Measure(new Windows.Foundation.Size(PeekWidth, double.PositiveInfinity));
        PlacePeek(panel.DesiredSize.Height);
        peekPopup.IsOpen = true;
    }

    // Beside the picker on the side with room, as the Mac places it.
    private void PlacePeek(double height)
    {
        double scale = Layout.XamlRoot?.RasterizationScale ?? 1;
        var picker = AppWindow.Position;
        var work = DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Nearest).WorkArea;
        double width = AppWindow.Size.Width / scale;
        double right = (work.X + work.Width - picker.X) / scale;
        double left = (picker.X - work.X) / scale;
        peekPopup.HorizontalOffset = right >= width + PeekGap + PeekWidth || right - width >= left
            ? width + PeekGap
            : -(PeekWidth + PeekGap);
        double below = (work.Y + work.Height - picker.Y) / scale;
        peekPopup.VerticalOffset = Math.Min(0, below - height);
    }

    // Theme brushes are bound in markup, so the panel follows the picker's own light or dark choice: a brush read
    // from the application's resources keeps the system's theme, which left white text on a light panel in dark mode.
    // The panel sits in its own popup window, where in-app acrylic has nothing to blur, so it is solid like a menu.
    private const string PeekMarkup = """
        <Border xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
                Padding="16" CornerRadius="8" BorderThickness="1"
                BorderBrush="{ThemeResource SurfaceStrokeColorFlyoutBrush}"
                Background="{ThemeResource SolidBackgroundFillColorQuarternaryBrush}">
            <StackPanel Spacing="6">
                <TextBlock Style="{StaticResource CaptionTextBlockStyle}" Foreground="{ThemeResource TextFillColorSecondaryBrush}" />
                <TextBlock Style="{StaticResource BodyStrongTextBlockStyle}" TextWrapping="WrapWholeWords"
                           Foreground="{ThemeResource TextFillColorPrimaryBrush}" />
                <TextBlock TextWrapping="WrapWholeWords" Foreground="{ThemeResource TextFillColorPrimaryBrush}" />
                <TextBlock TextWrapping="WrapWholeWords" Foreground="{ThemeResource TextFillColorSecondaryBrush}" />
                <TextBlock FontFamily="Cascadia Mono, Consolas" IsTextSelectionEnabled="True" Margin="0,2,0,0"
                           Foreground="{ThemeResource TextFillColorSecondaryBrush}" />
            </StackPanel>
        </Border>
        """;

    private static Border PeekPanel(PickerRow row)
    {
        var panel = (Border)Microsoft.UI.Xaml.Markup.XamlReader.Load(PeekMarkup);
        panel.Width = PeekWidth;
        var lines = ((StackPanel)panel.Child).Children.Cast<TextBlock>().ToArray();
        void Show(TextBlock line, string? text)
        {
            line.Text = text ?? "";
            line.Visibility = string.IsNullOrEmpty(text) ? Visibility.Collapsed : Visibility.Visible;
        }
        Show(lines[0], row.KindLabel);
        Show(lines[1], row.Title);
        Show(lines[2], row.Authors.Length > 0 ? string.Join(", ", row.Authors) : null);
        if (row.Journal is { } journal)
            lines[3].Inlines.Add(new Microsoft.UI.Xaml.Documents.Run { Text = journal, FontStyle = FontStyle.Italic });
        if (row.Year is { } year)
            lines[3].Inlines.Add(new Microsoft.UI.Xaml.Documents.Run { Text = row.Journal is null ? year : "  " + year });
        lines[3].Visibility = row.Journal is null && row.Year is null ? Visibility.Collapsed : Visibility.Visible;
        Show(lines[4], row.CitationKey);
        AutomationProperties.SetName(panel, row.Title);
        AutomationProperties.SetLiveSetting(panel, Microsoft.UI.Xaml.Automation.Peers.AutomationLiveSetting.Polite);
        return panel;
    }
}
