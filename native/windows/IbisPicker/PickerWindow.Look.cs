using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.Graphics;

namespace IbisPicker;

// Text size and row density, as the Mac draws them: the whole picker grows or
// shrinks with the text, window included, and density sets the rows' height.
// The frame is 680 wide and 232 tall for a fresh, empty open. Once results or a
// draft appear it fits its content, as the Mac's does, between 232 and 432; only
// the list scrolls past that. Larger Picker, from Actions, raises the limit to
// 760 by 600.
public sealed partial class PickerWindow
{
    // A group heading's caption grows with Windows' text size.
    private const double HeadingLine = 16;
    private TextSize textSize = TextSize.Default;
    private Density density = Density.Compact;
    private PickerSize pickerSize = PickerSize.Standard;
    private int sizeStep;
    // Results or a draft have shown since the fresh open.
    private bool expanded;
    private bool largerPicker;
    private ItemsPresenter? resultsPresenter;
    private double fittedHeight;

    /// <summary>The Mac's text factors: everything in the picker, and the picker itself, scales by it.</summary>
    private double Zoom => textSize switch
    {
        TextSize.Smaller => 0.85,
        TextSize.Larger => 1.5,
        _ => 1,
    };

    /// <summary>Compact rows are 44 tall and comfortable ones 52, at the default text size.</summary>
    private double RowHeight(double text) => (density == Density.Compact ? LayoutTokens.PickerCompactRow : LayoutTokens.PickerRow)
        + LayoutTokens.PickerRowTarget * (text - 1);

    private static double HeadingHeight(double text) => 12 + HeadingLine * text;

    /// <summary>The frame at text size 1. Windows' larger text adds room for the bands that hold text.</summary>
    private (double Width, double Height) FrameSize(double text)
    {
        double grow = 160 * (text - 1);
        if (pickerDialog is not null)
            return (LayoutTokens.PickerLargeWidth, LayoutTokens.PickerLargeHeight + grow);
        double least = LayoutTokens.PickerEmptyHeight + grow;
        if (largerPicker || pickerSize == PickerSize.Large)
            return (LayoutTokens.PickerLargeWidth, Fitted(LayoutTokens.PickerLargeHeight + grow, least));
        int width = pickerSize == PickerSize.Compact ? LayoutTokens.PickerCompactDesktopWidth : LayoutTokens.PickerDesktopWidth;
        return (width, expanded ? Fitted(LayoutTokens.PickerResultsHeight + grow, least) : least);
    }

    /// <summary>The bands around the list plus the list's own rows, held between the empty height and the limit.</summary>
    private double Fitted(double limit, double least)
    {
        if (Layout.ActualHeight <= 0)
            return limit;
        // The list's row: its message when it has no rows, else the rows as measured unclipped.
        double row = Layout.RowDefinitions[2].ActualHeight;
        double body;
        if (EmptyLibrary.Visibility == Visibility.Visible)
            body = EmptyLibrary.DesiredSize.Height + 32;
        else if (Results.Visibility == Visibility.Visible && (resultsPresenter ??= Presenter(Results)) is { } presenter)
            body = presenter.DesiredSize.Height;
        else
            return limit;
        return Math.Clamp(Layout.ActualHeight - row + body, least, limit);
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
        if (!AppWindow.IsVisible)
            return;
        double height = FrameSize(appearance.TextScaleFactor).Height;
        if (Math.Abs(height - fittedHeight) < 1)
            return;
        fittedHeight = height;
        Resize();
    }

    /// <summary>Results or a draft have appeared: take the full height and hold it until Start Over.</summary>
    private void ApplyHeightStep(PickerScreen next)
    {
        if (expanded == next.Expanded)
            return;
        expanded = next.Expanded;
        Resize();
    }

    private void ToggleLargerPicker()
    {
        largerPicker = !largerPicker;
        Resize();
    }
    private void ConfigureLook()
    {
        // Windows 11 draws the frame's edge and rounds the corners; Windows 10 gets a drawn 1 px edge.
        if (!OperatingSystem.IsWindowsVersionAtLeast(10, 0, 22000))
            Layout.BorderThickness = new Thickness(1);
        // The query is the headline on Windows: 8 taller than the shared header for its 20 text and the larger mark.
        SearchArea.Height = LayoutTokens.PickerHeader + 8;
        CitationFooter.Height = LayoutTokens.PickerActionRow;
        Scaler.SizeChanged += (_, args) => FitLayout(args.NewSize.Width, args.NewSize.Height);
        Layout.LayoutUpdated += (_, _) => FollowContent();
        Results.ContainerContentChanging += (_, args) =>
        {
            if (args.ItemContainer is ListViewItem container)
            {
                ShowDensity(container, args.Item);
                TrackRowHover(container);
            }
        };
        Results.ChoosingGroupHeaderContainer += (_, args) =>
        {
            args.GroupHeaderContainer ??= new ListViewHeaderItem();
            args.GroupHeaderContainer.Height = HeadingHeight(appearance.TextScaleFactor);
        };
    }

    /// <summary>The saved size and density, from an opening or from Settings.</summary>
    private void ApplyLook(TextSize size, Density rows, PickerSize? preset = null)
    {
        bool resize = textSize != size || density != rows || (preset is { } next && next != pickerSize);
        pickerSize = preset ?? pickerSize;
        if (density != rows)
        {
            density = rows;
            foreach (var container in Results.ItemsPanelRoot?.Children.OfType<ListViewItem>() ?? [])
                ShowDensity(container, container.Content);
        }
        textSize = size;
        if (resize)
            Resize();
    }

    /// <summary>Reference rows use the chosen density. Palette commands use the shared command height.</summary>
    private void ShowDensity(ListViewItem container, object? item)
    {
        double text = appearance.TextScaleFactor;
        container.Height = item is PickerResult { Toggles: false } ? LayoutTokens.PickerPaletteRow * text : RowHeight(text);
        container.MinHeight = 0;
    }

    private void FitLayout(double width, double height)
    {
        double zoom = Zoom;
        if (width <= 0 || height <= 0)
            return;
        Layout.Width = width / zoom;
        Layout.Height = height / zoom;
        Layout.RenderTransform = zoom == 1 ? null : new ScaleTransform { ScaleX = zoom, ScaleY = zoom };
    }

    private double DisplayScale => Math.Max(1, GetDpiForWindow(Handle) / 96.0);

    /// <summary>
    /// The frame for this step, text size and display, fitted to the usable display less its margin; the list
    /// gives way first. It keeps its top and horizontal centre, so it never drifts or re-centres vertically.
    /// </summary>
    private void Resize()
    {
        double scale = DisplayScale;
        double text = appearance.TextScaleFactor;
        var (width, height) = FrameSize(text);
        fittedHeight = height;
        var work = WorkArea();
        int margin = Pixels(LayoutTokens.PickerInset, scale);
        var size = new SizeInt32(
            Math.Min(Pixels(width * Zoom, scale), work.Width - 2 * margin),
            Math.Min(Pixels(height * Zoom, scale), work.Height - 2 * margin));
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
            AppWindow.Move(new PointInt32(before.X + (old.Width - now.Width) / 2, y));
        }
        var client = AppWindow.ClientSize;
        FitLayout(client.Width / scale, client.Height / scale);
        if (peekItem is not null)
            UpdatePeek();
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
                ApplyReply(await client.ReadPickerAsync(closing.Token), source, input);
        });
    }
}
