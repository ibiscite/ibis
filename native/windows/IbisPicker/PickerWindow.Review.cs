using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media.Imaging;
using System.Runtime.InteropServices;
using Windows.ApplicationModel.DataTransfer;
using Windows.Data.Pdf;
using Windows.Storage;
using Windows.Storage.Streams;

namespace IbisPicker;

public sealed partial class PickerWindow
{
    private ContentDialog? pickerDialog;
    // Puts another part in the reading view while it is open.
    private Action<PickerReading>? fillReading;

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
            if (string.IsNullOrEmpty(dialog.CloseButtonText))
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

    private Task ShowHighlightsAsync(PickerHighlights value)
    {
        static TextBlock Line(string text, string style) => new()
        {
            Text = text,
            Style = (Style)Application.Current.Resources[style],
            IsTextSelectionEnabled = true,
            TextWrapping = TextWrapping.Wrap,
        };

        var body = new StackPanel { Spacing = DesignTokens.GapSection };
        body.Children.Add(Line(value.Reference, "BodyStrongTextBlockStyle"));
        if (value.Message is { } message)
            body.Children.Add(Line(message, "BodyTextBlockStyle"));
        foreach (var mark in value.Marks)
        {
            var entry = new StackPanel { Spacing = DesignTokens.GapRelated };
            if (mark.Page is { } page)
                entry.Children.Add(Line(page, "SecondaryCaptionTextBlockStyle"));
            entry.Children.Add(Line(mark.Quote, "BodyTextBlockStyle"));
            if (mark.Comment is { } comment)
                entry.Children.Add(Line(comment, "CaptionTextBlockStyle"));
            body.Children.Add(entry);
        }
        var scroll = new ScrollViewer { Content = body, HorizontalScrollMode = ScrollMode.Disabled };
        AutomationProperties.SetName(scroll, value.Reference);
        return ShowReviewAsync(new ContentDialog { Title = value.Title, Content = scroll });
    }

    /// <summary>The words of a saved web page, e-book or document, as plain text only.</summary>
    private async Task ShowReadingAsync(PickerReading value)
    {
        if (value.Turned)
        {
            fillReading?.Invoke(value); // Nothing when the view closed while the part was being read.
            return;
        }
        if (pickerDialog is not null)
        {
            SubmitPassive(new PickerIntentCloseReading());
            return;
        }
        static TextBlock Line(string style) => new()
        {
            Style = (Style)Application.Current.Resources[style],
            IsTextSelectionEnabled = true,
            TextWrapping = TextWrapping.Wrap,
        };

        var reference = Line("BodyStrongTextBlockStyle");
        var file = Line("SecondaryCaptionTextBlockStyle");
        var note = Line("SecondaryCaptionTextBlockStyle");
        var words = Line("BodyTextBlockStyle");
        var heading = new StackPanel { Spacing = DesignTokens.GapRelated, Children = { reference, file, note } };
        var body = new StackPanel { Spacing = DesignTokens.GapSection, Children = { heading, words } };
        var scroll = new ScrollViewer { Content = body, MaxHeight = 310, HorizontalScrollMode = ScrollMode.Disabled };
        var previous = new Button();
        var next = new Button { HorizontalAlignment = HorizontalAlignment.Right };
        var position = new TextBlock
        {
            Style = (Style)Application.Current.Resources["SecondaryCaptionTextBlockStyle"],
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
        };
        var turns = new Grid { Children = { previous, position, next } };
        var layout = new Grid { RowSpacing = DesignTokens.GapGroup, Children = { scroll, turns } };
        layout.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        layout.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        Grid.SetRow(turns, 1);
        var dialog = new ContentDialog { Title = value.Title, Content = layout };
        var shown = value;
        bool original = false;

        void Fill(PickerReading part)
        {
            shown = part;
            reference.Text = part.Reference;
            file.Text = part.File ?? "";
            file.Visibility = part.File is null ? Visibility.Collapsed : Visibility.Visible;
            note.Text = part.Note;
            words.Text = part.Text;
            words.Visibility = part.Text.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
            position.Text = part.Position ?? "";
            turns.Visibility = part.Position is null ? Visibility.Collapsed : Visibility.Visible;
            previous.Content = part.Previous?.Label;
            previous.Visibility = part.Previous is null ? Visibility.Collapsed : Visibility.Visible;
            next.Content = part.Next?.Label;
            next.Visibility = part.Next is null ? Visibility.Collapsed : Visibility.Visible;
            dialog.PrimaryButtonText = part.Open ?? "";
            AutomationProperties.SetName(scroll, part.Reference);
            scroll.ChangeView(null, 0, null, true);
        }

        void Turn(PickerReadingTurn? turn)
        {
            if (turn is not null)
                SubmitAct(new PickerIntentReadAttachment(shown.Attachment, shown.Item, turn.Part));
        }

        previous.Click += (_, _) => Turn(shown.Previous);
        next.Click += (_, _) => Turn(shown.Next);
        dialog.PrimaryButtonClick += (_, _) => original = true;
        Fill(value);
        Action<PickerReading> fill = Fill;
        fillReading = fill;
        try
        {
            await ShowReviewAsync(dialog);
        }
        finally
        {
            if (ReferenceEquals(fillReading, fill))
                fillReading = null;
            // Hiding for screen capture can close the dialog without dismissing the picker.
            if (!closing.IsCancellationRequested)
                SubmitPassive(new PickerIntentCloseReading());
        }
        if (original && AppWindow.IsVisible)
            SubmitAct(new PickerIntentOpenAttachment(shown.Attachment, shown.Item));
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

    private void CheckClipboardCitations(PickerActionId id)
    {
        bool localSelection = id == PickerActionId.CheckCopiedCitation;
        string title = screen!.Action(id).Label;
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
            SystemAction action = localSelection
                ? new SystemActionCheckCopiedCitation(text)
                : new SystemActionVerifyCitations(text);
            if (await client.SystemActionAsync(action, closing.Token, file)
                is SystemActionResultCitationReview result && source == libraryRevision && AppWindow.IsVisible)
                _ = ShowCitationsAsync(result.Review, text, file, title, localSelection);
        });
    }

    private async Task ShowCitationsAsync(CitationReview review, string text, string? file, string title, bool localSelection)
    {
        var rows = new StackPanel { Spacing = DesignTokens.GapGroup };
        var problem = new TextBlock { TextWrapping = TextWrapping.Wrap };
        var dialog = new ContentDialog
        {
            Title = title,
            Content = new ScrollViewer { MaxHeight = 360, Content = rows },
        };
        var views = new List<(TextBlock Status, Button? Fix, Button? Add)>();
        bool canCopy = !localSelection && review.Rows.Length > 0;
        bool copied = false;

        void Refresh(bool busy)
        {
            dialog.IsPrimaryButtonEnabled = canCopy && !busy;
            if (canCopy)
                dialog.PrimaryButtonText = copied ? SettingsDeclaration.Text("verifyCopied") : review.Copy.Label;
            for (int i = 0; i < views.Count; i++)
            {
                var row = review.Rows[i];
                var (status, fix, add) = views[i];
                status.Text = string.Join(" · ", new[] { row.Label, row.Detail }.Where(s => s.Length > 0));
                if (fix is not null)
                {
                    fix.Visibility = row.Fixed ? Visibility.Collapsed : Visibility.Visible;
                    fix.IsEnabled = !busy;
                }
                if (add is not null)
                {
                    add.Visibility = row.Identifier is null ? Visibility.Collapsed : Visibility.Visible;
                    add.IsEnabled = !busy && review.Library is not null;
                }
            }
        }

        void Run(Func<PickerEngine, Task> action)
        {
            if (engine is null)
            {
                problem.Text = SettingsDeclaration.Text("disconnected");
                return;
            }
            Refresh(true);
            problem.Text = "";
            Enqueue(async client =>
            {
                try { await action(client); }
                catch (PickerRequestException refusal) { problem.Text = refusal.Error.Text; }
                finally { Refresh(false); }
            });
        }

        foreach (var row in review.Rows)
        {
            int index = views.Count;
            var status = new TextBlock { TextWrapping = TextWrapping.Wrap };
            var controls = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapRelated };
            rows.Children.Add(new StackPanel { Spacing = DesignTokens.GapTight, Children = {
                new TextBlock { Text = row.Citation, TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true },
                status, controls } });
            Button? fix = null, add = null;
            if (row.Fix.Length > 0)
            {
                fix = new Button { Content = SettingsDeclaration.Text("verifyFix") };
                controls.Children.Add(fix);
                fix.Click += (_, _) => Run(async client =>
                {
                    var action = new SystemActionFixCitation((ulong)index, review, text);
                    if (await client.SystemActionAsync(action, closing.Token) is SystemActionResultCitationReview result)
                    {
                        review = result.Review;
                        copied = false;
                    }
                    else
                        problem.Text = SettingsDeclaration.Text("requestFailed");
                });
            }
            if (row.Identifier is not null)
            {
                add = new Button { Content = SettingsDeclaration.Text("verifyAdd") };
                controls.Children.Add(add);
                add.Click += (_, _) => Run(async client =>
                {
                    var change = new SystemReferenceChangeAddVerifiedCitation((ulong)index, SettingsDeclaration.Language, review, file);
                    var result = await client.SystemReferenceChangeAsync(change, closing.Token);
                    if (result.Review is { } updated)
                        review = updated;
                    else
                        problem.Text = SettingsDeclaration.Text("requestFailed");
                });
            }
            views.Add((status, fix, add));
        }
        if (review.Message is { } message)
            rows.Children.Add(new TextBlock { Text = message, TextWrapping = TextWrapping.Wrap });
        rows.Children.Add(problem);
        if (canCopy)
        {
            dialog.DefaultButton = ContentDialogButton.Primary;
            dialog.PrimaryButtonClick += (_, args) =>
            {
                args.Cancel = true;
                copied = Copying.Put(review.Copy.Text);
                problem.Text = copied ? "" : SettingsDeclaration.Text("requestFailed");
                Refresh(false);
            };
        }
        Refresh(false);
        await ShowReviewAsync(dialog);
    }
}
