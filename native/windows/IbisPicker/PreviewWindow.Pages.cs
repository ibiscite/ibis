using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace IbisPicker;

public sealed partial class PreviewWindow
{
    private const double PageGap = 12;
    private const int DefaultWidth = 612_000, DefaultHeight = 792_000;
    private readonly Dictionary<uint, WinPreviewPage> pageInfo = [];
    private readonly Dictionary<uint, DisplayedPage> visiblePages = [];
    private double[] pageTops = [];
    private int estimateWidth = DefaultWidth, estimateHeight = DefaultHeight;
    private bool layingOut;

    private sealed class DisplayedPage
    {
        internal readonly PreviewPageGroup Paper = new() { FlowDirection = FlowDirection.LeftToRight, IsHitTestVisible = false };
        internal readonly Canvas Tiles = new(), Marks = new();
        internal readonly TextBlock Text = new() { TextWrapping = TextWrapping.Wrap };
        internal readonly Dictionary<(uint X, uint Y), Image> Images = [];
        internal uint Scale;
        internal bool Reading, Failed;

        internal DisplayedPage()
        {
            AutomationProperties.SetAccessibilityView(Tiles, AccessibilityView.Raw);
            AutomationProperties.SetAccessibilityView(Marks, AccessibilityView.Raw);
            Paper.Children.Add(Tiles);
            Paper.Children.Add(Marks);
            Paper.Children.Add(Text);
        }
    }

    private void SetDocumentPages(WinPreviewDoc opened)
    {
        place = new(1);
        page = null;
        FillPages(true);
        pageInfo.Clear();
        visiblePages.Clear();
        Strip.Children.Clear();
        if (opened.First is { } first)
        {
            pageInfo[first.Page] = first;
            CiteButton.Content = opened.LinkLabel is null ? first.CiteLabel : Word("preview-cite");
        }
        estimateWidth = opened.First?.Width ?? DefaultWidth;
        estimateHeight = opened.First?.Height ?? DefaultHeight;
        pageTops = new double[checked((int)opened.Pages + 2)];
        LayoutPages();
    }

    private double PageTop(uint number) => pageTops[number];
    private double PageWidth(uint number) => (pageInfo.GetValueOrDefault(number)?.Width ?? estimateWidth) * DipPerMillipoint;
    private double PageHeight(uint number) => (pageInfo.GetValueOrDefault(number)?.Height ?? estimateHeight) * DipPerMillipoint;
    private double PageLeft(uint number) => (Strip.Width - PageWidth(number)) / 2;

    private uint PageAt(double contentY)
    {
        int index = Array.BinarySearch(pageTops, contentY);
        return (uint)Math.Clamp(index >= 0 ? index : ~index - 1, 1, pageTops.Length - 2);
    }

    private void LayoutPages()
    {
        if (pageTops.Length < 3)
            return;
        layingOut = true;
        try
        {
            double oldTop = PageTop(place.Page);
            double width = estimateWidth * DipPerMillipoint;
            double y = PageGap;
            for (uint number = 1; number < pageTops.Length - 1; number++)
            {
                pageTops[number] = y;
                y += PageHeight(number) + PageGap;
                width = Math.Max(width, PageWidth(number));
            }
            pageTops[^1] = y;
            Strip.Width = width + 2 * PageGap;
            Strip.Height = y;
            foreach (var (number, view) in visiblePages)
            {
                Canvas.SetTop(view.Paper, PageTop(number));
                Canvas.SetLeft(view.Paper, PageLeft(number));
            }
            if (oldTop > 0 && oldTop != PageTop(place.Page) && !navigating)
            {
                Layout.UpdateLayout();
                // A new position alone would drop the size still on its way.
                if (zoom.Arriving)
                {
                    FitWidth();
                    return;
                }
                var offset = Viewport.VerticalOffset + (PageTop(place.Page) - oldTop) * Viewport.ZoomFactor;
                Viewport.ChangeView(null, Math.Clamp(offset, 0, Viewport.ScrollableHeight), null, disableAnimation: true);
            }
        }
        finally { layingOut = false; }
    }

    private async Task<WinPreviewPage> ReadPageInfo(ulong doc, uint number, CancellationToken token)
    {
        if (pageInfo.TryGetValue(number, out var info))
            return info;
        info = await engine.Page(doc, number, token);
        token.ThrowIfCancellationRequested();
        pageInfo[number] = info;
        if (document?.Doc == doc) TakeMenu(info.Menu);
        LayoutPages();
        return info;
    }

    private DisplayedPage RealizePage(WinPreviewPage info)
    {
        if (visiblePages.TryGetValue(info.Page, out var view))
            return view;
        view = new DisplayedPage();
        view.Paper.Width = PageWidth(info.Page);
        view.Paper.Height = PageHeight(info.Page);
        ApplyPaperContrast(view);
        Canvas.SetTop(view.Paper, PageTop(info.Page));
        Canvas.SetLeft(view.Paper, PageLeft(info.Page));
        AutomationProperties.SetName(view.Paper, info.Indicator);
        AutomationProperties.SetHelpText(view.Paper, info.Description);
        int index = visiblePages.Keys.Count(number => number < info.Page);
        visiblePages.Add(info.Page, view);
        Strip.Children.Insert(index, view.Paper);
        return view;
    }

    private static void ClearTiles(DisplayedPage view)
    {
        view.Images.Clear();
        view.Tiles.Children.Clear();
        view.Scale = 0;
    }

    private async Task DrawTiles()
    {
        if (document is not { } opened || pageTops.Length < 3 || lifetime.IsCancellationRequested ||
            Viewport.ViewportWidth <= 0 || Viewport.ViewportHeight <= 0)
            return;
        int turn = ++renderTurn;
        rendering?.Cancel();
        rendering = CancellationTokenSource.CreateLinkedTokenSource(lifetime.Token);
        using var operation = rendering;
        var token = operation.Token;
        double zoom = Viewport.ZoomFactor;
        double viewportHeight = Viewport.ViewportHeight / zoom;
        double top = Math.Max(0, Viewport.VerticalOffset / zoom);
        double bottom = top + viewportHeight;
        uint first = PageAt(Math.Max(0, top - viewportHeight * 0.35)), last = PageAt(bottom + viewportHeight * 0.35);
        uint center = PageAt(top + Math.Min(viewportHeight / 2, 80));
        // Unusually short pages can all fit in one viewport. Keep realization bounded even in that case.
        var wanted = Enumerable.Range((int)first, checked((int)(last - first + 1))).Select(number => (uint)number)
            .OrderBy(number => Math.Abs((long)number - center)).Take(24).ToArray();
        foreach (uint number in visiblePages.Keys.Where(number => !wanted.Contains(number)).ToArray())
        {
            Strip.Children.Remove(visiblePages[number].Paper);
            visiblePages.Remove(number);
        }

        try
        {
            foreach (uint number in wanted)
            {
                try
                {
                    var info = await ReadPageInfo(opened.Doc, number, token);
                    if (!Current())
                        return;
                    var visible = RealizePage(info);
                    if (visible.Failed)
                    {
                        visible.Failed = false;
                        visible.Reading = false;
                        visible.Text.Text = "";
                        visible.Text.VerticalAlignment = VerticalAlignment.Top;
                        visible.Text.TextAlignment = TextAlignment.Left;
                        ApplyPaperContrast(visible);
                    }
                    DrawPageMarks(info.Page, visible.Marks);
                    if (!accessibility.HighContrast)
                        await DrawVisibleTiles(info, visible, viewportHeight, Current, token);
                    if (Current() && !visible.Reading)
                    {
                        visible.Reading = true;
                        _ = ReadAccessiblePage(opened.Doc, info.Page, visible);
                    }
                }
                catch (Exception failure) when (failure is PickerRequestException or PreviewFailure)
                {
                    if (Current())
                        DrawPageFailure(number);
                }
            }
        }
        catch (OperationCanceledException) { }
        catch (Exception error) when (PickerWindow.IsEngineError(error))
        {
            if (Current())
                DrawPageFailure(center);
        }
        finally
        {
            if (turn == renderTurn)
                rendering = null;
        }

        bool Current() => turn == renderTurn && !token.IsCancellationRequested && opened.SameHandle(document);
    }

    private async Task DrawVisibleTiles(WinPreviewPage info, DisplayedPage view, double logicalViewportHeight,
        Func<bool> current, CancellationToken token)
    {
        if (document is not { Doc: > 0 } opened)
            return;
        double zoom = Viewport.ZoomFactor;
        double viewportTop = Viewport.VerticalOffset / zoom;
        double viewportLeft = Viewport.HorizontalOffset / zoom;
        double top = Math.Max(0, viewportTop - PageTop(info.Page) - logicalViewportHeight * 0.35);
        double left = Math.Max(0, viewportLeft - PageLeft(info.Page));
        double bottom = Math.Min(PageHeight(info.Page),
            viewportTop + logicalViewportHeight * 1.35 - PageTop(info.Page));
        double right = Math.Min(PageWidth(info.Page),
            viewportLeft + Viewport.ViewportWidth / zoom - PageLeft(info.Page));
        if (top >= bottom || left >= right)
            return;

        uint scale = (uint)Math.Clamp(Math.Round(zoom * (rasterScale ?? 1) * 4000 / 3), 1, 16000);
        double dipPerPixel = PreviewScale.DipPerPixel(scale);
        uint Pixels(int n) => (uint)Math.Max(1, ((long)n * scale + 500000) / 1000000);
        uint Start(double dip, uint limit) => Math.Min((uint)(dip / dipPerPixel) / TileSize * TileSize,
            (limit - 1) / TileSize * TileSize);
        uint End(double dip, uint limit) => (uint)Math.Clamp(Math.Ceiling(dip / dipPerPixel), 1, limit);
        uint width = Pixels(info.Width), height = Pixels(info.Height);
        uint x0 = Start(left, width), y0 = Start(top, height), x1 = End(right, width), y1 = End(bottom, height);
        if (view.Scale != scale)
        {
            ClearTiles(view);
            view.Scale = scale;
        }
        for (uint y = y0; y < y1; y += TileSize)
        for (uint x = x0; x < x1; x += TileSize)
        {
            if (view.Images.ContainsKey((x, y)))
                continue;
            var clip = new WinPreviewClip(x, y, Math.Min(TileSize, width - x), Math.Min(TileSize, height - y));
            var bitmap = await engine.Tile(opened.Doc, info.Page, scale, clip, token);
            if (!current())
                return;
            var image = new Image { Source = bitmap, Stretch = Stretch.Fill,
                Width = clip.Width * dipPerPixel, Height = clip.Height * dipPerPixel };
            AutomationProperties.SetAccessibilityView(image, AccessibilityView.Raw);
            Canvas.SetLeft(image, x * dipPerPixel);
            Canvas.SetTop(image, y * dipPerPixel);
            view.Images.Add((x, y), image);
            view.Tiles.Children.Add(image);
        }
        foreach (var key in view.Images.Keys.Where(k => k.X < x0 || k.X >= x1 || k.Y < y0 || k.Y >= y1).ToArray())
        {
            view.Tiles.Children.Remove(view.Images[key]);
            view.Images.Remove(key);
        }
    }

    private async Task ReadAccessiblePage(ulong doc, uint number, DisplayedPage view)
    {
        try
        {
            var reading = await engine.Text(doc, number, lifetime.Token);
            if (!lifetime.IsCancellationRequested && visiblePages.GetValueOrDefault(number) == view && !view.Failed)
                view.Text.Text = reading.Text.Length == 0 ? Word("preview-no-text") : reading.Text;
        }
        catch (OperationCanceledException) { }
        catch (Exception error) when (PickerWindow.IsEngineError(error)) { }
    }

    private void DrawPageFailure(uint number)
    {
        var info = pageInfo.GetValueOrDefault(number) ?? new WinPreviewPage(number, estimateWidth,
            estimateHeight, 0, null, null, "", Phrase("preview-pdf-page", ("page", Number(number))), "", CiteButton.Content as string ?? Word("preview-cite"),
            document?.Menu ?? []);
        var visible = RealizePage(info);
        ClearTiles(visible);
        visible.Failed = true;
        visible.Text.Text = Word("preview-error-page");
        visible.Text.Foreground = new SolidColorBrush(accessibility.HighContrast ?
            new Windows.UI.ViewManagement.UISettings().UIElementColor(Windows.UI.ViewManagement.UIElementType.WindowText) : Colors.Black);
        visible.Text.VerticalAlignment = VerticalAlignment.Center;
        visible.Text.TextAlignment = TextAlignment.Center;
        visible.Text.Opacity = 1;
    }

    private void ApplyPaperContrast(DisplayedPage view)
    {
        bool high = accessibility.HighContrast;
        var system = new Windows.UI.ViewManagement.UISettings();
        view.Paper.Background = new SolidColorBrush(high ?
            system.UIElementColor(Windows.UI.ViewManagement.UIElementType.Window) : Colors.White);
        view.Paper.BorderThickness = high ? new Thickness(1) : new Thickness(0);
        view.Paper.BorderBrush = high ? new SolidColorBrush(
            system.UIElementColor(Windows.UI.ViewManagement.UIElementType.WindowText)) : null;
        view.Text.Foreground = new SolidColorBrush(system.UIElementColor(Windows.UI.ViewManagement.UIElementType.WindowText));
        view.Text.Opacity = high ? 1 : 0;
        view.Tiles.Visibility = high ? Visibility.Collapsed : Visibility.Visible;
    }
}
