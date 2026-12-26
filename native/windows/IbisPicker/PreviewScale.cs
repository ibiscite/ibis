namespace IbisPicker;

internal sealed class PreviewScale
{
    internal const double DipPerMillipoint = 4d / 3000;

    private float fittedZoom = 1;

    /// <summary>The page follows the width of its window until the person zooms.</summary>
    internal bool FitsWidth { get; private set; } = true;

    /// <summary>The fitted size was asked for and the window has not shown it yet.</summary>
    internal bool Arriving { get; private set; }

    internal float FitWidth(double viewport, double pageWidth)
    {
        double width = Math.Min(viewport - 2 * LayoutTokens.ReaderPageMargin, LayoutTokens.ReaderPageMax);
        fittedZoom = (float)Math.Clamp(width / pageWidth, 0.25, 4);
        FitsWidth = Arriving = true;
        return fittedZoom;
    }

    internal void ManualZoom() => FitsWidth = Arriving = false;

    /// <summary>A size the window passes on its way to the fitted one is nobody's zoom.</summary>
    internal void ObserveZoom(float factor, bool settled)
    {
        if (Math.Abs(factor - fittedZoom) <= 0.0001f)
            Arriving = false;
        else if (!Arriving)
            ManualZoom();
        else if (settled)
            Arriving = false;
    }

    // The renderer's scale is pixels per 1,000 points. Page sizes are in millipoints.
    internal static double DipPerPixel(uint scale) => 1_000_000 * DipPerMillipoint / scale;
}
