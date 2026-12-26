using System.Text.RegularExpressions;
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

    private static (int Width, int Height) SheetFrame(PickerSize size)
    {
        var (width, height) = LayoutTokens.PickerFrame(size);
        return (width + 40, height + (size == PickerSize.Large ? 0 : 124));
    }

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
        bool inSheet = SheetBody.Visibility == Visibility.Visible && PreviewStrip.Visibility == Visibility.Visible;
        var place = inSheet ? SheetHost : NoticePlace;
        if (NoticeBar.Parent != place)
        {
            (NoticeBar.Parent as Panel)?.Children.Remove(NoticeBar);
            place.Children.Add(NoticeBar);
            NoticeBar.VerticalAlignment = inSheet ? VerticalAlignment.Center : VerticalAlignment.Stretch;
            NoticeBar.Margin = inSheet ? new Thickness(0, 4, 0, 4) : (Thickness)Application.Current.Resources["PickerNoticeInset"];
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
            Layout.ActualHeight >= (SheetHeight + 300) * TextFactor;
        if (mode != PickerMode.Results || Practicing || palette is not null || !room || !AppWindow.IsVisible ||
            shownState is not { } state || state.Screen.PeekTarget is not { } row)
        {
            ClearSheet();
            SheetBody.Visibility = Visibility.Collapsed;
            return;
        }
        SheetBody.Height = SheetHeight * TextFactor * appearance.TextScaleFactor;
        SheetBody.Visibility = Visibility.Visible;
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
            ShowSheetWords(row.FullByline, []);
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
            if (peek?.Entry is { } entry)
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
            if ((opened.Anchor.Hit?.Snippet ?? opened.Anchor.Quote) is { Length: > 0 } sentence && CurrentSheet(request))
            {
                SheetPlace.Text = info.Indicator;
                ShowSheetWords(sentence.ReplaceLineEndings(" "), SearchedWords());
                SheetCite.Content = SettingsDeclaration.Text("preview-cite-page");
                SheetCite.Visibility = Visibility.Visible;
                Appear(SheetText);
            }
            double height = SheetBody.Height - 18;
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

    private void ShowSheetWords(string text, string[] marked)
    {
        SheetWords.Inlines.Clear();
        SheetWords.Text = text;
        SheetWords.TextHighlighters.Clear();
        var marker = new TextHighlighter
        {
            // A marker pen on paper; the contrast themes keep the system's own highlight.
            Background = new SolidColorBrush(appearance.HighContrastOn()
                ? appearance.UIElementColor(Windows.UI.ViewManagement.UIElementType.Highlight)
                : Layout.ActualTheme == ElementTheme.Dark ? Windows.UI.Color.FromArgb(0xFF, 0x6B, 0x4F, 0x12)
                : Windows.UI.Color.FromArgb(0xFF, 0xFF, 0xE5, 0x8A)),
            Foreground = appearance.HighContrastOn()
                ? new SolidColorBrush(appearance.UIElementColor(Windows.UI.ViewManagement.UIElementType.HighlightText)) : SheetWords.Foreground,
        };
        foreach (var word in marked)
            for (int at = text.IndexOf(word, StringComparison.CurrentCultureIgnoreCase); at >= 0;
                 at = text.IndexOf(word, at + word.Length, StringComparison.CurrentCultureIgnoreCase))
                marker.Ranges.Add(new TextRange { StartIndex = at, Length = word.Length });
        if (marker.Ranges.Count > 0)
            SheetWords.TextHighlighters.Add(marker);
    }

    private string[] SearchedWords() =>
        Regex.Split(shownState?.Query ?? "", @"[^\p{L}\p{N}]+").Where(word => word.Length > 2).Distinct().ToArray();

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

internal static class SheetContrast
{
    internal static bool HighContrastOn(this Windows.UI.ViewManagement.UISettings _) =>
        new Windows.UI.ViewManagement.AccessibilitySettings().HighContrast;
}
