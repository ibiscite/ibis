namespace IbisPicker;

internal sealed class PreviewScale
{
    internal const double DipPerMillipoint = 4d / 3000;

    private float? fittedZoom;
    internal bool FitsWidth => fittedZoom.HasValue;

    internal float FitWidth(double available, double pageWidth)
    {
        float factor = (float)Math.Clamp(available / pageWidth, 0.25, 4);
        fittedZoom = factor;
        return factor;
    }

    internal void ManualZoom() => fittedZoom = null;

    internal void ObserveZoom(float factor)
    {
        if (fittedZoom is { } fitted && Math.Abs(factor - fitted) > 0.0001f)
            ManualZoom();
    }

    // The renderer's scale is pixels per 1,000 points. Page sizes are in millipoints.
    internal static double DipPerPixel(uint scale) => 1_000_000 * DipPerMillipoint / scale;
}
