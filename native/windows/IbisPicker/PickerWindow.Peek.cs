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

    private static Border PeekPanel(PickerRow row)
    {
        var stack = new StackPanel { Spacing = 6 };
        stack.Children.Add(new TextBlock
        {
            Text = row.KindLabel,
            Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
            Foreground = (Brush)Application.Current.Resources["TextFillColorSecondaryBrush"],
        });
        stack.Children.Add(new TextBlock
        {
            Text = row.Title,
            Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"],
            TextWrapping = TextWrapping.WrapWholeWords,
        });
        if (row.Authors.Length > 0)
            stack.Children.Add(new TextBlock { Text = string.Join(", ", row.Authors), TextWrapping = TextWrapping.WrapWholeWords });
        if (row.Journal is not null || row.Year is not null)
        {
            var source = new TextBlock
            {
                TextWrapping = TextWrapping.WrapWholeWords,
                Foreground = (Brush)Application.Current.Resources["TextFillColorSecondaryBrush"],
            };
            if (row.Journal is { } journal)
                source.Inlines.Add(new Microsoft.UI.Xaml.Documents.Run { Text = journal, FontStyle = FontStyle.Italic });
            if (row.Year is { } year)
                source.Inlines.Add(new Microsoft.UI.Xaml.Documents.Run { Text = row.Journal is null ? year : "  " + year });
            stack.Children.Add(source);
        }
        if (row.CitationKey is { } key)
            stack.Children.Add(new TextBlock
            {
                Text = key,
                FontFamily = new FontFamily("Cascadia Mono, Consolas"),
                IsTextSelectionEnabled = true,
                Foreground = (Brush)Application.Current.Resources["TextFillColorSecondaryBrush"],
                Margin = new Thickness(0, 2, 0, 0),
            });

        var panel = new Border
        {
            Width = PeekWidth,
            Padding = new Thickness(16),
            CornerRadius = new CornerRadius(8),
            BorderThickness = new Thickness(1),
            BorderBrush = (Brush)Application.Current.Resources["SurfaceStrokeColorFlyoutBrush"],
            Background = (Brush)Application.Current.Resources["AcrylicInAppFillColorDefaultBrush"],
            Child = stack,
        };
        AutomationProperties.SetName(panel, row.Title);
        AutomationProperties.SetLiveSetting(panel, Microsoft.UI.Xaml.Automation.Peers.AutomationLiveSetting.Polite);
        return panel;
    }
}
