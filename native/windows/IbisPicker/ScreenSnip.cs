using System.Runtime.InteropServices;
using Windows.ApplicationModel.DataTransfer;
using Windows.Graphics.Imaging;
using Windows.Media.Ocr;
using Windows.Storage;
using Windows.Storage.Streams;
using Windows.System;

namespace IbisPicker;

internal static class ScreenSnip
{
    internal sealed class UnavailableException(string word) : Exception
    {
        internal string Word => word;
    }

    private static bool Identified()
    {
        try { return WindowsLoginItem.HasPackageIdentity(); }
        catch (System.ComponentModel.Win32Exception) { return false; }
    }

    // The result belongs to this launch, with no callback activation or clipboard handoff.
    internal static async Task<string[]?> ReadAsync(nint window, CancellationToken cancellation)
    {
        cancellation.ThrowIfCancellationRequested();
        if (!Identified())
            throw new UnavailableException("snipUnavailable");
        try
        {
            string id = Guid.NewGuid().ToString();
            var options = new LauncherOptions { TargetApplicationPackageFamilyName = "Microsoft.ScreenSketch_8wekyb3d8bbwe" };
            WinRT.Interop.InitializeWithWindow.Initialize(options, window);
            var uri = new Uri("ms-screenclip://capture/image?rectangle&api-version=1.2&user-agent=Ibis&x-request-correlation-id=" + id);
            var reply = await Launcher.LaunchUriForResultsAsync(uri, options).AsTask(cancellation);
            cancellation.ThrowIfCancellationRequested();
            if (reply.Status != LaunchUriStatus.Success)
                throw new InvalidDataException();
            string? token = SnipResult.Token(reply.Result, id);
            if (token is null)
                return null;
            var file = await SharedStorageAccessManager.RedeemTokenForFileAsync(token).AsTask(cancellation);
            using var stream = await file.OpenReadAsync().AsTask(cancellation);
            return await RecognizeAsync(stream, cancellation);
        }
        catch (Exception error) when (error is not UnavailableException && !cancellation.IsCancellationRequested)
        {
            throw new UnavailableException("snipUnavailable");
        }
    }

    internal static async Task<string[]> ReadCopiedAsync(CancellationToken cancellation)
    {
        try
        {
            uint sequence = GetClipboardSequenceNumber();
            var content = Clipboard.GetContent();
            if (!content.Contains(StandardDataFormats.Bitmap))
                return [];
            var reference = await content.GetBitmapAsync().AsTask(cancellation);
            using var stream = await reference.OpenReadAsync().AsTask(cancellation);
            var lines = await RecognizeAsync(stream, cancellation);
            return sequence == GetClipboardSequenceNumber() ? lines : [];
        }
        catch (Exception error) when (error is not UnavailableException && !cancellation.IsCancellationRequested)
        {
            throw new UnavailableException("ocrUnavailable");
        }
    }

    internal static async Task<string[]> RecognizeAsync(IRandomAccessStream stream, CancellationToken cancellation,
        Func<SoftwareBitmap, Task>? preview = null)
    {
        try
        {
            var recognizer = OcrEngine.TryCreateFromUserProfileLanguages();
            if (recognizer is null)
                throw new UnavailableException("ocrLanguage");
            if (stream.Size is 0 or > 64 * 1024 * 1024)
                throw new InvalidDataException();
            var decoder = await BitmapDecoder.CreateAsync(stream).AsTask(cancellation);
            if ((ulong)decoder.PixelWidth * decoder.PixelHeight is 0 or > 64_000_000)
                throw new InvalidDataException();
            double scale = (double)OcrEngine.MaxImageDimension / Math.Max(decoder.PixelWidth, decoder.PixelHeight);
            var transform = new BitmapTransform();
            if (scale < 1)
            {
                transform.ScaledWidth = Math.Max(1, (uint)(decoder.PixelWidth * scale));
                transform.ScaledHeight = Math.Max(1, (uint)(decoder.PixelHeight * scale));
            }
            using var bitmap = await decoder.GetSoftwareBitmapAsync(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Ignore,
                transform, preview is null ? ExifOrientationMode.IgnoreExifOrientation : ExifOrientationMode.RespectExifOrientation,
                ColorManagementMode.DoNotColorManage).AsTask(cancellation);
            var result = await recognizer.RecognizeAsync(bitmap).AsTask(cancellation);
            cancellation.ThrowIfCancellationRequested();
            if (preview is not null)
                await preview(bitmap);
            return [.. result.Lines.Select(line => line.Text)];
        }
        catch (Exception error) when (error is not UnavailableException && !cancellation.IsCancellationRequested)
        {
            throw new UnavailableException("ocrUnavailable");
        }
    }

    [DllImport("user32.dll", ExactSpelling = true)]
    internal static extern uint GetClipboardSequenceNumber();
}
