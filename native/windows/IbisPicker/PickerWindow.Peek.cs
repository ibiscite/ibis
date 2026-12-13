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
    private const double PeekGap = DesignTokens.GapRelated;

    // Peek, as the Mac's Quick Look shows a file: a panel beside the picker that
    // never takes the keyboard, so typing goes on.
    private readonly Popup peekPopup = new() { ShouldConstrainToRootBounds = false };
    private ItemRef? peekItem;
    private PickerPeekRequest? peekRequest;
    private bool previewPanel;
    private bool? peekOverride;

    private void TogglePeek()
    {
        if (shownState is not { } state)
            return;
        ItemRef? reference = palette is null ? state.Highlight : state.Citation.LastOrDefault()?.Row.Id;
        if (reference is null)
            return;
        peekOverride = !(peekOverride ?? previewPanel);
        UpdatePeek();
    }

    private void ClosePeek()
    {
        peekOverride = false;
        HidePeek();
    }

    private void HidePeek()
    {
        peekItem = null;
        peekRequest = null;
        peekPopup.IsOpen = false;
        peekPopup.Child = null;
    }

    /// <summary>Peek follows the highlight, as Quick Look follows the selection.</summary>
    private void UpdatePeek()
    {
        if (!(peekOverride ?? previewPanel) || Practicing || shownState is not { } state || !AppWindow.IsVisible)
        {
            HidePeek();
            return;
        }
        peekItem = palette is null ? state.Highlight : state.Citation.LastOrDefault()?.Row.Id;
        var row = resultGroups.SelectMany(group => group).Select(result => result.Row).FirstOrDefault(row => row.Id == peekItem)
            ?? state.Citation.Select(entry => entry.Row).FirstOrDefault(row => row.Id == peekItem);
        if (row is null)
        {
            HidePeek();
            return;
        }

        var request = new PickerPeekRequest(row.Id, state.Revision);
        if (request == peekRequest)
            return;
        peekRequest = request;
        ShowPeek(row, null);
        long source = libraryRevision;
        long input = inputRevision;
        bool Current() => ReferenceEquals(peekRequest, request) && IsCurrent(source, input) && AppWindow.IsVisible;
        void Poll() => Enqueue(async engine =>
        {
            if (!Current())
                return;
            var rendered = await engine.PeekAsync(request, closing.Token);
            if (!Current())
                return;
            if (rendered.Pending)
                _ = PollAfterDelay();
            else
                ShowPeek(row, rendered);
        });
        async Task PollAfterDelay()
        {
            await Task.Delay(35);
            if (Current())
                Poll();
        }
        Poll();
    }

    private void ShowPeek(PickerRow row, PickerPeek? rendered)
    {
        var panel = PeekPanel(row, rendered);
        panel.RequestedTheme = Layout.ActualTheme;
        peekPopup.XamlRoot = Layout.XamlRoot;
        // Peek grows with the picker's text size, as everything does on the Mac.
        double zoom = Zoom;
        panel.Measure(new Windows.Foundation.Size(PeekWidth, double.PositiveInfinity));
        double height = panel.DesiredSize.Height;
        peekPopup.Child = zoom == 1 ? panel : new Viewbox
        {
            Child = panel,
            Width = PeekWidth * zoom,
            Height = height * zoom,
            Stretch = Stretch.Uniform,
        };
        PlacePeek(PeekWidth * zoom, height * zoom);
        peekPopup.IsOpen = true;
    }

    // Beside the picker on the side with room, as the Mac places it.
    private void PlacePeek(double peekWidth, double height)
    {
        double scale = Layout.XamlRoot?.RasterizationScale ?? 1;
        var picker = AppWindow.Position;
        var work = DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Nearest).WorkArea;
        double width = AppWindow.Size.Width / scale;
        double right = (work.X + work.Width - picker.X) / scale;
        double left = (picker.X - work.X) / scale;
        peekPopup.HorizontalOffset = right >= width + PeekGap + peekWidth || right - width >= left
            ? width + PeekGap
            : -(peekWidth + PeekGap);
        double below = (work.Y + work.Height - picker.Y) / scale;
        peekPopup.VerticalOffset = Math.Min(0, below - height);
    }

    private const double SecondaryOpacity = 0.72;

    private const string PeekMarkup = """
        <Border xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
                BorderThickness="1"
                BorderBrush="{ThemeResource SurfaceStrokeColorFlyoutBrush}"
                Background="{ThemeResource SolidBackgroundFillColorQuarternaryBrush}" />
        """;

    private static Border PeekPanel(PickerRow row, PickerPeek? rendered)
    {
        var stack = new StackPanel { Spacing = DesignTokens.GapRelated };
        if (rendered?.Entry is null)
            AddPeekMetadata(stack, row);
        if (rendered is not null)
        {
            AddText(rendered.Heading, "CaptionTextBlockStyle");
            foreach (var part in new[] { rendered.Citation, rendered.Entry })
            {
                if (part is not null)
                {
                    AddText(part.Label, "CaptionTextBlockStyle").Opacity = SecondaryOpacity;
                    // The citation and entry as the format writes them: italics, small caps and all.
                    var text = AddText("", "BodyTextBlockStyle");
                    ShowDisplay(text, part.Display, part.Text, singleLine: false);
                    text.IsTextSelectionEnabled = true;
                    AutomationProperties.SetName(text, part.Text);
                }
            }
            if (rendered.Note is { } note)
                AddText(note, "CaptionTextBlockStyle");
        }

        // Brushes bound in markup follow the panel's RequestedTheme (the picker's own light or dark); one read from
        // the application's resources keeps the system's theme and left white text on a light panel in dark mode.
        // The panel sits in its own popup window, where in-app acrylic has nothing to blur, so it is solid like a menu.
        var panel = (Border)Microsoft.UI.Xaml.Markup.XamlReader.Load(PeekMarkup);
        panel.Width = PeekWidth;
        panel.Padding = new Thickness(DesignTokens.GapSection);
        panel.CornerRadius = new CornerRadius(DesignTokens.RadiusCard);
        panel.Child = new ScrollViewer { Content = stack, MaxHeight = 360 };
        AutomationProperties.SetName(panel, row.Title);
        AutomationProperties.SetLiveSetting(panel, Microsoft.UI.Xaml.Automation.Peers.AutomationLiveSetting.Polite);
        return panel;

        TextBlock AddText(string text, string style)
        {
            var label = new TextBlock
            {
                Text = text,
                Style = (Style)Application.Current.Resources[style],
                TextWrapping = TextWrapping.WrapWholeWords,
            };
            stack.Children.Add(label);
            return label;
        }
    }

    private static void AddPeekMetadata(StackPanel stack, PickerRow row)
    {
        stack.Children.Add(new TextBlock
        {
            Text = row.KindLabel,
            Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
            Opacity = SecondaryOpacity,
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
                Opacity = SecondaryOpacity,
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
                Opacity = SecondaryOpacity,
            });

    }
}
