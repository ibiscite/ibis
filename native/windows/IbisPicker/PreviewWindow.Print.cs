using Microsoft.UI.Xaml.Controls;
using System.Drawing.Printing;
using Windows.Data.Pdf;
using Windows.Graphics.Imaging;
using Windows.Storage;
using Windows.Storage.Streams;
using Forms = System.Windows.Forms;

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

    private sealed record PrintOwner(nint Handle) : Forms.IWin32Window;

    private async Task PrintAsync(string path)
    {
        var token = lifetime.Token;
        var file = await StorageFile.GetFileFromPathAsync(path).AsTask(token);
        var pdf = await PdfDocument.LoadFromFileAsync(file).AsTask(token);
        token.ThrowIfCancellationRequested();
        int count = checked((int)pdf.PageCount);
        if (count == 0)
            throw new InvalidOperationException();

        using var job = new PrintDocument { DocumentName = Word("preview-window"), PrintController = new StandardPrintController() };
        job.PrinterSettings.MinimumPage = job.PrinterSettings.FromPage = 1;
        job.PrinterSettings.MaximumPage = job.PrinterSettings.ToPage = count;
        using var dialog = new Forms.PrintDialog
        {
            Document = job, AllowSomePages = true, AllowPrintToFile = false, UseEXDialog = true,
        };
        var owner = new PrintOwner(WinRT.Interop.WindowNative.GetWindowHandle(this));
        if (dialog.ShowDialog(owner) == Forms.DialogResult.OK)
            await Task.Run(() => PrintPages(job, pdf, token), token);
    }

    private static void PrintPages(PrintDocument job, PdfDocument pdf, CancellationToken token)
    {
        var settings = job.PrinterSettings;
        bool range = settings.PrintRange == PrintRange.SomePages;
        int current = range ? settings.FromPage : 1;
        int last = range ? settings.ToPage : checked((int)pdf.PageCount);
        if (current < 1 || current > last || last > pdf.PageCount)
            throw new InvalidOperationException();

        job.PrintPage += (_, args) =>
        {
            if (token.IsCancellationRequested)
            {
                args.Cancel = true;
                return;
            }
            using var page = pdf.GetPage((uint)current - 1);
            DrawPrintedPage(page, args, token).GetAwaiter().GetResult();
            args.HasMorePages = ++current <= last;
            args.Cancel = token.IsCancellationRequested;
        };
        token.ThrowIfCancellationRequested();
        job.Print();
    }

    // PrintDocument requests one physical page at a time on the print worker.
    private static async Task DrawPrintedPage(PdfPage page, PrintPageEventArgs args, CancellationToken token)
    {
        var graphics = args.Graphics ?? throw new InvalidOperationException();
        var bounds = graphics.VisibleClipBounds;
        double scale = Math.Min(bounds.Width / page.Size.Width, bounds.Height / page.Size.Height);
        float width = (float)(page.Size.Width * scale), height = (float)(page.Size.Height * scale);
        double pixelsPerUnit = Math.Min(2.4, 3072 / Math.Max(width, height)); // hundredths of an inch
        using var stream = new InMemoryRandomAccessStream();
        await page.RenderToStreamAsync(stream, new PdfPageRenderOptions
        {
            DestinationWidth = (uint)Math.Max(1, Math.Round(width * pixelsPerUnit)),
            DestinationHeight = (uint)Math.Max(1, Math.Round(height * pixelsPerUnit)),
            BitmapEncoderId = BitmapEncoder.BmpEncoderId,
            IsIgnoringHighContrast = true,
        }).AsTask(token).ConfigureAwait(false);
        stream.Seek(0);
        using var source = stream.AsStreamForRead();
        using var image = System.Drawing.Image.FromStream(source);
        token.ThrowIfCancellationRequested();
        graphics.DrawImage(image, bounds.X + (bounds.Width - width) / 2, bounds.Y + (bounds.Height - height) / 2,
            width, height);
    }
}
