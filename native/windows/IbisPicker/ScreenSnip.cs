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
    private const uint MoveableMemory = 0x0002;
    private const uint ZeroInitialized = 0x0040;
    private static readonly uint ExcludeFromMonitor = RegisterClipboardFormatW("ExcludeClipboardContentFromMonitorProcessing");
    private static readonly uint IncludeInHistory = RegisterClipboardFormatW("CanIncludeInClipboardHistory");
    private static readonly uint UploadToCloud = RegisterClipboardFormatW("CanUploadToCloudClipboard");
    private static readonly TimeSpan WaitForSnip = TimeSpan.FromSeconds(30);
    private static readonly TimeSpan PollInterval = TimeSpan.FromMilliseconds(100);
    private static readonly TimeSpan ClipboardHandoff = TimeSpan.FromSeconds(1);

    /// <summary>Windows could not open its snipping overlay.</summary>
    internal sealed class UnavailableException : Exception;

    // Null means the snip never arrived. No lines means the image had no readable text.
    internal static async Task<string[]?> ReadAsync(nint window, CancellationToken cancellation)
    {
        uint before = GetClipboardSequenceNumber();
        string? earlierText = ReadText(window);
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
            throw new UnavailableException();
        }

        var elapsed = Stopwatch.StartNew();
        bool sawOverlay = false;
        TimeSpan? overlayLeft = null;
        bool cancelledAtPoll = false;
        while (elapsed.Elapsed < WaitForSnip && !cancelledAtPoll)
        {
            await Task.Delay(PollInterval);
            // Check for a published snip once more when the search is cancelled.
            cancelledAtPoll = cancellation.IsCancellationRequested;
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
                    break;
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
            if (bitmap is null || GetClipboardSequenceNumber() != sequence)
                continue;

            if (earlierText is not null)
                await RestoreTextAsync(window, sequence, earlierText);
            cancellation.ThrowIfCancellationRequested();
            return await RecognizeAsync(bitmap, cancellation);
        }
        cancellation.ThrowIfCancellationRequested();
        return null;
    }

    /// <summary>The screenshot on the clipboard, read only when the person asks. Null when there is none.</summary>
    internal static async Task<string[]?> ReadCopiedAsync(CancellationToken cancellation)
    {
        using var bitmap = await ReadBitmapAsync();
        return bitmap is null ? null : await RecognizeAsync(bitmap, cancellation);
    }

    private static string? ReadText(nint window)
    {
        if (ExcludeFromMonitor == 0 || IncludeInHistory == 0 || UploadToCloud == 0 || !OpenClipboard(window))
            return null;
        try
        {
            if (IsClipboardFormatAvailable(ExcludeFromMonitor) || HasOptOut(IncludeInHistory) || HasOptOut(UploadToCloud))
                return null;

            nint memory = GetClipboardData(UnicodeText);
            nuint bytes = memory == 0 ? 0 : GlobalSize(memory);
            if (bytes < sizeof(char) || bytes > int.MaxValue)
                return null;

            nint buffer = GlobalLock(memory);
            if (buffer == 0)
                return null;
            try
            {
                for (int offset = 0; offset <= (int)bytes - sizeof(char); offset += sizeof(char))
                    if (Marshal.ReadInt16(buffer, offset) == 0)
                        return Marshal.PtrToStringUni(buffer, offset / sizeof(char));
                return null;
            }
            finally
            {
                GlobalUnlock(memory);
            }
        }
        finally
        {
            CloseClipboard();
        }
    }

    private static bool HasOptOut(uint format)
    {
        if (!IsClipboardFormatAvailable(format))
            return false;

        nint memory = GetClipboardData(format);
        if (memory == 0 || GlobalSize(memory) < sizeof(uint))
            return true;

        nint buffer = GlobalLock(memory);
        if (buffer == 0)
            return true;
        try
        {
            return Marshal.ReadInt32(buffer) == 0;
        }
        finally
        {
            GlobalUnlock(memory);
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

    // The engine picks the search from these lines.
    private static async Task<string[]> RecognizeAsync(SoftwareBitmap bitmap, CancellationToken cancellation)
    {
        try
        {
            var recognizer = OcrEngine.TryCreateFromUserProfileLanguages();
            if (recognizer is null)
                return [];

            var result = await recognizer.RecognizeAsync(bitmap);
            cancellation.ThrowIfCancellationRequested();
            return [.. result.Lines.Select(line => line.Text)];
        }
        catch (Exception error) when (IsClipboardError(error))
        {
            return [];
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

    private static async Task RestoreTextAsync(nint window, uint sequence, string text)
    {
        char[] utf16 = (text + '\0').ToCharArray();
        nint memory = GlobalAlloc(MoveableMemory, (nuint)utf16.Length * sizeof(char));
        nint history = GlobalAlloc(MoveableMemory | ZeroInitialized, sizeof(uint));
        nint cloud = GlobalAlloc(MoveableMemory | ZeroInitialized, sizeof(uint));
        try
        {
            if (memory == 0 || history == 0 || cloud == 0)
                return;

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
                if (OpenClipboard(window))
                {
                    try
                    {
                        // Hold the clipboard across the check and replacement.
                        if (GetClipboardSequenceNumber() == sequence && EmptyClipboard() &&
                            TransferClipboardData(IncludeInHistory, ref history) &&
                            TransferClipboardData(UploadToCloud, ref cloud))
                            TransferClipboardData(UnicodeText, ref memory);
                    }
                    finally
                    {
                        CloseClipboard();
                    }
                    return;
                }
                await Task.Delay(PollInterval);
            }
        }
        finally
        {
            if (memory != 0)
                GlobalFree(memory);
            if (history != 0)
                GlobalFree(history);
            if (cloud != 0)
                GlobalFree(cloud);
        }
    }

    private static bool TransferClipboardData(uint format, ref nint memory)
    {
        if (SetClipboardData(format, memory) == 0)
            return false;
        memory = 0; // Windows owns it now.
        return true;
    }

    [DllImport("user32.dll", ExactSpelling = true)]
    internal static extern uint GetClipboardSequenceNumber();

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

    [DllImport("user32.dll", ExactSpelling = true, CharSet = CharSet.Unicode)]
    private static extern uint RegisterClipboardFormatW(string format);

    [DllImport("user32.dll", ExactSpelling = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool IsClipboardFormatAvailable(uint format);

    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern nint GetClipboardData(uint format);

    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern nint SetClipboardData(uint format, nint memory);

    [DllImport("kernel32.dll", ExactSpelling = true)]
    private static extern nint GlobalAlloc(uint flags, nuint bytes);

    [DllImport("kernel32.dll", ExactSpelling = true)]
    private static extern nint GlobalLock(nint memory);

    [DllImport("kernel32.dll", ExactSpelling = true)]
    private static extern nuint GlobalSize(nint memory);

    [DllImport("kernel32.dll", ExactSpelling = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool GlobalUnlock(nint memory);

    [DllImport("kernel32.dll", ExactSpelling = true)]
    private static extern nint GlobalFree(nint memory);
}
