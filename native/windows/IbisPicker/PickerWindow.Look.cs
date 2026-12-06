using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.Graphics;

namespace IbisPicker;

// Text size and row density, as the Mac draws them: the whole picker grows or
// shrinks with the text, window included, and density sets the rows' height.
// The window holds whole rows and keeps one size while it is open, so nothing
// moves as results change or the highlight moves.
public sealed partial class PickerWindow
{
    // The results band holds this many rows under one heading, like the Mac's eight under two.
    private const int BandRows = 7;
    // A row's two lines, a heading's caption and the search box are the parts that grow with Windows' text size.
    private const double RowLines = 36;
    private const double HeadingLine = 16;
    // Padding, the search box, the spacing between bands and the footer's two-line citation.
    private const double Chrome = 92;
    private const double ChromeText = 56;

    private TextSize textSize = TextSize.Default;
    private Density density = Density.Compact;
    private int sizeStep;

    /// <summary>The Mac's text factors: everything in the picker, and the picker itself, scales by it.</summary>
    private double Zoom => textSize switch
    {
        TextSize.Smaller => 0.85,
        TextSize.Larger => 1.5,
        _ => 1,
    };

    /// <summary>Compact rows are the Mac's 44 points, comfortable ones 52.</summary>
    private double RowHeight(double text) => (density == Density.Compact ? 8 : 16) + RowLines * text;

    private static double HeadingHeight(double text) => 12 + HeadingLine * text;

    /// <summary>The footer's band: two lines of the citation in its button.</summary>
    private static double FooterHeight(double text) => 8 + 40 * text;

    // The chrome as laid out, once seen: everything but the results band, for this text scale.
    private (double Text, double Height)? measuredChrome;

    /// <summary>The client height at text size 1: the chrome and a band of whole rows.</summary>
    private double ClientHeight(double text) =>
        (measuredChrome is { } seen && seen.Text == text ? seen.Height : Chrome + ChromeText * text) +
        BandRows * RowHeight(text) + HeadingHeight(text);

    /// <summary>
    /// Once the picker has laid out with nothing optional showing, learn its chrome, and refit if the
    /// estimate left part of a row. Later notices and hints take their room from the results, as on the Mac.
    /// </summary>
    private void LearnChrome()
    {
        double text = appearance.TextScaleFactor;
        if (measuredChrome is { } seen && seen.Text == text || !AppWindow.IsVisible || Layout.ActualHeight <= 0 ||
            Results.Visibility != Visibility.Visible || HighlightCard.Visibility == Visibility.Visible ||
            NoticeBar.Visibility == Visibility.Visible || ReadsAs.Visibility == Visibility.Visible)
            return;
        double band = Results.ActualHeight;
        if (band <= 0)
            return;
        measuredChrome = (text, Layout.ActualHeight - band);
        if (Math.Abs(band - (BandRows * RowHeight(text) + HeadingHeight(text))) >= 1)
            Resize();
    }

    private static double MinimumHeight(double text) => 284 + 144 * (text - 1);

    private void ConfigureLook()
    {
        Scaler.SizeChanged += (_, args) => FitLayout(args.NewSize.Width, args.NewSize.Height);
        Results.ContainerContentChanging += (_, args) =>
        {
            if (args.ItemContainer is ListViewItem container)
                ShowDensity(container);
        };
        Results.ChoosingGroupHeaderContainer += (_, args) =>
        {
            args.GroupHeaderContainer ??= new ListViewHeaderItem();
            args.GroupHeaderContainer.Height = HeadingHeight(appearance.TextScaleFactor);
        };
    }

    /// <summary>The saved size and density, from an opening or from Settings.</summary>
    private void ApplyLook(TextSize size, Density rows)
    {
        bool resize = textSize != size || density != rows;
        if (density != rows)
        {
            density = rows;
            foreach (var container in Results.ItemsPanelRoot?.Children.OfType<ListViewItem>() ?? [])
                ShowDensity(container);
        }
        textSize = size;
        if (resize)
            Resize();
    }

    private void ShowDensity(ListViewItem container)
    {
        container.Height = RowHeight(appearance.TextScaleFactor);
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

    /// <summary>The window's size for whole rows at this density and text size; it keeps its centre and top.</summary>
    private void Resize()
    {
        double scale = DisplayScale;
        double text = appearance.TextScaleFactor;
        // The footer is one band tall enough for a two-line citation, whether one shows or not.
        FooterRow.MinHeight = FooterHeight(text);
        ApplySizeLimits(scale, text);
        var before = AppWindow.Position;
        var old = AppWindow.Size;
        var size = new SizeInt32(Pixels(LayoutTokens.PickerDesktopWidth * Zoom, scale), Pixels(ClientHeight(text) * Zoom, scale));
        if (AppWindow.ClientSize.Width != size.Width || AppWindow.ClientSize.Height != size.Height)
            AppWindow.ResizeClient(size);
        var now = AppWindow.Size;
        if (AppWindow.IsVisible && (old.Width != now.Width || old.Height != now.Height))
            AppWindow.Move(new PointInt32(before.X + (old.Width - now.Width) / 2, before.Y));
        var client = AppWindow.ClientSize;
        FitLayout(client.Width / scale, client.Height / scale);
        if (peekItem is not null)
            UpdatePeek();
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
