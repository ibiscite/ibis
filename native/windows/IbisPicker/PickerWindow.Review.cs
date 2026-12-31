using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media.Imaging;
using System.Runtime.InteropServices;
using System.Text;
using Windows.Data.Pdf;
using Windows.Graphics.Imaging;
using Windows.Storage.Streams;
using Windows.Storage;
using UIA = System.Windows.Automation;

namespace IbisPicker;

public sealed partial class PickerWindow
{
    // UI Automation may block in a different process. Only wait briefly,
    // then let the engine use Zotero's connector on its own.
    private static async Task<string[]> ZoteroTitles(nint window)
    {
        try
        {
            return await Task.Run(() =>
            {
                var root = UIA.AutomationElement.FromHandle(window);
                var rows = root.FindAll(UIA.TreeScope.Descendants,
                    new UIA.PropertyCondition(UIA.SelectionItemPattern.IsSelectedProperty, true));
                if (rows.Count > 50) return Array.Empty<string>();
                var titles = new List<string>();
                foreach (UIA.AutomationElement row in rows)
                {
                    string id = row.Current.AutomationId;
                    if (!id.StartsWith("item-tree-", StringComparison.Ordinal) &&
                        row.Current.ControlType != UIA.ControlType.DataItem) continue;
                    var cells = row.FindAll(UIA.TreeScope.Children, UIA.Condition.TrueCondition);
                    var title = cells.Cast<UIA.AutomationElement>().FirstOrDefault(cell =>
                        cell.Current.AutomationId.Contains("title", StringComparison.OrdinalIgnoreCase));
                    string name = (title ?? row).Current.Name;
                    if (string.IsNullOrWhiteSpace(name) || Encoding.UTF8.GetByteCount(name) > 2048)
                        return Array.Empty<string>();
                    titles.Add(name);
                }
                return titles.ToArray();
            }).WaitAsync(TimeSpan.FromMilliseconds(250));
        }
        catch (Exception) { return []; }
    }

    private ContentDialog? pickerReview;

    private Task<bool> ShowKeyHelp()
    {
        if (scene?.Shortcuts is not { Length: > 0 } groups) return Task.FromResult(false);
        var body = new StackPanel { Spacing = DesignTokens.GapRelated };
        foreach (var group in groups)
        {
            body.Children.Add(PanelText(group.Title, "BodyStrongTextBlockStyle"));
            foreach (var item in group.Items)
                body.Children.Add(PanelText($"{item.Label}   {string.Join(", ", item.Keys.Select(PickerKeys.Shown))}"));
        }
        return ShowReviewAsync(new ContentDialog { Title = SettingsDeclaration.Text("shortcuts"),
            Content = new ScrollViewer { Content = body } });
    }

    private async Task<bool> ShowReviewAsync(ContentDialog dialog)
    {
        if (pickerReview is not null || closing.IsCancellationRequested || !AppWindow.IsVisible) return false;
        dialog.XamlRoot = Layout.XamlRoot;
        dialog.RequestedTheme = Layout.ActualTheme;
        if (string.IsNullOrEmpty(dialog.CloseButtonText)) dialog.CloseButtonText = SettingsDeclaration.Text("done");
        pickerReview = dialog;
        try
        {
            await dialog.ShowAsync();
            return true;
        }
        finally
        {
            pickerReview = null;
            if (AppWindow.IsVisible && active) FocusPicker();
        }
    }

    private async Task<bool> QuickLookPdfAsync(PickerTaskQuickLook task)
    {
        var files = task.Files.Select(file => new Uri(file.Uri)).Where(uri => uri.IsFile && File.Exists(uri.LocalPath)).ToArray();
        if (files.Length == 0) return false;
        var chooser = new ComboBox { ItemsSource = files.Select(uri => Path.GetFileName(uri.LocalPath)).ToArray(),
            SelectedIndex = 0, HorizontalAlignment = HorizontalAlignment.Stretch };
        var page = new NumberBox { Minimum = 1, Value = 1, SmallChange = 1, IsEnabled = false,
            SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Inline, Header = SettingsDeclaration.Text("readerPage") };
        var image = new Image();
        var errorText = new TextBlock { TextWrapping = TextWrapping.Wrap };
        bool displayed = false;
        var scroll = new ScrollViewer { Content = image, MaxHeight = 310, ZoomMode = ZoomMode.Enabled };
        var body = new StackPanel { Spacing = DesignTokens.GapRelated, Children = { chooser, page, errorText, scroll } };
        string title = task.Title;
        var dialog = new ContentDialog { Title = title, Content = body };
        AutomationProperties.SetName(chooser, title);
        PdfDocument? document = null;
        int request = 0;
        async Task RenderAsync(bool load)
        {
            int turn = ++request;
            image.Source = null;
            errorText.Text = "";
            try
            {
                if (load)
                {
                    document = null;
                    page.IsEnabled = false;
                    if (chooser.SelectedIndex < 0) return;
                    var file = await StorageFile.GetFileFromPathAsync(files[chooser.SelectedIndex].LocalPath);
                    var loaded = await PdfDocument.LoadFromFileAsync(file);
                    if (turn != request)
                        return;
                    if (loaded.PageCount == 0) throw new IOException();
                    page.Maximum = loaded.PageCount;
                    page.Value = 1;
                    document = loaded;
                    page.IsEnabled = loaded.PageCount > 1;
                }
                if (document is null || !double.IsFinite(page.Value))
                    return;
                uint number = (uint)Math.Clamp(Math.Round(page.Value), 1, document.PageCount);
                page.Header = SettingsDeclaration.Text("readerPageOf", number.ToString(SettingsDeclaration.Culture))
                    .Replace("{IBIS_VALUE_2}", document.PageCount.ToString(SettingsDeclaration.Culture));
                using var pdfPage = document.GetPage(number - 1);
                using var stream = new InMemoryRandomAccessStream();
                await pdfPage.RenderToStreamAsync(stream, new PdfPageRenderOptions { DestinationWidth = 1200 });
                stream.Seek(0);
                var bitmap = new BitmapImage();
                await bitmap.SetSourceAsync(stream);
                if (turn == request)
                {
                    image.Source = bitmap;
                    displayed = true;
                    scroll.ChangeView(0, 0, 1);
                }
            }
            catch (Exception error) when (error is COMException or IOException or UnauthorizedAccessException
                or ArgumentException or InvalidOperationException)
            {
                if (turn == request)
                    errorText.Text = SettingsDeclaration.Text("requestFailed");
            }
        }
        chooser.SelectionChanged += async (_, _) => await RenderAsync(true);
        page.ValueChanged += async (_, _) => { if (document is not null) await RenderAsync(false); };
        dialog.Opened += async (_, _) => await RenderAsync(true);
        dialog.Closed += (_, _) => request++;
        return await ShowReviewAsync(dialog) && displayed;
    }

    private async Task<PickerOutcome> ReadPagePhotoAsync(Func<bool> current)
    {
        string title = SettingsDeclaration.Text("readPagePhoto");
        string? path = await AskForFile(() => LibraryFilePicker.Pick(this, ["jpg", "jpeg", "png"], null, button: title));
        if (path is null) return new PickerOutcomeDone();
        if (!current() || !AppWindow.IsVisible) return new PickerOutcomeFailed();
        var photo = new SoftwareBitmapSource();
        var file = await StorageFile.GetFileFromPathAsync(path).AsTask(closing.Token);
        using var stream = await file.OpenReadAsync().AsTask(closing.Token);
        var lines = await ScreenSnip.RecognizeAsync(stream, closing.Token, async bitmap =>
        {
            using var pixels = SoftwareBitmap.Convert(bitmap, BitmapPixelFormat.Bgra8, BitmapAlphaMode.Premultiplied);
            await photo.SetBitmapAsync(pixels).AsTask(closing.Token);
        });
        string text = string.Join(Environment.NewLine, lines);
        if (!current() || string.IsNullOrWhiteSpace(text)) return new PickerOutcomeFailed();
        var image = new ScrollViewer { Content = new Image { Source = photo }, Height = 135, ZoomMode = ZoomMode.Enabled };
        var hint = new TextBlock { Text = SettingsDeclaration.Text("photoCheck"), TextWrapping = TextWrapping.Wrap };
        var page = new TextBox { Header = SettingsDeclaration.Text("photoPage"), Text = PhotoWords(text) };
        var editor = new TextBox { Text = text, AcceptsReturn = true, TextWrapping = TextWrapping.Wrap,
            Height = 150, IsSpellCheckEnabled = false, IsTextPredictionEnabled = false };
        AutomationProperties.SetName(editor, hint.Text);
        OpenForms.Watch(page, this);
        OpenForms.Watch(editor, this);
        var body = new StackPanel { Spacing = DesignTokens.GapRelated, Children = { image, hint, page, editor } };
        var dialog = new ContentDialog { Title = title, Content = new ScrollViewer { Content = body },
            CloseButtonText = SettingsDeclaration.Text("cancel"), PrimaryButtonText = SettingsDeclaration.Text("photoCopy") };
        dialog.PrimaryButtonClick += (_, args) =>
        {
            if (!current() || !AppWindow.IsVisible) return;
            string quote = PhotoWords(editor.SelectedText.ReplaceLineEndings(Environment.NewLine), page.Text);
            if (quote.Length != 0 && Copying.Put(quote))
                return;
            args.Cancel = true;
            hint.Text = SettingsDeclaration.Text(quote.Length == 0 ? "photoInvalid" : "requestFailed");
            hint.StartBringIntoView();
        };
        return await ShowReviewAsync(dialog) ? new PickerOutcomeDone() : new PickerOutcomeFailed();
    }

    [StructLayout(LayoutKind.Sequential)]
    private readonly record struct PhotoText(nint Data, nuint Length);

    [DllImport("ibis_native_ffi", ExactSpelling = true)]
    private static extern nuint ibis_native_page_photo(PhotoText text, PhotoText page, PhotoText prefix,
        [Out] byte[] output, nuint capacity);

    private static unsafe string PhotoWords(string text, string? page = null)
    {
        byte[] input = Encoding.UTF8.GetBytes(text);
        byte[] label = Encoding.UTF8.GetBytes(page ?? "");
        byte[] prefix = page is null ? [] : Encoding.UTF8.GetBytes(SettingsDeclaration.Text("photoPrefix"));
        var output = new byte[input.Length + prefix.Length + 96];
        fixed (byte* words = input, number = label, marker = prefix)
        {
            nuint length = ibis_native_page_photo(new((nint)words, (nuint)input.Length),
                new((nint)number, (nuint)label.Length), new((nint)marker, (nuint)prefix.Length), output, (nuint)output.Length);
            return Encoding.UTF8.GetString(output, 0, (int)length);
        }
    }
}
