using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Documents;

namespace IbisPicker;

// Peek shows the full sentence. Keep Cite This Page beside the citation.
public sealed partial class PickerWindow
{
    private PickerPeekRequest? sheetRequest;
    private CancellationTokenSource? sheetLoad;
    private WinPreviewDoc? sheetDocument;
    private PreviewEngine? sheetEngine;
    private long sheetSource, sheetInput;

    private Action TrackRowTools(ListViewItem container)
    {
        TrackRowMenu(container);
        PointerDeviceType? pointer = null;
        void Refresh() => ShowRowTools(container.ContentTemplateRoot, container.IsSelected, pointer);
        container.RegisterPropertyChangedCallback(SelectorItem.IsSelectedProperty, (_, _) => Refresh());
        container.PointerEntered += (_, args) =>
        {
            pointer = args.Pointer.PointerDeviceType;
            Refresh();
        };
        container.PointerExited += (_, _) => { pointer = null; Refresh(); };
        container.PointerCanceled += (_, _) => { pointer = null; Refresh(); };
        container.Unloaded += (_, _) => pointer = null;
        container.Loaded += (_, _) =>
        {
            Refresh();
            ShowRowWords(container.ContentTemplateRoot, container.Content as PickerResult);
        };
        return Refresh;
    }

    // Both buttons keep their columns when hidden, without hit targets or spoken labels.
    private void ShowRowTools(DependencyObject? root, bool selected, PointerDeviceType? pointer)
    {
        if (root is not FrameworkElement row || row.FindName("RowToggle") is not Button toggle ||
            row.FindName("RowPeek") is not Button peek)
            return;
        toggle.Visibility = selected || pointer is PointerDeviceType.Mouse or PointerDeviceType.Pen
            ? Visibility.Visible : Visibility.Collapsed;
        peek.Visibility = Practicing ? Visibility.Collapsed : toggle.Visibility;
    }

    private void ClearSheet()
    {
        ShowPageAction(false);
        sheetLoad?.Cancel();
        sheetLoad = null;
        sheetRequest = null;
        if (sheetEngine is { } reading && sheetDocument is { } shown)
            _ = ClosePeekDocument(reading, shown.Doc);
        sheetEngine = null;
        sheetDocument = null;
    }

    // Keep the localized label measured while the document opens. Inactive space
    // is neither a hit target nor a tab stop or an automation command.
    private void ShowPageAction(bool available)
    {
        SheetCite.IsEnabled = SheetCite.IsHitTestVisible = SheetCite.IsTabStop = available;
        SheetCite.Opacity = available ? 1 : 0;
        AutomationProperties.SetAccessibilityView(SheetCite, available
            ? AccessibilityView.Content
            : AccessibilityView.Raw);
    }

    private void UpdateSheet()
    {
        if (mode != PickerMode.Results || Practicing || palette is not null || !AppWindow.IsVisible ||
            shownState is not { } state || state.Screen.PeekTarget is not { IsReference: true } row)
        {
            ClearSheet();
            return;
        }
        var request = new PickerPeekRequest(row.Id, state.Revision);
        if (request == sheetRequest)
            return;
        ClearSheet();
        sheetRequest = request;
        sheetSource = libraryRevision;
        sheetInput = inputRevision;
        if (EnsureEngine() && engine is { } origin)
            _ = ReadSheet(row, request, origin);
    }

    private bool CurrentSheet(PickerPeekRequest request) =>
        ReferenceEquals(sheetRequest, request) && IsCurrent(sheetSource, sheetInput) && AppWindow.IsVisible &&
        shownState?.Revision == request.Revision;

    private async Task ReadSheet(PickerRow row, PickerPeekRequest request, PickerEngine origin)
    {
        using var operation = CancellationTokenSource.CreateLinkedTokenSource(closing.Token);
        sheetLoad = operation;
        var token = operation.Token;
        var preview = new PreviewEngine(work => PreviewTurn(origin, work));
        WinPreviewDoc? opened = null;
        try
        {
            await Task.Delay(180, token);
            PickerPeek? peek = null;
            // The entry can still be on its way when the highlight rests.
            for (int wait = 0; wait < 6 && peek is not { Pending: false } && CurrentSheet(request); wait++)
            {
                if (wait > 0)
                    await Task.Delay(120, token);
                await PreviewTurn(origin, async client =>
                {
                    if (CurrentSheet(request))
                        peek = await client.PickerPeekAsync(request, token);
                });
            }
            if (!CurrentSheet(request) || peek?.Sentence is null)
                return;

            // Only the page action still needs a document. Peek owns the image and Open PDF.
            opened = await preview.Open(WinPreviewTarget.Reference(row.Id), null, openedLibrary?.File, token, peek: request.Revision);
            if (!CurrentSheet(request) || token.IsCancellationRequested)
                return;
            sheetDocument = opened;
            sheetEngine = preview;
            opened = null;
            ShowPageAction(true);
        }
        catch (OperationCanceledException) { }
        catch (PreviewFailure) { }
        catch (Exception error) when (IsEngineError(error)) { }
        finally
        {
            if (opened is not null)
                await ClosePeekDocument(preview, opened.Doc);
            if (ReferenceEquals(sheetLoad, operation))
                sheetLoad = null;
        }
    }

    // A typographic mark inherits the actual text colour, including the high-contrast selection.
    private static void ShowFoundWords(TextBlock target, IEnumerable<PreviewWireWords> words, string? place = null)
    {
        target.Inlines.Clear();
        if (!string.IsNullOrEmpty(place))
            target.Inlines.Add(new Run { Text = $"\u2068{place}\u2069 \u00b7 " });
        foreach (var part in words)
        {
            var run = new Run { Text = part.Text };
            if (part.Found)
            {
                run.FontWeight = Microsoft.UI.Text.FontWeights.SemiBold;
                run.TextDecorations = Windows.UI.Text.TextDecorations.Underline;
            }
            target.Inlines.Add(run);
        }
    }

    private void ShowRowWords(DependencyObject? root, PickerResult? result)
    {
        if (result is null || root is not FrameworkElement row ||
            row.FindName("RowTitle") is not TextBlock title || row.FindName("RowSentence") is not TextBlock sentence ||
            row.FindName("RowAbout") is not TextBlock about || row.FindName("CommandTools") is not StackPanel commands)
            return;

        commands.Visibility = result.IsCommand ? Visibility.Visible : Visibility.Collapsed;
        title.MaxLines = !result.IsCommand ? 1 : 0;
        if (result.Row.Citation is { } citation)
            ShowDisplay(title, citation, result.Row.Title, singleLine: true);
        ToolTipService.SetToolTip(title, !result.IsCommand ? result.Row.Title : result.Refusal);
        var found = !result.IsCommand ? result.Row.Sentence : null;
        sentence.Visibility = found is null ? Visibility.Collapsed : Visibility.Visible;
        if (found is null)
            sentence.Inlines.Clear();
        else
            ShowFoundWords(sentence, FromFoundWord(found.Words, ReadingScale), found.Place);
        about.Text = !result.IsCommand && density == Density.Large && found is null ? result.Row.About ?? "" : "";
        about.Visibility = about.Text.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
    }

    /// <summary>Start near the found word instead of losing it at the end of the line.</summary>
    private static IEnumerable<PreviewWireWords> FromFoundWord(PreviewWireWords[] words, double scale)
    {
        // Leave room for the localized source and the hit as text grows.
        int before = Math.Max(0, (int)(56 / Math.Max(1, scale)) - 16);
        if (words is not [{ Found: false, Text: var lead } first, ..] || lead.Length <= before || !words.Any(word => word.Found))
            return words;
        int cut = lead.IndexOf(' ', lead.Length - before);
        return [first with { Text = cut < 0 ? "\u2026" : "\u2026" + lead[cut..] }, .. words.Skip(1)];
    }

    private async void SheetCiteClicked(object sender, RoutedEventArgs args)
    {
        if (sheetRequest is not { } request || sheetDocument is not { } opened || sheetEngine is not { } reading ||
            engine is not { } origin || !CurrentSheet(request))
            return;
        try
        {
            if (await reading.Act(opened.Doc, "cite", opened.OpenAt.Page, null, null, closing.Token) is PreviewWireEffectAdded)
                RefreshPreviewCitation(origin);
            // The next Return cites, as before the click.
            Search.Focus(FocusState.Programmatic);
        }
        catch (OperationCanceledException) { }
        catch (Exception error) when (IsEngineError(error)) { SetStatus(SettingsDeclaration.Text("requestFailed")); }
    }
}
