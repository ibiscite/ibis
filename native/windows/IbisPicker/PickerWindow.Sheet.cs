using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Animation;

namespace IbisPicker;

// The sheet under the results: the sentence that matched with its page, or the entry as the bibliography writes it.
// It keeps one height, so nothing above it moves when a page arrives.
public sealed partial class PickerWindow
{
    private const double SheetHeight = 104;
    private const double SheetPageWidth = 66;
    private PickerPeekRequest? sheetRequest;
    private CancellationTokenSource? sheetLoad;
    private WinPreviewDoc? sheetDocument;
    private PreviewEngine? sheetEngine;
    private long sheetSource, sheetInput;

    private void TrackRowTools(ListViewItem container)
    {
        TrackRowMenu(container);
        bool over = false;
        void Show() => ShowRowTools(container, over);
        container.PointerEntered += (_, _) => { over = true; Show(); };
        container.PointerExited += (_, _) => { over = false; Show(); };
        container.PointerCanceled += (_, _) => { over = false; Show(); };
        container.RegisterPropertyChangedCallback(SelectorItem.IsSelectedProperty, (_, _) => Show());
        container.Loaded += (_, _) => Show();
    }

    /// <summary>Add and Peek show on the row in hand, in the space they always keep. A chosen work keeps its check mark.</summary>
    private static void ShowRowTools(ListViewItem container, bool over = false)
    {
        if (container.ContentTemplateRoot is not Grid row)
            return;
        foreach (var button in row.Children.OfType<Grid>().SelectMany(part => part.Children.OfType<Button>()))
            button.Opacity = over || container.IsSelected ? 1 : 0;
    }

    private void ClearSheet()
    {
        sheetLoad?.Cancel();
        sheetLoad = null;
        sheetRequest = null;
        if (sheetEngine is { } reading && sheetDocument is { } shown)
            _ = ClosePeekDocument(reading, shown.Doc);
        sheetEngine = null;
        sheetDocument = null;
    }

    /// <summary>While the sheet shows a passage, a notice stands in its place instead of over the results.</summary>
    private void PlaceNotice()
    {
        // The bar keeps the notice for a screen reader and for its opening; only its band is not drawn.
        bool mark = NoticeBar.Visibility == Visibility.Visible && NoticeBar.Severity == InfoBarSeverity.Warning && TextFactor <= 1 &&
            NoticeBar.ActionButton is null && NoticeBar.Title.Length == 0 && NoticeBar.Message.Length <= 32 && FormatChooser.Visibility == Visibility.Visible;
        NoticeMark.Visibility = mark ? Visibility.Visible : Visibility.Collapsed;
        NoticeMarkText.Text = mark ? NoticeBar.Message : "";
        NoticePlace.MaxHeight = mark ? 0 : double.PositiveInfinity;
        NoticePlace.Opacity = mark ? 0 : 1;
        NoticePlace.IsHitTestVisible = !mark;
        bool inSheet = !mark && SheetBody.Visibility == Visibility.Visible && PreviewStrip.Visibility == Visibility.Visible;
        var (place, other) = inSheet ? (SheetHost, NoticePlace) : (NoticePlace, SheetHost);
        // Its Parent is unknown until the window has been shown, so the two places say where it is.
        if (!place.Children.Contains(NoticeBar))
        {
            other.Children.Remove(NoticeBar);
            place.Children.Add(NoticeBar);
            NoticeBar.VerticalAlignment = inSheet ? VerticalAlignment.Center : VerticalAlignment.Stretch;
            NoticeBar.Margin = (Thickness)Application.Current.Resources[inSheet ? "GapTightVerticalInset" : "PickerNoticeInset"];
        }
        bool taken = inSheet && NoticeBar.Visibility == Visibility.Visible;
        SheetBody.Opacity = taken ? 0 : 1;
        SheetBody.IsHitTestVisible = !taken;
    }

    private void UpdateSheet()
    {
        ShowSheet();
        PlaceNotice();
    }

    private void ShowSheet()
    {
        bool room = Layout.ActualHeight == 0 ||
            Layout.ActualHeight >= SheetHeight * TextFactor * appearance.TextScaleFactor + 300;
        if (mode != PickerMode.Results || Practicing || palette is not null || !room || !AppWindow.IsVisible ||
            shownState is not { } state || state.Screen.PeekTarget is not { IsReference: true } row)
        {
            ClearSheet();
            SheetBody.Visibility = Visibility.Collapsed;
            return;
        }
        SheetBody.Height = SheetHeight * TextFactor * appearance.TextScaleFactor;
        SheetBody.Visibility = Visibility.Visible;
        SheetCite.FontSize = 13 * TextFactor;
        var request = new PickerPeekRequest(row.Id, state.Revision);
        if (request == sheetRequest)
            return;
        bool same = sheetRequest?.Item == request.Item;
        ClearSheet();
        sheetRequest = request;
        sheetSource = libraryRevision;
        sheetInput = inputRevision;
        if (!same)
        {
            // At once what the row already knows, so the sheet never speaks of another work.
            SheetPlace.Text = row.KindLabel;
            ShowFoundWords(SheetWords, [new(false, row.FullByline)]);
            SheetPage.Visibility = SheetCite.Visibility = Visibility.Collapsed;
        }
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
            for (int wait = 0; wait < 6 && peek?.Pending != false && CurrentSheet(request); wait++)
            {
                if (wait > 0)
                    await Task.Delay(120, token);
                await PreviewTurn(origin, async client =>
                {
                    if (CurrentSheet(request))
                        peek = await client.PickerPeekAsync(request, token);
                });
            }
            if (!CurrentSheet(request))
                return;
            if (peek?.Sentence is { } found)
            {
                SheetPlace.Text = found.Place;
                ShowFoundWords(SheetWords, found.Words);
                Appear(SheetText);
            }
            else if (peek?.Entry is { } entry)
            {
                SheetPlace.Text = row.KindLabel;
                ShowDisplay(SheetWords, entry.Display, entry.Text, singleLine: false);
                SheetWords.TextHighlighters.Clear();
            }
            opened = await preview.Open(WinPreviewTarget.Reference(row.Id), null, openedLibrary?.File, token, peek: request.Revision);
            if (!CurrentSheet(request))
                return;
            uint physical = opened.OpenAt.Page;
            var info = physical == 1 && opened.First is { } first ? first : await preview.Page(opened.Doc, physical, token);
            if (peek?.Sentence is not null)
            {
                SheetCite.Content = SettingsDeclaration.Text("preview-cite-page");
                SheetCite.Visibility = Visibility.Visible;
            }
            double height = Math.Min(SheetBody.Height - SheetBody.Padding.Top - SheetBody.Padding.Bottom, 112);
            var scale = PreviewWindow.ThumbnailScale(info, SheetPageWidth * 2, height * 2, Layout.XamlRoot?.RasterizationScale ?? 1);
            var image = await preview.Tile(opened.Doc, info.Page, scale, null, token);
            if (!CurrentSheet(request) || token.IsCancellationRequested)
                return;
            var page = PreviewWindow.PeekImage(image, info, opened.Anchor.Hit);
            page.Height = height;
            AutomationProperties.SetAccessibilityView(page, Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw);
            SheetPage.Content = page;
            string open = opened.PeekOpenLabel ?? info.Indicator;
            AutomationProperties.SetName(SheetPage, open);
            ToolTipService.SetToolTip(SheetPage, open);
            sheetDocument = opened;
            sheetEngine = preview;
            opened = null;
            SheetPage.Visibility = Visibility.Visible;
            Appear(SheetPage);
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

    private void ColorMarker(TextBlock target, TextHighlighter marker)
    {
        if (accessibility.HighContrast)
        {
            marker.Background = new SolidColorBrush(appearance.UIElementColor(Windows.UI.ViewManagement.UIElementType.Highlight));
            marker.Foreground = new SolidColorBrush(appearance.UIElementColor(Windows.UI.ViewManagement.UIElementType.HighlightText));
            return;
        }
        marker.Background = new SolidColorBrush(Layout.ActualTheme == ElementTheme.Dark
            ? Windows.UI.Color.FromArgb(0xFF, 0x6B, 0x4F, 0x12)
            : Windows.UI.Color.FromArgb(0xFF, 0xFF, 0xE5, 0x8A));
        marker.Foreground = target.Foreground;
    }

    /// <summary>A sentence as the engine cut it, with a marker pen behind the found words.</summary>
    private void ShowFoundWords(TextBlock target, IEnumerable<PreviewWireWords> words)
    {
        target.Inlines.Clear();
        target.TextHighlighters.Clear();
        var marker = new TextHighlighter();
        int at = 0;
        foreach (var part in words)
        {
            target.Inlines.Add(new Run { Text = part.Text });
            if (part.Found)
                marker.Ranges.Add(new TextRange { StartIndex = at, Length = part.Text.Length });
            at += part.Text.Length;
        }
        if (marker.Ranges.Count > 0)
        {
            ColorMarker(target, marker);
            target.TextHighlighters.Add(marker);
        }
    }

    /// <summary>The found sentence first in its row; in large rows, what the paper is about.</summary>
    private void ShowRowWords(ListViewItem container, PickerResult? result)
    {
        if (container.ContentTemplateRoot is not FrameworkElement row || row.FindName("RowSentence") is not TextBlock sentence ||
            row.FindName("RowAbout") is not TextBlock about)
            return;
        var found = result?.Row.Sentence;
        sentence.Visibility = found is null ? Visibility.Collapsed : Visibility.Visible;
        ShowFoundWords(sentence, FromFoundWord(found?.Words ?? []));
        about.Text = density == Density.Large && found is null ? result?.Row.About ?? "" : "";
        about.Visibility = about.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    /// <summary>A row has one line, so it starts near the found word instead of losing it at the end.</summary>
    private static IEnumerable<PreviewWireWords> FromFoundWord(PreviewWireWords[] words)
    {
        const int Before = 40;
        if (words is not [{ Found: false, Text: { Length: > Before } lead } first, ..])
            return words;
        int cut = lead.IndexOf(' ', lead.Length - Before);
        return cut < 0 ? words : [first with { Text = "\u2026" + lead[cut..] }, .. words.Skip(1)];
    }

    private void Appear(UIElement element)
    {
        if (!appearance.AnimationsEnabled)
            return;
        var fade = new DoubleAnimation { From = 0, To = 1, Duration = TimeSpan.FromMilliseconds(150) };
        Storyboard.SetTarget(fade, element);
        Storyboard.SetTargetProperty(fade, "Opacity");
        var story = new Storyboard();
        story.Children.Add(fade);
        story.Begin();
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

    private void SheetPageClicked(object sender, RoutedEventArgs args)
    {
        if (sheetRequest is { } request && sheetDocument is { } opened && CurrentSheet(request))
            OpenPreviewFor(request.Item, handoff: opened.Anchor, peek: request.Revision);
    }
}
