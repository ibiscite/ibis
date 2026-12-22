using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.Foundation;
using Windows.Graphics;

namespace IbisPicker;

public sealed partial class PickerWindow
{
    private TextSize textSize = TextSize.Default;
    private Density density = Density.Compact;
    private PickerSize pickerSize = PickerSize.Standard;
    private int sizeStep;
    // Results or a draft have shown since the fresh open.
    private bool expanded;
    private ItemsPresenter? resultsPresenter;
    private double fittedHeight;

    private double TextFactor => ScaleFor(textSize);

    internal static double ScaleFor(TextSize size) => size switch
    {
        TextSize.Smaller => 0.85,
        TextSize.Larger => 1.5,
        _ => 1,
    };

    private bool Collapses(CollapseRole role) =>
        role.CompareTo(CollapseRole.Sample) <= 0
        && SearchArea.ActualWidth <= LayoutTokens.PickerCompactDesktopWidth * TextFactor * appearance.TextScaleFactor;

    /// <summary>Preferred frame. Its bands grow as WinUI measures their text.</summary>
    private (double Width, double Height) FrameSize()
    {
        if (pickerDialog is not null)
            return (LayoutTokens.PickerLargeWidth, LayoutTokens.PickerLargeHeight);

        // Auto rows report their desired height even if the scrolling body has run out of space.
        double bands = Layout.BorderThickness.Top + Layout.BorderThickness.Bottom
            + SearchArea.DesiredSize.Height + SuggestionArea.DesiredSize.Height + FormatError.DesiredSize.Height
            + PreviewStrip.DesiredSize.Height + CitationFooter.DesiredSize.Height + NoticeBar.DesiredSize.Height;
        double body = 0;
        double bodyMinimum = 0;
        if (EmptyLibrary.Visibility == Visibility.Visible)
            bodyMinimum = body = EmptyCard.DesiredSize.Height;
        else if (Results.Visibility == Visibility.Visible && (resultsPresenter ??= Presenter(Results)) is { } presenter)
        {
            double padding = Results.Padding.Top + Results.Padding.Bottom;
            body = presenter.DesiredSize.Height + padding;
            var row = Results.ItemsPanelRoot?.Children.OfType<ListViewItem>().FirstOrDefault();
            bodyMinimum = Math.Min(body, (row?.DesiredSize.Height ?? LayoutTokens.PickerCompactRow) + padding);
        }

        // Bound the virtualized list to the viewport. The outer ScrollViewer
        // can reveal the footer even if it wraps beyond the available height.
        double minimum = bands - SearchArea.DesiredSize.Height
            + (formatOpen || detailsOpen ? LayoutTokens.PickerRow : bodyMinimum);
        double bodyHeight = Math.Max(BodyViewport.ActualHeight, minimum);
        if (double.IsNaN(PickerBody.Height) || Math.Abs(PickerBody.Height - bodyHeight) >= 1)
            PickerBody.Height = bodyHeight;

        bool large = pickerSize == PickerSize.Large;
        int width = large ? LayoutTokens.PickerLargeWidth
            : pickerSize == PickerSize.Compact ? LayoutTokens.PickerCompactDesktopWidth : LayoutTokens.PickerDesktopWidth;
        double least = Math.Max(LayoutTokens.PickerEmptyHeight, bands + bodyMinimum);
        double limit = Math.Max(least, large ? LayoutTokens.PickerLargeHeight : LayoutTokens.PickerResultsHeight);
        if (formatOpen || detailsOpen || (expanded && body == 0))
            return (width, limit);
        return (width, Math.Clamp(bands + body, least, limit));
    }

    private static ItemsPresenter? Presenter(DependencyObject parent)
    {
        for (int i = 0; i < VisualTreeHelper.GetChildrenCount(parent); i++)
        {
            var child = VisualTreeHelper.GetChild(parent, i);
            if (child is ItemsPresenter presenter)
                return presenter;
            if (Presenter(child) is { } found)
                return found;
        }
        return null;
    }

    /// <summary>Rows, notices and the preview strip change the content's height: follow it.</summary>
    private void FollowContent()
    {
        // A final LayoutUpdated can arrive after WinUI has released the window.
        if (closing.IsCancellationRequested || AppWindow is not { IsVisible: true })
            return;
        double height = FrameSize().Height;
        if (Math.Abs(height - fittedHeight) < 1)
            return;
        fittedHeight = height;
        Resize();
    }

    /// <summary>Refit the frame when the engine changes the size or expansion state.</summary>
    private void ApplyHeightStep(PickerScreen next)
    {
        bool resize = expanded != next.Expanded || pickerSize != next.Size;
        expanded = next.Expanded;
        pickerSize = next.Size;
        if (resize)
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
        double markWidth = IbisSearchMark.Width + IbisSearchMark.Margin.Left + IbisSearchMark.Margin.Right;
        ReadsAs.Margin = new Thickness(SearchArea.Padding.Left + markWidth + Search.Padding.Left, 0,
            SearchArea.Padding.Right, DesignTokens.GapRelated);
        ReferencesBadge.SizeChanged += (_, args) =>
            ReferencesBadge.CornerRadius = Themed.FullRadius(args.NewSize.Height);
        SearchArea.SizeChanged += (_, _) => ShowSearchTools();
        Layout.LayoutUpdated += (_, _) => FollowContent();
        Results.ContainerContentChanging += (_, args) =>
        {
            if (args.ItemContainer is ListViewItem container)
            {
                ShowDensity(container, args.Item);
                if (trackedRows.Add(container))
                    TrackRowMenu(container);
            }
        };
    }

    private readonly HashSet<ListViewItem> trackedRows = [];

    /// <summary>The saved size and density, from an opening or from Settings.</summary>
    private void ApplyLook(TextSize size, Density rows)
    {
        bool resize = textSize != size || density != rows;
        if (density != rows)
        {
            density = rows;
            foreach (var container in Results.ItemsPanelRoot?.Children.OfType<ListViewItem>() ?? [])
                ShowDensity(container, container.Content);
        }
        textSize = size;
        if (resize)
        {
            foreach (var (element, fontSize) in pickerText)
                SetPickerFont(element, fontSize * TextFactor);
            ShowSearchTools();
            ReflowFormatSample();
            Resize();
        }
    }

    /// <summary>Reference rows use the chosen density. Palette commands use the shared command height.</summary>
    private void ShowDensity(ListViewItem container, object? item)
    {
        container.MinHeight = item is PickerResult { Toggles: false } ? LayoutTokens.PickerPaletteRow
            : density == Density.Compact ? LayoutTokens.PickerCompactRow : LayoutTokens.PickerRow;
    }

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

    private double DisplayScale => Math.Max(1, GetDpiForWindow(Handle) / 96.0);

    /// <summary>
    /// The frame for this step, text size and display, fitted to the usable display less its margin; the list
    /// gives way first. It keeps its top and horizontal centre, so it never drifts or re-centres vertically.
    /// </summary>
    private void Resize()
    {
        double scale = DisplayScale;
        var (width, height) = FrameSize();
        fittedHeight = height;
        var work = WorkArea();
        int margin = Pixels(LayoutTokens.PickerInset, scale);
        var size = new SizeInt32(
            Math.Min(Pixels(width, scale), Math.Max(1, work.Width - 2 * margin)),
            Math.Min(Pixels(height, scale), Math.Max(1, work.Height - 2 * margin)));
        var before = AppWindow.Position;
        var old = AppWindow.Size;
        // The client area is the whole window (no Win32 frame), so the window takes the size itself.
        if (old.Width != size.Width || old.Height != size.Height)
            AppWindow.Resize(size);
        var now = AppWindow.Size;
        if (AppWindow.IsVisible && (old.Width != now.Width || old.Height != now.Height))
        {
            // Keep the top, unless the taller frame would run past the display's foot.
            int y = Math.Max(work.Y + margin, Math.Min(before.Y, work.Y + work.Height - margin - now.Height));
            int x = Math.Max(work.X + margin, Math.Min(before.X + (old.Width - now.Width) / 2,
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
