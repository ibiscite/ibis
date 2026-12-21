using System.ComponentModel;
using System.Runtime.InteropServices;
using Windows.Data.Pdf;
using Windows.Graphics.Imaging;
using Windows.Storage;
using Windows.Storage.Streams;

namespace IbisPicker;

public sealed partial class PreviewWindow
{
    private async Task PrintAsync(string path)
    {
        var token = lifetime.Token;
        var file = await StorageFile.GetFileFromPathAsync(path).AsTask(token);
        var pdf = await PdfDocument.LoadFromFileAsync(file).AsTask(token);
        token.ThrowIfCancellationRequested();
        if (pdf.PageCount == 0)
            throw new InvalidOperationException();

        using var job = new ReaderPrintJob(WinRT.Interop.WindowNative.GetWindowHandle(this), pdf.PageCount);
        if (job.Accepted)
            await Task.Run(() => job.Print(pdf, token), token);
    }

    private sealed class ReaderPrintJob : IDisposable
    {
        private const uint PageNumbers = 0x00000002;
        private const uint NoSelection = 0x00000004;
        private const uint ReturnDc = 0x00000100;
        private const uint DriverCopiesAndCollation = 0x00040000;
        private const uint DisablePrintToFile = 0x00080000;
        private const uint NoCurrentPage = 0x00800000;
        private const uint PrintAction = 1;
        private const int MaximumRanges = 32;
        private const int RangeBytes = 2 * sizeof(int);
        private const int ErrorCancelled = 1223;
        private const int SpoolUserAbort = -3;
        private const int PrintableWidth = 8, PrintableHeight = 10;
        private const int PrinterDpiX = 88, PrinterDpiY = 90;
        private const int RasterDpi = 240, MaximumRasterSide = 3072;
        private const uint SourceCopy = 0x00CC0020;

        private PrintDialog dialog;
        internal bool Accepted => dialog.Action == PrintAction;

        internal ReaderPrintJob(nint owner, uint pageCount)
        {
            dialog = new PrintDialog
            {
                Size = (uint)Marshal.SizeOf<PrintDialog>(),
                Owner = owner,
                Flags = NoSelection | ReturnDc | DriverCopiesAndCollation | DisablePrintToFile | NoCurrentPage,
                MaximumRanges = MaximumRanges,
                Ranges = Marshal.AllocHGlobal(MaximumRanges * RangeBytes),
                FirstPage = 1,
                LastPage = pageCount,
                Copies = 1,
                StartPage = uint.MaxValue,
            };

            try
            {
                Marshal.ThrowExceptionForHR(PrintDlgExW(ref dialog));
            }
            catch
            {
                Dispose();
                throw;
            }
        }

        private (uint First, uint Last)[] SelectedRanges()
        {
            if ((dialog.Flags & PageNumbers) == 0)
                return [(1, dialog.LastPage)];
            if (dialog.RangeCount is 0 or > MaximumRanges)
                throw new InvalidOperationException();

            var ranges = new (uint First, uint Last)[dialog.RangeCount];
            for (int i = 0; i < ranges.Length; i++)
            {
                uint first = (uint)Marshal.ReadInt32(dialog.Ranges, i * RangeBytes);
                uint last = (uint)Marshal.ReadInt32(dialog.Ranges, i * RangeBytes + sizeof(int));
                if (first == 0 || last < first || last > dialog.LastPage)
                    throw new InvalidOperationException();
                ranges[i] = (first, last);
            }
            return ranges;
        }

        internal async Task Print(PdfDocument pdf, CancellationToken token)
        {
            var ranges = SelectedRanges();
            var dc = dialog.Dc;
            int width = GetDeviceCaps(dc, PrintableWidth), height = GetDeviceCaps(dc, PrintableHeight);
            int dpiX = GetDeviceCaps(dc, PrinterDpiX), dpiY = GetDeviceCaps(dc, PrinterDpiY);
            if (width <= 0 || height <= 0 || dpiX <= 0 || dpiY <= 0)
                throw new InvalidOperationException();

            token.ThrowIfCancellationRequested();
            var job = new DocInfo { Size = Marshal.SizeOf<DocInfo>(), Name = Word("preview-window") };
            int started = StartDocW(dc, ref job);
            if (started <= 0)
            {
                int error = Marshal.GetLastWin32Error();
                if (started == SpoolUserAbort || error == ErrorCancelled)
                    return;
                throw new Win32Exception(error);
            }

            bool finished = false;
            try
            {
                foreach (var (first, last) in ranges)
                {
                    for (uint index = first - 1; index < last; index++)
                    {
                        token.ThrowIfCancellationRequested();
                        using var page = pdf.GetPage(index);
                        await PrintPage(page, width, height, dpiX, dpiY, token).ConfigureAwait(false);
                    }
                }

                token.ThrowIfCancellationRequested();
                Check(EndDoc(dc));
                finished = true;
            }
            catch (Win32Exception error) when (error.NativeErrorCode == ErrorCancelled) { }
            finally
            {
                if (!finished)
                    AbortDoc(dc);
            }
        }

        private async Task PrintPage(PdfPage page, int width, int height, int dpiX, int dpiY, CancellationToken token)
        {
            double scale = Math.Min(width / (dpiX * page.Size.Width), height / (dpiY * page.Size.Height));
            double inchesWidth = page.Size.Width * scale, inchesHeight = page.Size.Height * scale;
            int targetWidth = Math.Clamp((int)Math.Round(inchesWidth * dpiX), 1, width);
            int targetHeight = Math.Clamp((int)Math.Round(inchesHeight * dpiY), 1, height);
            double rasterDpi = Math.Min(RasterDpi, MaximumRasterSide / Math.Max(inchesWidth, inchesHeight));

            using var stream = new InMemoryRandomAccessStream();
            await page.RenderToStreamAsync(stream, new PdfPageRenderOptions
            {
                DestinationWidth = (uint)Math.Max(1, Math.Round(inchesWidth * rasterDpi)),
                DestinationHeight = (uint)Math.Max(1, Math.Round(inchesHeight * rasterDpi)),
                BitmapEncoderId = BitmapEncoder.BmpEncoderId,
                IsIgnoringHighContrast = true,
            }).AsTask(token).ConfigureAwait(false);
            stream.Seek(0);
            var decoder = await BitmapDecoder.CreateAsync(stream).AsTask(token).ConfigureAwait(false);
            var decoded = await decoder.GetPixelDataAsync(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Ignore,
                new BitmapTransform(), ExifOrientationMode.IgnoreExifOrientation, ColorManagementMode.DoNotColorManage)
                .AsTask(token).ConfigureAwait(false);

            token.ThrowIfCancellationRequested();
            var bitmap = new BitmapHeader
            {
                Size = (uint)Marshal.SizeOf<BitmapHeader>(),
                Width = (int)decoder.PixelWidth,
                Height = -(int)decoder.PixelHeight, // WIC returns top-down rows.
                Planes = 1,
                BitCount = 32,
            };
            var dc = dialog.Dc;
            Check(StartPage(dc));
            Check(StretchDIBits(dc, (width - targetWidth) / 2, (height - targetHeight) / 2,
                targetWidth, targetHeight, 0, 0, bitmap.Width, -bitmap.Height,
                decoded.DetachPixelData(), ref bitmap, 0, SourceCopy));
            Check(EndPage(dc));
        }

        private static void Check(int result)
        {
            if (result <= 0)
                throw new Win32Exception(result == SpoolUserAbort ? ErrorCancelled : Marshal.GetLastWin32Error());
        }

        public void Dispose()
        {
            if (dialog.Dc != 0)
                DeleteDC(dialog.Dc);
            if (dialog.DevMode != 0)
                GlobalFree(dialog.DevMode);
            if (dialog.DevNames != 0)
                GlobalFree(dialog.DevNames);
            Marshal.FreeHGlobal(dialog.Ranges);
            dialog = default;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct PrintDialog
        {
            internal uint Size;
            internal nint Owner, DevMode, DevNames, Dc;
            internal uint Flags, Flags2, ExclusionFlags, RangeCount, MaximumRanges;
            internal nint Ranges;
            internal uint FirstPage, LastPage, Copies;
            internal nint Instance, Template, Callback;
            internal uint PropertyPageCount;
            internal nint PropertyPages;
            internal uint StartPage, Action;
        }

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        private struct DocInfo
        {
            internal int Size;
            internal string Name;
            internal string? Output, DataType;
            internal uint Type;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct BitmapHeader
        {
            internal uint Size;
            internal int Width, Height;
            internal ushort Planes, BitCount;
            internal uint Compression, ImageSize;
            internal int PixelsPerMeterX, PixelsPerMeterY;
            internal uint ColorsUsed, ColorsImportant;
        }

        [DllImport("comdlg32.dll", ExactSpelling = true)]
        private static extern int PrintDlgExW(ref PrintDialog dialog);

        [DllImport("kernel32.dll", ExactSpelling = true)]
        private static extern nint GlobalFree(nint memory);

        [DllImport("gdi32.dll", ExactSpelling = true)]
        private static extern int DeleteDC(nint dc);

        [DllImport("gdi32.dll", ExactSpelling = true)]
        private static extern int GetDeviceCaps(nint dc, int index);

        [DllImport("gdi32.dll", ExactSpelling = true, SetLastError = true)]
        private static extern int StartDocW(nint dc, ref DocInfo info);

        [DllImport("gdi32.dll", ExactSpelling = true, SetLastError = true)]
        private static extern int StartPage(nint dc);

        [DllImport("gdi32.dll", ExactSpelling = true, SetLastError = true)]
        private static extern int EndPage(nint dc);

        [DllImport("gdi32.dll", ExactSpelling = true, SetLastError = true)]
        private static extern int EndDoc(nint dc);

        [DllImport("gdi32.dll", ExactSpelling = true)]
        private static extern int AbortDoc(nint dc);

        [DllImport("gdi32.dll", ExactSpelling = true, SetLastError = true)]
        private static extern int StretchDIBits(nint dc, int x, int y, int width, int height,
            int sourceX, int sourceY, int sourceWidth, int sourceHeight, byte[] pixels,
            ref BitmapHeader bitmap, uint usage, uint operation);
    }
}
