namespace IbisPicker;

internal static class PreviewScale
{
    internal const double DipPerMillipoint = 4d / 3000;

    // The renderer's scale is pixels per 1,000 points. Page sizes are in millipoints.
    internal static double DipPerPixel(uint scale) => 1_000_000 * DipPerMillipoint / scale;
}
