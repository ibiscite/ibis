using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;

namespace IbisPicker;

/// The page field beside Cite, already filled when the page's number is known.
/// What a person types stays until the page or the selection changes.
public sealed partial class PreviewWindow
{
    private int citationTurn;
    private string? citationRevision, announcedCitation;
    private Task formatting = Task.CompletedTask;
    /// Null until the page has loaded.
    private string? filledPages;
    private bool editedPages, fillingPages;
    private PreviewWirePageField PageInput => new(pages.Text, editedPages && pages.Text.Length > 0 ? "" : filledPages);

    private string CitationAction => selection is not null && !passage.OnPage(place.Page) ? "cite-page" : "cite";
    private (int Navigation, int Selection, bool Passage)? pagePrompt;
    private Task? pageSubmission;
    private int actionTurn;
    private bool AskingForPassage => pagePrompt is { Passage: true } prompt
        && prompt.Navigation == navigationTurn && prompt.Selection == passage.Turn;

    private void AddPages()
    {
        pages.LostFocus += (_, _) => DismissPages();
        Notice.Closed += (_, _) => DismissPages();
        pages.PlaceholderText = Word("reader-printed-page");
        AutomationProperties.SetName(pages, pages.PlaceholderText);
        AutomationProperties.SetAutomationId(pages, "PreviewPages");
        ToolTipService.SetToolTip(since, Word("preview-since-cited"));
        AutomationProperties.SetHelpText(since, Word("preview-since-cited"));
        since.Click += (_, _) => _ = RunAction("cite-through", asShown: true);
        PageLabel.Text = Word("readerPage");
        Quotation.Content = Word("preview-copy-with-citation");
        Quotation.Click += (_, _) => _ = RunAction("copy-with-citation");
        CiteButton.Content = Word("preview-cite");
        CiteButton.Click += (_, _) => _ = RunAction("cite");
        Footer.SizeChanged += (_, _) => FitCitation();
        CitationControls.SizeChanged += (_, _) => FitCitation();
        Quotation.SizeChanged += (_, _) => FitCitation();
        pages.TextChanging += (_, _) =>
        {
            if (!fillingPages) editedPages = true;
        };
        pages.TextChanged += (_, _) => RefreshCitation();
    }

    private void FitCitation()
    {
        double width = Footer.ActualWidth - Footer.Padding.Left - Footer.Padding.Right;
        double controls = CitationControls.ActualWidth + Quotation.ActualWidth + Footer.ColumnSpacing;
        bool split = width < controls;
        bool narrow = width < controls + Footer.ColumnSpacing + Citation.FontSize * 15 * new Windows.UI.ViewManagement.UISettings().TextScaleFactor;
        Footer.MinHeight = narrow ? 68 : 52;
        Grid.SetColumnSpan(Citation, split ? 2 : narrow ? 3 : 1);
        Grid.SetRow(SecondaryAction, narrow && !split ? 1 : 0);
        Grid.SetColumn(SecondaryAction, split ? 2 : narrow ? 0 : 1);
        Grid.SetRow(CitationControls, narrow ? 1 : 0);
        Grid.SetColumn(CitationControls, split ? 0 : 2);
        Grid.SetColumnSpan(CitationControls, split ? 3 : 1);
    }

    private async Task ConfirmCopy()
    {
        var label = CiteButton.Content;
        string copied = Word("preview-copied");
        if (Equals(label, copied)) return;
        CiteButton.MinWidth = CiteButton.ActualWidth;
        CiteButton.Content = copied;
        FrameworkElementAutomationPeer.CreatePeerForElement(CiteButton)?.RaiseNotificationEvent(
            AutomationNotificationKind.ActionCompleted, AutomationNotificationProcessing.MostRecent, copied, "PreviewCopy");
        try { await Task.Delay(1500, lifetime.Token); }
        catch (OperationCanceledException) { return; }
        if (Equals(CiteButton.Content, copied)) CiteButton.Content = label;
        CiteButton.MinWidth = 0;
    }

    internal void PickerChanged()
    {
        if (origin is not null) RefreshCitation();
    }

    private void RefreshCitation(bool keepingText = false)
    {
        citationRevision = null;
        CiteButton.IsEnabled = CanCite && document?.LinkLabel is not null;
        if (document?.LinkLabel is not null) CiteButton.Content = Word("preview-cite");
        if (!keepingText) Citation.Text = document?.LinkLabel is null ? " " : Word("preview-unlinked");
        ToolTipService.SetToolTip(Citation, null);
        int turn = ++citationTurn;
        if (!selectionBlocked && !AskingForPassage && document is { Reference: not null } opened && (filledPages is not null || pages.Text.Length > 0))
            formatting = FormatCitation(opened, turn);
    }

    private async Task FormatCitation(WinPreviewDoc opened, int turn)
    {
        bool Current() => turn == citationTurn && opened.SameHandle(document) && !lifetime.IsCancellationRequested;
        try
        {
            await Task.Delay(80, lifetime.Token);
            if (!Current()) return;
            var work = engine.ActionReply(opened.Doc, CitationAction, place.Page, PageInput,
                selection?.Id, lifetime.Token, preview: true);
            if (await Task.WhenAny(work, Task.Delay(170, lifetime.Token)) != work && Current())
                Citation.Text = Word("preview-loading");
            var reply = await work;
            if (!Current()) return;
            if (reply is PreviewWireReplyCitation result)
            {
                Citation.Text = result.Text;
                if (announcedCitation != result.Text)
                {
                    announcedCitation = result.Text;
                    FrameworkElementAutomationPeer.CreatePeerForElement(Citation)?.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
                }
                ToolTipService.SetToolTip(Citation, result.Text);
                CiteButton.Content = result.Label;
                citationRevision = result.Revision;
                CiteButton.IsEnabled = CanCite;
            }
            else if (reply is PreviewWireReplyEffect { Value: PreviewWireEffectPage problem })
            {
                Citation.Text = problem.Problem;
                if (pages.Text != filledPages) pages.Focus(FocusState.Programmatic);
            }
        }
        catch (OperationCanceledException) { }
        catch (Exception error) when (PickerWindow.IsEngineError(error))
        {
            if (Current()) Citation.Text = error is PickerRequestException refusal ? refusal.Error.Text : Word("requestFailed");
        }
    }

    /// `again` when the page or the selection changed.
    private void FillPages(bool again)
    {
        bool onPassage = passage.OnPage(place.Page) || AskingForPassage;
        string? known = selectionBlocked ? null : onPassage ? selection?.Pages : page?.Page == place.Page ? page.Label ?? "" : null;
        if (again) editedPages = false;
        if (!editedPages && pages.Text != (known ?? ""))
        {
            fillingPages = true;
            pages.Text = known ?? "";
            fillingPages = false;
        }
        bool refresh = again || filledPages != known;
        filledPages = known;
        if (refresh) RefreshCitation();
        bool quote = selection?.Text.Length > 0;
        Quotation.Opacity = quote ? 1 : 0;
        Quotation.IsTabStop = Quotation.IsHitTestVisible = quote;
        AutomationProperties.SetAccessibilityView(Quotation, quote
            ? Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Content
            : Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw);
        // The pages from the last citation through this one.
        string? through = !selectionBlocked && !quote && !onPassage && page?.Page == place.Page ? page.Through : null;
        since.Content = through ?? "";
        since.Visibility = through is null ? Visibility.Collapsed : Visibility.Visible;
    }

    private void DismissPages()
    {
        bool restore = AskingForPassage;
        pagePrompt = null;
        if (restore) FillPages(true);
    }

    private void AskPages(string message, bool failed = false, bool forSelection = false)
    {
        pagePrompt = failed ? (navigationTurn, passage.Turn, forSelection && !passage.OnPage(place.Page)) : null;
        if (!failed || AskingForPassage) FillPages(true);
        if (failed) ShowProblem(message);
        else SetNotice(message);
        pages.Focus(FocusState.Programmatic);
    }
}
