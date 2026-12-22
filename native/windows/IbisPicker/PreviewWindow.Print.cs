using System.ComponentModel;
using System.Runtime.InteropServices;
using Microsoft.UI.Xaml.Controls;
using Windows.Data.Pdf;
using Windows.Graphics.Imaging;
using Windows.Storage.Streams;
using Windows.UI;

namespace IbisPicker;

public sealed partial class PreviewWindow
{
    private readonly AppBarButton print;
    private bool printing;

    private async Task Print()
    {
        if (printing || dialogOpen)
            return;
        printing = true;
        UpdateActions();
        try { await RunAction("print"); }
        finally
        {
            printing = false;
            if (!lifetime.IsCancellationRequested)
                UpdateActions();
        }
    }

    private async Task PrintFile(string path, string? name, uint count)
    {
        var token = lifetime.Token;
        try
        {
            await WindowsPdfPrint.Run(WinRT.Interop.WindowNative.GetWindowHandle(this),
                path, name ?? Word("preview-window"), count, token);
        }
        catch (OperationCanceledException) { }
        catch (Exception error) when (error is COMException or IOException or Win32Exception
            or UnauthorizedAccessException or ArgumentException)
        {
            if (!token.IsCancellationRequested)
                ShowProblem(Word("requestFailed"));
        }
    }
}

internal static class WindowsPdfPrint
{
    private const uint PageNumbers = 0x00000002;
    private const uint PrintToFile = 0x00000020;
    private const uint ReturnDc = 0x00000100;
    private const uint NoSelection = 0x00000004;
    private const uint NoCurrentPage = 0x00800000;
    private const uint DriverCopies = 0x00040000;
    private const uint PrintAction = 1;
    private const int MaxRanges = 32;

    internal static async Task Run(nint owner, string path, string name, uint count, CancellationToken token)
    {
        // Keep the exact staged revision open from the dialog through spooling.
        using var file = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read | FileShare.Delete);
        using var stream = file.AsRandomAccessStream();
        var pdf = await PdfDocument.LoadFromStreamAsync(stream).AsTask(token);
        if (pdf.PageCount != count || count == 0)
            throw new InvalidDataException();

        token.ThrowIfCancellationRequested();
        var dialog = new PrintDialog
        {
            Size = (uint)Marshal.SizeOf<PrintDialog>(),
            Owner = owner,
            Flags = ReturnDc | NoSelection | NoCurrentPage | DriverCopies,
            MaxRanges = MaxRanges,
            Ranges = Marshal.AllocHGlobal(MaxRanges * 2 * sizeof(uint)),
            MinPage = 1,
            MaxPage = count,
            Copies = 1,
            StartPage = uint.MaxValue,
        };
        try
        {
            int result = PrintDlgExW(ref dialog);
            if (result != 0)
                throw new Win32Exception(result);
            if (dialog.ResultAction != PrintAction)
                return;

            var ranges = new List<(uint From, uint To)>();
            if ((dialog.Flags & PageNumbers) != 0)
            {
                if (dialog.RangeCount > MaxRanges)
                    throw new InvalidDataException();
                for (int index = 0; index < dialog.RangeCount; index++)
                {
                    int offset = index * 2 * sizeof(uint);
                    uint from = (uint)Marshal.ReadInt32(dialog.Ranges, offset);
                    uint to = (uint)Marshal.ReadInt32(dialog.Ranges, offset + sizeof(uint));
                    if (from == 0 || to < from || to > count)
                        throw new InvalidDataException();
                    ranges.Add((from, to));
                }
            }
            else
                ranges.Add((1, count));

            nint dc = dialog.Dc;
            bool printToFile = (dialog.Flags & PrintToFile) != 0;
            await Task.Run(() => Spool(dc, pdf, name, printToFile, ranges, token), token);
        }
        finally
        {
            if (dialog.Dc != 0)
                DeleteDC(dialog.Dc);
            if (dialog.DevMode != 0)
                GlobalFree(dialog.DevMode);
            if (dialog.DevNames != 0)
                GlobalFree(dialog.DevNames);
            Marshal.FreeHGlobal(dialog.Ranges);
        }
    }

    private static void Spool(nint dc, PdfDocument pdf, string name, bool printToFile,
        List<(uint From, uint To)> ranges, CancellationToken token)
    {
        int width = GetDeviceCaps(dc, 8); // HORZRES
        int height = GetDeviceCaps(dc, 10); // VERTRES
        int dpiX = GetDeviceCaps(dc, 88); // LOGPIXELSX
        int dpiY = GetDeviceCaps(dc, 90); // LOGPIXELSY
        if (width <= 0 || height <= 0 || dpiX <= 0 || dpiY <= 0 || ranges.Count == 0)
            throw new IOException();

        var info = new DocumentInfo
        {
            Size = Marshal.SizeOf<DocumentInfo>(),
            Name = name,
            Output = printToFile ? "FILE:" : null,
        };
        token.ThrowIfCancellationRequested();
        if (StartDocW(dc, ref info) <= 0)
        {
            // The printer can show its own save dialog after Print was accepted.
            int error = Marshal.GetLastWin32Error();
            if (error is 63 or 1223) // ERROR_PRINT_CANCELLED or ERROR_CANCELLED
                return;
            throw new Win32Exception(error);
        }
        bool completed = false;
        try
        {
            foreach (var (from, to) in ranges)
            {
                for (uint index = from - 1; index < to; index++)
                {
                    token.ThrowIfCancellationRequested();
                    using var page = pdf.GetPage(index);
                    double fit = Math.Min(width / (page.Size.Width * dpiX), height / (page.Size.Height * dpiY));
                    int targetWidth = Math.Clamp((int)Math.Round(page.Size.Width * dpiX * fit), 1, width);
                    int targetHeight = Math.Clamp((int)Math.Round(page.Size.Height * dpiY * fit), 1, height);

                    // Limit memory to one raster page at a time, even for oversized paper.
                    double rasterScale = Math.Min(fit * 300, 4096 / Math.Max(page.Size.Width, page.Size.Height));
                    using var image = new InMemoryRandomAccessStream();
                    var options = new PdfPageRenderOptions
                    {
                        DestinationWidth = (uint)Math.Max(1, Math.Round(page.Size.Width * rasterScale)),
                        DestinationHeight = (uint)Math.Max(1, Math.Round(page.Size.Height * rasterScale)),
                        BackgroundColor = Colors.White,
                    };
                    // Keep GDI operations on the same worker thread for the entire job.
                    page.RenderToStreamAsync(image, options).AsTask(token).GetAwaiter().GetResult();
                    image.Seek(0);
                    var decoder = BitmapDecoder.CreateAsync(image).AsTask(token).GetAwaiter().GetResult();
                    var pixels = decoder.GetPixelDataAsync(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Ignore,
                        new BitmapTransform(), ExifOrientationMode.IgnoreExifOrientation,
                        ColorManagementMode.ColorManageToSRgb).AsTask(token).GetAwaiter().GetResult().DetachPixelData();
                    var bitmap = new BitmapHeader
                    {
                        Size = (uint)Marshal.SizeOf<BitmapHeader>(),
                        Width = (int)decoder.PixelWidth,
                        Height = -(int)decoder.PixelHeight,
                        Planes = 1,
                        Bits = 32,
                    };
                    if (StartPage(dc) <= 0 ||
                        StretchDIBits(dc, (width - targetWidth) / 2, (height - targetHeight) / 2,
                            targetWidth, targetHeight, 0, 0, bitmap.Width, -bitmap.Height,
                            pixels, ref bitmap, 0, 0x00CC0020) <= 0 || // DIB_RGB_COLORS, SRCCOPY
                        EndPage(dc) <= 0)
                        throw new IOException();
                }
            }
            token.ThrowIfCancellationRequested();
            completed = EndDoc(dc) > 0;
            if (!completed)
                throw new IOException();
        }
        finally
        {
            if (!completed)
                AbortDoc(dc);
        }
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct PrintDialog
    {
        public uint Size;
        public nint Owner, DevMode, DevNames, Dc;
        public uint Flags, Flags2, Exclusions, RangeCount, MaxRanges;
        public nint Ranges;
        public uint MinPage, MaxPage, Copies;
        public nint Instance, Template, Callback;
        public uint PropertyPageCount;
        public nint PropertyPages;
        public uint StartPage, ResultAction;
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct DocumentInfo
    {
        public int Size;
        public string? Name, Output, DataType;
        public uint Flags;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct BitmapHeader
    {
        public uint Size;
        public int Width, Height;
        public ushort Planes, Bits;
        public uint Compression, ImageSize;
        public int XPelsPerMeter, YPelsPerMeter;
        public uint ColorsUsed, ColorsImportant;
    }

    [DllImport("comdlg32.dll", ExactSpelling = true)]
    private static extern int PrintDlgExW(ref PrintDialog dialog);
    [DllImport("kernel32.dll")]
    private static extern nint GlobalFree(nint handle);
    [DllImport("gdi32.dll")]
    private static extern bool DeleteDC(nint dc);
    [DllImport("gdi32.dll")]
    private static extern int GetDeviceCaps(nint dc, int index);
    [DllImport("gdi32.dll", ExactSpelling = true, SetLastError = true)]
    private static extern int StartDocW(nint dc, ref DocumentInfo info);
    [DllImport("gdi32.dll")]
    private static extern int StartPage(nint dc);
    [DllImport("gdi32.dll")]
    private static extern int EndPage(nint dc);
    [DllImport("gdi32.dll")]
    private static extern int EndDoc(nint dc);
    [DllImport("gdi32.dll")]
    private static extern int AbortDoc(nint dc);
    [DllImport("gdi32.dll")]
    private static extern int StretchDIBits(nint dc, int x, int y, int width, int height,
        int sourceX, int sourceY, int sourceWidth, int sourceHeight, byte[] bits,
        ref BitmapHeader bitmap, uint usage, uint operation);
}
