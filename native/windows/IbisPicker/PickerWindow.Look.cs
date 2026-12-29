using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.Foundation;
using Windows.Graphics;

namespace IbisPicker;

public sealed partial class PickerWindow
{
    private TextSize textSize = TextSize.Default;
    private Density density = Density.Medium;
    private PickerSize pickerSize = PickerSize.Standard;
    private (PickerSize Size, int Width, int Height)? openingSize;
    private RectInt32? openingBounds;
    private int sizeStep;

    // Search 18, titles, citation and actions 14, supporting captions 12.
    private double TextFactor => ScaleFor(textSize);
    private double ReadingScale => TextFactor * appearance.TextScaleFactor;
    private const double TextEdge = DesignTokens.GapSection + DesignTokens.GapPage + DesignTokens.GapRelated;
    private const double CaptionText = 12;
    private const double BodyLine = 20;

    internal static double ScaleFor(TextSize size) => size switch
    {
        TextSize.Smaller => 0.85,
        TextSize.Larger => 1.5,
        _ => 1,
    };

    private bool Collapses(CollapseRole role) =>
        role.CompareTo(CollapseRole.Sample) <= 0
        && SearchArea.ActualWidth <= LayoutTokens.PickerCompactDesktopWidth * TextFactor * appearance.TextScaleFactor;

    // Below what Search leads with and the body, which takes the space left over.
    private static int FooterRow(PickerFooterBand band) => 2 + (int)band;

    // Constrain the virtualized list inside the opening frame. On a short
    // display the outer scroller can still reveal a wrapped footer.
    private void FitBody(object sender, SizeChangedEventArgs args) => FitBody();

    private void FitBody()
    {
        double bands = SuggestionArea.DesiredSize.Height + FormatError.DesiredSize.Height
            + PreviewStrip.DesiredSize.Height + CitationFooter.DesiredSize.Height + HighlightArea.DesiredSize.Height;
        if (Results.Visibility != Visibility.Visible)
            bands += NoticeBar.DesiredSize.Height;
        double minimum = bands + (Results.Visibility == Visibility.Visible && palette is null
            ? ReferenceHeight : LayoutTokens.PickerRowMedium);
        double height = Math.Max(BodyViewport.ActualHeight, minimum);
        if (double.IsNaN(PickerBody.Height) || Math.Abs(PickerBody.Height - height) >= 1)
            PickerBody.Height = height;
    }

    private void ApplyFrame(PickerSize size)
    {
        if (size == pickerSize)
            return;
        pickerSize = size;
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
        ReadsAs.Margin = new Thickness(TextEdge, 0, SearchArea.Padding.Right, DesignTokens.GapRelated);
        ShowPageAction(false);
        SheetCiteLabel.Text = SettingsDeclaration.Text("preview-cite-page");
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(SheetCite, SheetCiteLabel.Text);
        CitationFooter.SizeChanged += (_, args) =>
        {
            if (args.NewSize.Width != args.PreviousSize.Width)
                FitCitation();
        };
        ReferencesBadge.SizeChanged += (_, args) =>
            ReferencesBadge.CornerRadius = Themed.FullRadius(args.NewSize.Height);
        SearchArea.SizeChanged += (_, _) => ShowSearchTools();
        foreach (var body in new FrameworkElement[] { Results, EmptyLibrary, CitationDetailsArea, FormatArea })
            Grid.SetRow(body, 1);
        Grid.SetRow(HighlightArea, FooterRow(PickerFooterBand.Notice));
        Grid.SetRow(PreviewStrip, FooterRow(PickerFooterBand.Citation));
        Grid.SetRow(CitationFooter, FooterRow(PickerFooterBand.Actions));
        BodyViewport.SizeChanged += FitBody;
        foreach (var band in PickerBody.Children.OfType<FrameworkElement>())
            band.SizeChanged += FitBody;
        Results.ContainerContentChanging += (_, args) =>
        {
            if (args.ItemContainer is ListViewItem container)
            {
                ShowDensity(container, args.Item);
                if (!trackedRows.TryGetValue(container, out var refresh))
                    trackedRows[container] = refresh = TrackRowTools(container);
                refresh();
                ShowRowWords(container.ContentTemplateRoot, args.Item as PickerResult);
            }
        };
    }

    private readonly Dictionary<ListViewItem, Action> trackedRows = [];

    // Reserve both lines even for a short citation. When the text is large, give the
    // controls the next line. Keep room for all three buttons in the footer.
    private void FitCitation()
    {
        double scale = ReadingScale;
        double width = CitationFooter.ActualWidth - CitationFooter.Padding.Left - CitationFooter.Padding.Right;
        if (width <= 0)
            return;
        bool stack = width < (LayoutTokens.PickerCompactDesktopWidth - TextEdge - DesignTokens.GapSection) * scale;
        Grid.SetRow(CitationTools, stack ? 1 : 0);
        Grid.SetColumn(CitationTools, stack ? 0 : 1);
        Grid.SetColumnSpan(CitationTools, stack ? 2 : 1);
        Grid.SetColumnSpan(CitationPreviewButton, stack ? 2 : 1);
        // Keep the style beside Commands as delivery appears and disappears.
        double half = Math.Max(0, (width - DesignTokens.GapRelated) / 2);
        CitationTools.MaxWidth = stack ? width : half;
        SheetCite.MaxWidth = CitationTools.MaxWidth;
        ActionsButton.MaxWidth = FormatChooser.MaxWidth = CopyCitation.MaxWidth =
            Math.Max(0, (width - 2 * DesignTokens.GapRelated) / 3);
        CitationPreviewButton.MinHeight = BodyLine * 2 * scale + DesignTokens.GapRelated;
        CitationLine.MinHeight = CitationPreviewButton.MinHeight;
    }

    private double ReferenceHeight => RowHeight(density, ReadingScale);

    private void ReflowRows()
    {
        foreach (var container in Results.ItemsPanelRoot?.Children.OfType<ListViewItem>() ?? [])
        {
            ShowDensity(container, container.Content);
            ShowRowWords(container.ContentTemplateRoot, container.Content as PickerResult);
        }
        FitCitation();
        FitBody();
    }

    /// <summary>The saved size and density, from an opening or from Settings.</summary>
    private void ApplyLook(TextSize size, Density rows)
    {
        if (textSize == size && density == rows)
            return;
        density = rows;
        textSize = size;
        foreach (var (element, fontSize) in pickerText)
            SetPickerFont(element, fontSize * TextFactor);
        ReflowRows();
        ShowSearchTools();
        ReflowFormatSample();
        Resize();
    }

    /// <summary>Reference rows use the chosen density. Palette commands use the shared command height.</summary>
    private void ShowDensity(ListViewItem container, object? item)
    {
        bool command = item is PickerResult { IsCommand: true };
        container.MinHeight = command ? LayoutTokens.PickerPaletteRow : 0;
        container.Height = command ? double.NaN : ReferenceHeight;
    }

    // Large rows also have room for two lines of abstract.
    internal static double RowHeight(Density density, double scale) => Math.Ceiling(scale * (density switch
    {
        Density.Small => 56,
        Density.Large => 92,
        _ => 64,
    }));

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

    // Loading results and refitting text keep the shorter frame. A dialog borrows the large one.
    private (int Width, int Height) DesiredFrame =>
        pickerDialog is not null || reviewingAddition ? LayoutTokens.PickerFrame(PickerSize.Large)
        : openingSize is { } frame && frame.Size == pickerSize ? (frame.Width, frame.Height)
        : LayoutTokens.PickerFrame(pickerSize);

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
        var size = FittedSize(DesiredFrame, scale, work.Width, work.Height);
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
    /// <summary>Ctrl+= and Ctrl+- step through the sizes Settings lists; Ctrl+0 goes back to the default.</summary>
    private void ChangeTextSize(PickerActionId id)
    {
        TextSize[] sizes = [TextSize.Smaller, TextSize.Default, TextSize.Larger];
        int here = Array.IndexOf(sizes, textSize);
        var next = id switch
        {
            PickerActionId.LargerText => sizes[Math.Min(here + 1, sizes.Length - 1)],
            PickerActionId.SmallerText => sizes[Math.Max(here - 1, 0)],
            _ => TextSize.Default,
        };
        if (next == textSize)
            return;
        var saved = textSize;
        int step = ++sizeStep;
        ApplyLook(next, density);
        long source = libraryRevision;
        long input = inputRevision;
        Enqueue(async client =>
        {
            string? problem = await ApplySettingsChange(client,
                new SettingsChangeRequestSet(SettingsPreference.TextSize, new PreferenceValueString(TextSizeConverter.Wire(next))));
            if (step != sizeStep)
                return;
            if (problem is not null)
            {
                ApplyLook(saved, density);
                SetStatus(problem);
            }
            // The engine's next reply says which size steps are left.
            if (IsCurrent(source, input) && !Practicing)
                ApplyReply(await client.PickerFormatAsync(new(), closing.Token), source, input);
        });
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
