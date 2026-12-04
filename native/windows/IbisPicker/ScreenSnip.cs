using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;
using Windows.ApplicationModel.DataTransfer;
using Windows.Graphics.Imaging;
using Windows.Media.Ocr;

namespace IbisPicker;

internal static class ScreenSnip
{
    private const uint UnicodeText = 13;
    private static readonly TimeSpan WaitForSnip = TimeSpan.FromSeconds(30);
    private static readonly TimeSpan PollInterval = TimeSpan.FromMilliseconds(100);
    private static readonly TimeSpan ClipboardHandoff = TimeSpan.FromSeconds(1);

    // Null means the snip never arrived. An empty query means the image had no readable text.
    internal static async Task<string?> ReadAsync(nint window, CancellationToken cancellation)
    {
        uint before = GetClipboardSequenceNumber();
        string? earlierText = await ReadTextAsync();
        if (GetClipboardSequenceNumber() != before)
        {
            earlierText = null;
            before = GetClipboardSequenceNumber();
        }

        cancellation.ThrowIfCancellationRequested();
        try
        {
            using var overlay = Process.Start(new ProcessStartInfo("ms-screenclip:") { UseShellExecute = true });
        }
        catch (Win32Exception)
        {
            return null;
        }

        var elapsed = Stopwatch.StartNew();
        bool sawOverlay = false;
        TimeSpan? overlayLeft = null;
        while (elapsed.Elapsed < WaitForSnip)
        {
            await Task.Delay(PollInterval, cancellation);
            // The overlay can close shortly before Windows publishes its image.
            if (IsSnippingWindow(GetForegroundWindow()))
            {
                sawOverlay = true;
                overlayLeft = null;
            }
            else if (sawOverlay)
            {
                overlayLeft ??= elapsed.Elapsed;
                if (elapsed.Elapsed - overlayLeft >= ClipboardHandoff)
                    return null;
            }

            uint sequence = GetClipboardSequenceNumber();
            if (sequence == before)
                continue;

            string? publisher = WindowProcessName(GetClipboardOwner());
            // Windows 10 publishes the overlay's bitmap through its clipboard service.
            // Accept that handoff only just after an overlay we saw close.
            if (!IsSnippingProcess(publisher) && !(overlayLeft.HasValue && publisher == "svchost"))
                continue;

            using var bitmap = await ReadBitmapAsync();
            cancellation.ThrowIfCancellationRequested();
            uint afterRead = GetClipboardSequenceNumber();
            if (bitmap is null || sequence != afterRead)
                continue;

            if (earlierText is not null)
                await RestoreTextAsync(window, afterRead, earlierText, cancellation);
            return await RecognizeAsync(bitmap, cancellation);
        }
        return null;
    }

    private static async Task<string?> ReadTextAsync()
    {
        try
        {
            var content = Clipboard.GetContent();
            return content.Contains(StandardDataFormats.Text) ? await content.GetTextAsync() : null;
        }
        catch (Exception error) when (IsClipboardError(error))
        {
            return null;
        }
    }

    private static async Task<SoftwareBitmap?> ReadBitmapAsync()
    {
        try
        {
            var content = Clipboard.GetContent();
            if (!content.Contains(StandardDataFormats.Bitmap))
                return null;

            var reference = await content.GetBitmapAsync();
            using var stream = await reference.OpenReadAsync();
            var decoder = await BitmapDecoder.CreateAsync(stream);
            double scale = (double)OcrEngine.MaxImageDimension / Math.Max(decoder.PixelWidth, decoder.PixelHeight);
            var transform = new BitmapTransform();
            if (scale < 1)
            {
                transform.ScaledWidth = Math.Max(1, (uint)(decoder.PixelWidth * scale));
                transform.ScaledHeight = Math.Max(1, (uint)(decoder.PixelHeight * scale));
            }
            return await decoder.GetSoftwareBitmapAsync(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Ignore,
                transform, ExifOrientationMode.IgnoreExifOrientation, ColorManagementMode.DoNotColorManage);
        }
        catch (Exception error) when (IsClipboardError(error))
        {
            return null;
        }
    }

    private static async Task<string> RecognizeAsync(SoftwareBitmap bitmap, CancellationToken cancellation)
    {
        try
        {
            var recognizer = OcrEngine.TryCreateFromUserProfileLanguages();
            if (recognizer is null)
                return "";

            var result = await recognizer.RecognizeAsync(bitmap);
            cancellation.ThrowIfCancellationRequested();
            return ScreenQuery.FromText(string.Join('\n', result.Lines.Select(line => line.Text)));
        }
        catch (Exception error) when (IsClipboardError(error))
        {
            return "";
        }
    }

    private static bool IsClipboardError(Exception error) =>
        error is COMException or IOException or UnauthorizedAccessException or ArgumentException;

    internal static bool IsSnippingWindow(nint window) => IsSnippingProcess(WindowProcessName(window));

    private static bool IsSnippingProcess(string? name) =>
        string.Equals(name, "ScreenClippingHost", StringComparison.OrdinalIgnoreCase) ||
        string.Equals(name, "SnippingTool", StringComparison.OrdinalIgnoreCase) ||
        string.Equals(name, "ScreenSketch", StringComparison.OrdinalIgnoreCase);

    private static string? WindowProcessName(nint window)
    {
        if (window == 0 || GetWindowThreadProcessId(window, out uint id) == 0)
            return null;

        try
        {
            using var owner = Process.GetProcessById((int)id);
            return owner.ProcessName;
        }
        catch (Exception error) when (error is ArgumentException or InvalidOperationException or Win32Exception)
        {
            return null;
        }
    }

    private static async Task RestoreTextAsync(nint window, uint sequence, string text, CancellationToken cancellation)
    {
        char[] utf16 = (text + '\0').ToCharArray();
        nint memory = GlobalAlloc(2, (nuint)utf16.Length * sizeof(char)); // GMEM_MOVEABLE
        if (memory == 0)
            return;
        try
        {
            nint buffer = GlobalLock(memory);
            if (buffer == 0)
                return;
            try
            {
                Marshal.Copy(utf16, 0, buffer, utf16.Length);
            }
            finally
            {
                GlobalUnlock(memory);
            }

            for (int attempt = 0; attempt < 5; attempt++)
            {
                cancellation.ThrowIfCancellationRequested();
                if (OpenClipboard(window))
                {
                    try
                    {
                        // Hold the clipboard across the check and replacement.
                        if (GetClipboardSequenceNumber() == sequence && EmptyClipboard() &&
                            SetClipboardData(UnicodeText, memory) != 0)
                            memory = 0; // Windows owns it now.
                    }
                    finally
                    {
                        CloseClipboard();
                    }
                    return;
                }
                await Task.Delay(PollInterval, cancellation);
            }
        }
        finally
        {
            if (memory != 0)
                GlobalFree(memory);
        }
    }

    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern uint GetClipboardSequenceNumber();

    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern nint GetClipboardOwner();

    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern nint GetForegroundWindow();

    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern uint GetWindowThreadProcessId(nint window, out uint process);

    [DllImport("user32.dll", ExactSpelling = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool OpenClipboard(nint window);

    [DllImport("user32.dll", ExactSpelling = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool CloseClipboard();

    [DllImport("user32.dll", ExactSpelling = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool EmptyClipboard();

    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern nint SetClipboardData(uint format, nint memory);

    [DllImport("kernel32.dll", ExactSpelling = true)]
    private static extern nint GlobalAlloc(uint flags, nuint bytes);

    [DllImport("kernel32.dll", ExactSpelling = true)]
    private static extern nint GlobalLock(nint memory);

    [DllImport("kernel32.dll", ExactSpelling = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool GlobalUnlock(nint memory);

    [DllImport("kernel32.dll", ExactSpelling = true)]
    private static extern nint GlobalFree(nint memory);
}
