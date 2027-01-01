using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Automation;
using Windows.Foundation;
using Windows.Graphics;

namespace IbisPicker;

public sealed partial class PickerWindow
{
    private Density density = Density.Medium;
    private PickerSize pickerSize = PickerSize.Standard;
    // A question borrows the large frame.
    private PickerSize shownSize = PickerSize.Standard;
    private (PickerSize Size, int Width, int Height)? openingSize;
    private RectInt32? openingBounds;

    // Search 18, citation 16, titles and actions 14, supporting captions 12.
    private double TextFactor { get; set; } = 1;
    // Use the opening preset, never the live width. Wrapping or resizing
    // must not change type, and an explicit reading size takes precedence.
    internal static double PickerScale(PickerSize frame, TextSize reading) =>
        reading == TextSize.Default
            ? (double)LayoutTokens.PickerFrame(frame).Width / LayoutTokens.PickerFrame(PickerSize.Standard).Width
            : ScaleFor(reading);
    private double ReadingScale => TextFactor * appearance.TextScaleFactor;
    private const double TextEdge = DesignTokens.GapSection + DesignTokens.GapPage + DesignTokens.GapRelated;


    internal static double ScaleFor(TextSize size) => size switch
    {
        TextSize.Smaller => 0.85,
        TextSize.Larger => 1.5,
        _ => 1,
    };

    // Below what Search leads with and the body, which takes the space left over.
    private static int FooterRow(PickerFooterBand band) => 2 + (int)band;

    // Constrain the virtualized list inside the opening frame. On a short
    // display the outer scroller can still reveal a wrapped footer.
    private void FitBody(object sender, SizeChangedEventArgs args) => FitBody();

    private void FitBody()
    {
        double bands = SuggestionArea.DesiredSize.Height + PreviewStrip.DesiredSize.Height + CitationFooter.DesiredSize.Height + ClueArea.DesiredSize.Height;
        if (Results.Visibility != Visibility.Visible)
            bands += NoticeBar.DesiredSize.Height;
        if (MenuArea.Visibility == Visibility.Visible)
            bands += MenuHeading.DesiredSize.Height;

        // Empty Search and citation panels fit the controls WinUI measured.
        // Keep a stable viewport for results, independent of the match count.
        bool fit = scene is { Peek: null, Panel: null or PickerPanelDetails } shown &&
            (referencesOpen || shown.Panel is PickerPanelDetails ||
             (Search.Text.Length == 0 && shown.Empty == null && shown.Sections.All(section => section.Rows.Length == 0)));
        double content = PanelArea.Visibility == Visibility.Visible
            ? PanelContent.ActualHeight + PanelArea.Padding.Top + PanelArea.Padding.Bottom
            : NoticeBar.DesiredSize.Height;
        double header = SearchArea.Visibility == Visibility.Visible ? SearchArea.ActualHeight : 0;
        double minimum = bands + (fit ? content :
            Results.Visibility == Visibility.Visible ? ReferenceHeight : LayoutTokens.PickerRowMedium);
        double height = fit ? Math.Min(minimum, Math.Max(bands + ReferenceHeight, DesiredFrame.Height - header))
            : Math.Max(BodyViewport.ActualHeight, minimum);
        if (height > 0 && (double.IsNaN(PickerBody.Height) || Math.Abs(PickerBody.Height - height) >= 1))
            PickerBody.Height = height;
        int? measured = fit && minimum > 0 ? (int)Math.Ceiling(header + minimum) : null;
        if (measured == contentHeight) return;
        contentHeight = measured;
        dispatcher.TryEnqueue(() =>
        {
            if (!closing.IsCancellationRequested && AppWindow.IsVisible) Resize();
        });
    }

    private int? contentHeight;

    private void ApplyFrame()
    {
        var size = scene?.Panel is PickerPanelAsk ? PickerSize.Large : scene?.Size ?? pickerSize;
        if (size == shownSize)
            return;
        shownSize = size;
        Resize();
    }

    private void ConfigureLook()
    {
        // Windows 11 draws the frame's edge and rounds the corners; Windows 10 gets a drawn 1 px edge.
        if (!OperatingSystem.IsWindowsVersionAtLeast(10, 0, 22000))
            Layout.BorderThickness = new Thickness(1);
        // The shared header, holding Fluent's 40 epx search field at the 18 search text, as on every system.
        SearchArea.MinHeight = LayoutTokens.PickerHeader;
        Search.MinHeight = DesignTokens.SearchHeight;
        CitationFooter.MinHeight = LayoutTokens.PickerActionRow;
        FilterRow.Margin = EmptySearchKeys.Margin = new Thickness(TextEdge, 0, SearchArea.Padding.Right, DesignTokens.GapRelated);
        CitationFooter.SizeChanged += (_, args) =>
        {
            if (args.NewSize.Width != args.PreviousSize.Width)
                FitCitation();
        };
        foreach (var body in new FrameworkElement[] { Results, PanelArea, MenuArea })
            Grid.SetRow(body, 1);
        Grid.SetRow(ClueArea, FooterRow(PickerFooterBand.Notice));
        Grid.SetRow(CitationFooter, FooterRow(PickerFooterBand.Actions));
        BodyViewport.SizeChanged += FitBody;
        PanelContent.SizeChanged += FitBody;
        SearchArea.SizeChanged += (_, args) =>
        {
            LibraryLine.MaxWidth = args.NewSize.Width / 3;
            FitBody();
        };
        MenuHeading.SizeChanged += FitBody;
        foreach (var band in PickerBody.Children.OfType<FrameworkElement>())
            band.SizeChanged += FitBody;
        Results.ContainerContentChanging += (_, args) =>
        {
            if (args.ItemContainer is ListViewItem container)
            {
                ShowDensity(container, args.Item);
                if (args.Item is PickerResult row) AutomationProperties.SetName(container, row.ToString());
                TrackRow(container);
                ShowRowWords(container.ContentTemplateRoot, args.Item as PickerResult);
            }
        };
    }

    // A long format name leaves room for the main
    // button, which takes the width it needs and moves to its own row when there is none.
    private void FitCitation()
    {
        double width = CitationFooter.ActualWidth - CitationFooter.Padding.Left - CitationFooter.Padding.Right;
        if (width <= 0)
            return;
        FormatChooser.MaxWidth = FormatLabel.MaxWidth = Math.Max(0, (width - 2 * DesignTokens.GapRelated) / 3);
        MainButton.MaxWidth = width;
    }

    private double ReferenceHeight => RowHeight(density);

    private void ReflowRows()
    {
        editor?.Reflow(appearance.TextScaleFactor);
        foreach (var container in Results.ItemsPanelRoot?.Children.OfType<ListViewItem>() ?? [])
        {
            ShowDensity(container, container.Content);
            ShowRowWords(container.ContentTemplateRoot, container.Content as PickerResult);
        }
        FitCitation();
        FitBody();
    }

    private void ApplyLook(Density rows)
    {
        var factor = scene is null ? TextFactor : PickerScale(scene.Size, scene.TextSize);
        if (TextFactor == factor && density == rows)
            return;
        density = rows;
        TextFactor = factor;
        foreach (var (element, fontSize) in pickerText)
            SetPickerFont(element, fontSize * TextFactor);
        ReflowRows();
        Resize();
    }

    /// <summary>Reference rows use the chosen density. Palette commands use the shared command height.</summary>
    private void ShowDensity(ListViewItem container, object? item)
    {
        bool command = item is PickerResult { IsCommand: true };
        container.MinHeight = command ? LayoutTokens.PickerPaletteRow : ReferenceHeight;
        container.Height = double.NaN;
    }

    // Density sets a floor in effective pixels. WinUI measures the actual
    // scaled lines, leaving padding and pointer targets independent of text.
    internal static double RowHeight(Density density) => density switch
    {
        Density.Small => 56,
        Density.Large => 92,
        _ => 64,
    };

    private readonly Dictionary<FrameworkElement, double> pickerText = [];

    private void TrackPickerText(FrameworkElement element)
    {
        element.Loaded += PickerTextLoaded;
        element.Unloaded += PickerTextUnloaded;
    }

    private void PickerTextLoaded(object sender, RoutedEventArgs args)
    {
        if (sender is not FrameworkElement element || pickerText.ContainsKey(element))
            return;
        double fontSize = element switch
        {
            TextBlock text => text.FontSize,
            RichTextBlock text => text.FontSize,
            Control control => control.FontSize,
            _ => throw new InvalidOperationException(),
        };
        pickerText.Add(element, fontSize);
        SetPickerFont(element, fontSize * TextFactor);
    }

    private void PickerTextUnloaded(object sender, RoutedEventArgs args)
    {
        if (sender is FrameworkElement element && pickerText.Remove(element, out double fontSize))
            SetPickerFont(element, fontSize);
    }

    private static void SetPickerFont(FrameworkElement element, double size)
    {
        switch (element)
        {
            case TextBlock text: text.FontSize = size; break;
            case RichTextBlock text: text.FontSize = size; break;
            case Control control: control.FontSize = size; break;
        }
    }

    private double DisplayScale => ScaleOf(Handle);

    internal static double ScaleOf(nint window) => Math.Max(1, GetDpiForWindow(window) / 96.0);

    // Loading results and refitting text keep the shorter frame.
    private (int Width, int Height) DesiredFrame =>
        openingSize is { } frame && frame.Size == shownSize ? (frame.Width, frame.Height)
        : LayoutTokens.PickerFrame(shownSize);

    private static SizeInt32 FittedSize((int Width, int Height) frame, double scale, int width, int height)
    {
        int margin = Pixels(LayoutTokens.PickerInset, scale);
        return new SizeInt32(
            Math.Min(Pixels(frame.Width, scale), Math.Max(1, width - 2 * margin)),
            Math.Min(Pixels(frame.Height, scale), Math.Max(1, height - 2 * margin)));
    }

    /// <summary>
    /// The opening frame fitted to the usable display less its margin. The list
    /// gives way first. It keeps its top and horizontal centre, so it never drifts or re-centres vertically.
    /// </summary>
    private void Resize()
    {
        double scale = DisplayScale;
        var work = WorkArea();
        int margin = Pixels(LayoutTokens.PickerInset, scale);
        var frame = DesiredFrame;
        if (contentHeight is int measured && scene?.Panel is not PickerPanelAsk)
            frame.Height = Math.Min(frame.Height, measured);
        var size = FittedSize(frame, scale, work.Width, work.Height);
        var before = AppWindow.Position;
        var old = AppWindow.Size;
        // The client area is the whole window (no Win32 frame), so the window takes the size itself.
        if (old.Width != size.Width || old.Height != size.Height)
            AppWindow.Resize(size);
        var now = AppWindow.Size;
        if (AppWindow.IsVisible && (old.Width != now.Width || old.Height != now.Height))
        {
            // A dialog or Larger Picker may have pushed the top up over the sentence.
            var origin = openingBounds is { } bounds && bounds.Width == now.Width && bounds.Height == now.Height
                ? new PointInt32(bounds.X, bounds.Y)
                : new PointInt32(before.X + (old.Width - now.Width) / 2, before.Y);
            int y = Math.Max(work.Y + margin, Math.Min(origin.Y, work.Y + work.Height - margin - now.Height));
            int x = Math.Max(work.X + margin, Math.Min(origin.X,
                work.X + work.Width - margin - now.Width));
            AppWindow.Move(new PointInt32(x, y));
        }
        if (peekPopup.Child is Border peek)
            FitPeek(peek);
    }

    /// <summary>The usable area of the display the picker is on.</summary>
    private RectInt32 WorkArea()
    {
        var area = Microsoft.UI.Windowing.DisplayArea.GetFromWindowId(AppWindow.Id, Microsoft.UI.Windowing.DisplayAreaFallback.Nearest);
        return area.WorkArea;
    }
}

/// <summary>Measures native footer controls and flows them onto additional lines as needed.</summary>
// CommandBar moves actions into a menu and hides the delivery target when narrow; delete this once a stock panel wraps both groups.
public sealed partial class PickerFooter : Panel
{
    private readonly List<List<FrameworkElement>> rows = [];

    protected override Size MeasureOverride(Size available)
    {
        double gap = DesignTokens.GapRelated;
        double width = 0;
        double rowWidth = 0;
        double rowHeight = 0;
        double height = 0;
        rows.Clear();
        foreach (var child in Children.OfType<FrameworkElement>())
        {
            // Measure collapsed buttons too so WinUI can invalidate the panel
            // when a loading screen gives way to its recovery actions.
            child.Measure(new Size(available.Width, double.PositiveInfinity));
            if (child.Visibility != Visibility.Visible)
                continue;
            var size = child.DesiredSize;
            if (rows.Count == 0 || rowWidth + gap + size.Width > available.Width)
            {
                if (rows.Count > 0)
                    height += rowHeight + gap;
                rows.Add([]);
                rowWidth = rowHeight = 0;
            }
            var row = rows[^1];
            rowWidth += (row.Count > 0 ? gap : 0) + size.Width;
            rowHeight = Math.Max(rowHeight, size.Height);
            width = Math.Max(width, rowWidth);
            row.Add(child);
        }
        return new Size(width, height + rowHeight);
    }

    protected override Size ArrangeOverride(Size final)
    {
        double gap = DesignTokens.GapRelated;
        double height = rows.Sum(row => row.Max(child => child.DesiredSize.Height)) + gap * Math.Max(0, rows.Count - 1);
        double y = Math.Max(0, (final.Height - height) / 2);
        foreach (var row in rows)
        {
            double rowHeight = row.Max(child => child.DesiredSize.Height);
            double leading = 0;
            double trailing = final.Width;
            foreach (var child in row.Where(child => Grid.GetColumn(child) == 0))
            {
                child.Arrange(new Rect(new Point(leading, y), new Size(child.DesiredSize.Width, rowHeight)));
                leading += child.DesiredSize.Width + gap;
            }
            foreach (var child in row.Where(child => Grid.GetColumn(child) != 0).Reverse())
            {
                trailing -= child.DesiredSize.Width;
                child.Arrange(new Rect(new Point(trailing, y), new Size(child.DesiredSize.Width, rowHeight)));
                trailing -= gap;
            }
            y += rowHeight + gap;
        }
        return final;
    }
}

/// Measure the words first. A key that would make them wrap gets no space.
public sealed partial class PickerButtonLabel : Panel
{
    protected override Size MeasureOverride(Size available)
    {
        var label = Children[0];
        var key = Children[1];
        label.Measure(available);
        key.Measure(new Size(double.PositiveInfinity, available.Height));
        double width = label.DesiredSize.Width + DesignTokens.GapRelated + key.DesiredSize.Width;
        return key.DesiredSize.Width > 0 && width <= available.Width
            ? new Size(width, Math.Max(label.DesiredSize.Height, key.DesiredSize.Height))
            : label.DesiredSize;
    }

    protected override Size ArrangeOverride(Size final)
    {
        var label = Children[0];
        var key = Children[1];
        label.Arrange(new Rect(0, 0, label.DesiredSize.Width, final.Height));
        double x = label.DesiredSize.Width + DesignTokens.GapRelated;
        key.Arrange(x + key.DesiredSize.Width <= final.Width
            ? new Rect(x, 0, key.DesiredSize.Width, final.Height)
            : new Rect());
        return final;
    }
}
