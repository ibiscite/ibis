using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media.Imaging;
using System.Runtime.InteropServices;
using System.Text;
using Windows.ApplicationModel.DataTransfer;
using Windows.Data.Pdf;
using Windows.Storage;
using Windows.Storage.Streams;

namespace IbisPicker;

public sealed partial class PickerWindow
{
    private ContentDialog? pickerDialog;

    private async Task ShowReviewAsync(ContentDialog dialog)
    {
        if (pickerDialog is not null || !AppWindow.IsVisible || layoutRoot is null)
            return;
        pickerDialog = dialog;
        HidePeek();
        Resize();
        try
        {
            dialog.XamlRoot = layoutRoot;
            dialog.RequestedTheme = Layout.ActualTheme;
            dialog.CloseButtonText = SettingsDeclaration.Text("done");
            await dialog.ShowAsync();
        }
        finally
        {
            pickerDialog = null;
            if (!closing.IsCancellationRequested && AppWindow.IsVisible)
            {
                Resize();
                UpdatePeek();
                Search.Focus(FocusState.Programmatic);
            }
        }
    }

    // Quick Look previews the actual attachments returned by the row action, independently of Peek.
    private async Task QuickLookPdfAsync(string[] uris)
    {
        var files = uris.Select(uri => new Uri(uri)).Where(uri => uri.IsFile).ToArray();
        if (files.Length == 0)
        {
            SetStatus(SettingsDeclaration.Text("requestFailed"));
            return;
        }
        var chooser = new ComboBox { ItemsSource = files.Select(uri => Path.GetFileName(uri.LocalPath)).ToArray(),
            SelectedIndex = 0, HorizontalAlignment = HorizontalAlignment.Stretch };
        var page = new NumberBox { Minimum = 1, Value = 1, SmallChange = 1, IsEnabled = false,
            SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Inline, Header = SettingsDeclaration.Text("readerPage") };
        var image = new Image();
        var errorText = new TextBlock { TextWrapping = TextWrapping.Wrap };
        var scroll = new ScrollViewer { Content = image, MaxHeight = 310, ZoomMode = ZoomMode.Enabled };
        var body = new StackPanel { Spacing = DesignTokens.GapRelated, Children = { chooser, page, errorText, scroll } };
        string title = screen!.Action(PickerActionId.QuickLookPdf).Label;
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
                    var file = await StorageFile.GetFileFromPathAsync(files[chooser.SelectedIndex].LocalPath);
                    var loaded = await PdfDocument.LoadFromFileAsync(file);
                    if (turn != request)
                        return;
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
        await ShowReviewAsync(dialog);
        request++;
    }

    private void CheckClipboardCitations()
    {
        string? file = openedLibrary?.File;
        long source = libraryRevision;
        Enqueue(async client =>
        {
            string text;
            try
            {
                var data = Clipboard.GetContent();
                text = data.Contains(StandardDataFormats.Text) ? await data.GetTextAsync() : "";
            }
            catch (Exception error) when (error is COMException or UnauthorizedAccessException or IOException)
            {
                SetStatus(SettingsDeclaration.Text("requestFailed"));
                return;
            }
            if (await client.SystemActionAsync(new SystemActionVerifyCitations(text), closing.Token, file)
                is SystemActionResultCitationReview result && source == libraryRevision && AppWindow.IsVisible)
                _ = ShowCitationsAsync(result.Review, text, file);
        });
    }

    private async Task ShowCitationsAsync(CitationReview review, string text, string? file)
    {
        var rows = new StackPanel { Spacing = DesignTokens.GapGroup };
        var problem = new TextBlock { TextWrapping = TextWrapping.Wrap };
        var dialog = new ContentDialog
        {
            Title = SettingsDeclaration.Text("verifyCitations"),
            Content = new ScrollViewer { MaxHeight = 360, Content = rows },
        };
        var corrections = new HashSet<CitationCorrection>();
        var additions = new List<(string Id, Button Button, TextBlock Status)>();
        foreach (var row in review.Rows)
        {
            var status = new TextBlock { Text = string.Join(" · ", new[] { row.Label, row.Detail }.Where(s => s.Length > 0)),
                TextWrapping = TextWrapping.Wrap };
            var controls = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapRelated };
            rows.Children.Add(new StackPanel { Spacing = DesignTokens.GapTight, Children = {
                new TextBlock { Text = row.Citation, TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true },
                status, controls } });
            if (row.Fix.Length > 0)
            {
                var fix = new Button { Content = SettingsDeclaration.Text("verifyFix") };
                controls.Children.Add(fix);
                fix.Click += (_, _) =>
                {
                    corrections.UnionWith(row.Fix);
                    status.Text = SettingsDeclaration.Text("verifyFixed");
                    fix.Visibility = Visibility.Collapsed;
                    dialog.PrimaryButtonText = SettingsDeclaration.Text("verifyCopyCorrected");
                };
            }
            if (row.Identifier is { } id && review.Library is { } library)
            {
                var add = new Button { Content = SettingsDeclaration.Text("verifyAdd") };
                controls.Children.Add(add);
                additions.Add((id, add, status));
                add.Click += (_, _) =>
                {
                    foreach (var entry in additions)
                        entry.Button.IsEnabled = false;
                    Enqueue(async client =>
                    {
                        try
                        {
                            await client.ChangeReferenceAsync(new SystemReferenceChangeAddVerifiedCitation(id, library, file), closing.Token);
                            foreach (var entry in additions.Where(entry => entry.Id == id))
                            {
                                entry.Button.Visibility = Visibility.Collapsed;
                                entry.Status.Text = SettingsDeclaration.Text("verifyAdded");
                            }
                            problem.Text = "";
                        }
                        catch (PickerRequestException refusal) { problem.Text = refusal.Error.Text; }
                        finally
                        {
                            foreach (var entry in additions)
                                entry.Button.IsEnabled = true;
                        }
                    });
                };
            }
        }
        if (review.Message is { } message)
            rows.Children.Add(new TextBlock { Text = message, TextWrapping = TextWrapping.Wrap });
        rows.Children.Add(problem);
        if (review.Rows.Length > 0)
        {
            dialog.PrimaryButtonText = SettingsDeclaration.Text("verifyCopyCorrected");
            dialog.DefaultButton = ContentDialogButton.Primary;
            dialog.PrimaryButtonClick += (_, args) =>
            {
                args.Cancel = true;
                bool copied = CorrectedText(text, corrections) is { } corrected && AboutDialog.CopyText(corrected);
                problem.Text = copied ? "" : SettingsDeclaration.Text("requestFailed");
                if (copied)
                    dialog.PrimaryButtonText = SettingsDeclaration.Text("verifyCopied");
            };
        }
        await ShowReviewAsync(dialog);
    }

    // Engine spans count UTF-8 bytes. Work backwards so earlier offsets stay valid.
    private static string? CorrectedText(string text, HashSet<CitationCorrection> corrections)
    {
        var utf8 = new UTF8Encoding(false, true);
        var bytes = utf8.GetBytes(text).ToList();
        ulong limit = (ulong)bytes.Count;
        foreach (var edit in corrections.OrderByDescending(edit => edit.Start))
        {
            if (edit.Start > edit.End || edit.End > limit)
                return null;
            bytes.RemoveRange((int)edit.Start, (int)(edit.End - edit.Start));
            bytes.InsertRange((int)edit.Start, utf8.GetBytes(edit.Text));
            limit = edit.Start;
        }
        try { return utf8.GetString(bytes.ToArray()); }
        catch (DecoderFallbackException) { return null; }
    }
}
