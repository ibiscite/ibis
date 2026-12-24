using System.Runtime.InteropServices;
using Windows.ApplicationModel.DataTransfer;

namespace IbisPicker;

/// <summary>The one place that writes the clipboard, but for the engine's own paste.</summary>
internal static class Copying
{
    /// <summary>False when it was not copied: another program held the clipboard all the while.</summary>
    internal static bool Put(string text, string? html = null, string? rtf = null) =>
        Put(data => Fill(data, text, html, rtf));

    internal static void Fill(DataPackage data, string text, string? html, string? rtf)
    {
        data.SetText(text);
        if (html is not null)
            data.SetHtmlFormat(HtmlFormatHelper.CreateHtmlFormat(html));
        if (rtf is not null)
            data.SetRtf(rtf);
    }

    internal static bool Put(Action<DataPackage> fill)
    {
        // A clipboard manager reads each copy for a moment, and Windows then refuses the next one.
        for (int attempt = 0; ; attempt++)
        {
            try
            {
                var data = new DataPackage();
                fill(data);
                Clipboard.SetContent(data);
                break;
            }
            catch (Exception error) when (error is COMException or UnauthorizedAccessException)
            {
                if (attempt == 4)
                    return false;
                Thread.Sleep(25);
            }
        }
        // Keeps it there after Ibis quits. It is copied already, so a refusal here is no failure.
        try { Clipboard.Flush(); }
        catch (Exception error) when (error is COMException or UnauthorizedAccessException) { }
        return true;
    }
}
