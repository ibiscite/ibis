using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

namespace IbisPicker;

/// Opens a local PDF at a page in the person's PDF app, when that app takes a
/// page on its command line. Returns false for any other app, so the caller
/// opens the file the ordinary way.
internal static class PdfPageOpener
{
    public static bool Open(Uri file, ulong page)
    {
        if (DefaultApp(".pdf") is not { } program)
            return false;
        var path = file.LocalPath;
        var arguments = Path.GetFileName(program).ToLowerInvariant() switch
        {
            // Browsers read the page from the link, as their PDF viewers do.
            "msedge.exe" or "chrome.exe" or "firefox.exe" or "brave.exe" => Quote($"{file.AbsoluteUri}#page={page}"),
            "acrobat.exe" or "acrord32.exe" => $"/A {Quote($"page={page}")} {Quote(path)}",
            "sumatrapdf.exe" => $"-page {page} {Quote(path)}",
            _ => null,
        };
        if (arguments is null)
            return false;
        try
        {
            using var process = Process.Start(new ProcessStartInfo(program, arguments) { UseShellExecute = false });
            return process is not null;
        }
        catch (System.ComponentModel.Win32Exception)
        {
            return false;
        }
    }

    private static string Quote(string value) => $"\"{value.Replace("\"", "\\\"")}\"";

    private static string? DefaultApp(string extension)
    {
        const uint executable = 2; // ASSOCSTR_EXECUTABLE
        const uint verify = 0x40; // ASSOCF_VERIFY
        uint length = 0;
        if (AssocQueryString(verify, executable, extension, null, null, ref length) != 1 || length == 0)
            return null;
        var buffer = new StringBuilder((int)length);
        return AssocQueryString(verify, executable, extension, null, buffer, ref length) == 0
            && File.Exists(buffer.ToString()) ? buffer.ToString() : null;
    }

    [DllImport("shlwapi.dll", CharSet = CharSet.Unicode, ExactSpelling = true, EntryPoint = "AssocQueryStringW")]
    private static extern int AssocQueryString(uint flags, uint str, string assoc, string? extra,
        StringBuilder? output, ref uint length);
}
