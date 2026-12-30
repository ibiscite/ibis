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
    private string? citationProblem;
    private uint citationProblemPage;
    private string? citationRevision, announcedCitation;
    private Task formatting = Task.CompletedTask;
    private bool fillingPages;
    private Task? pageSubmission;
    private int actionTurn;

    private void AddPages()
    {
        pages.LostFocus += (_, _) => DismissPages();
        Notice.Closed += (_, _) => DismissPages();
        pages.PlaceholderText = Word("reader-printed-page");
        AutomationProperties.SetName(pages, pages.PlaceholderText);
        AutomationProperties.SetAutomationId(pages, "PreviewPages");
        ToolTipService.SetToolTip(since, Word("preview-since-cited"));
        AutomationProperties.SetHelpText(since, Word("preview-since-cited"));
        since.Click += (_, _) => _ = RunAction("cite-through");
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
            if (fillingPages || screen is null) return;
            citationRevision = null;
            actionTurn++;
            citationTurn++;
            _ = Step(new PreviewWireInputField(NumberShown, pages.Text), false);
        };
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
        if (CanCite && screen?.Submit == PreviewWireAction.Cite && document is { Reference: not null } opened)
            formatting = FormatCitation(opened, turn);
    }

    private async Task FormatCitation(WinPreviewDoc opened, int turn)
    {
        bool Current() => turn == citationTurn && opened.SameHandle(document) && !lifetime.IsCancellationRequested;
        try
        {
            await Task.Delay(80, lifetime.Token);
            if (!Current()) return;
            var work = engine.ActionReply(opened.Doc, "cite", place.Page,
                selection?.Id, lifetime.Token, preview: true, screen: NumberShown);
            if (await Task.WhenAny(work, Task.Delay(170, lifetime.Token)) != work && Current())
                Citation.Text = Word("preview-loading");
            var reply = await work;
            if (!Current()) return;
            if (reply is PreviewWireReplyCitation result)
            {
                Relabel(result.Relabeled);
                if (citationProblem is not null && Notice.Message == citationProblem) Notice.IsOpen = false;
                citationProblem = null;
                Citation.Text = result.Text;
                if (announcedCitation != result.Text)
                {
                    announcedCitation = result.Text;
                    FrameworkElementAutomationPeer.CreatePeerForElement(Citation)?.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
                }
                ToolTipService.SetToolTip(Citation, result.Text);
                CiteButton.Content = result.Label;
                citationRevision = result.Revision;
                _ = Step(new PreviewWireInputShow(), false);
                CiteButton.IsEnabled = CanCite;
            }
            else if (reply is PreviewWireReplyEffect { Value: PreviewWireEffectPage problem } unnumbered)
            {
                Relabel(unnumbered.Relabeled);
                ShowCitationProblem(problem.Problem);
                _ = Step(new PreviewWireInputShow(), false);
            }
        }
        catch (OperationCanceledException) { }
        catch (Exception error) when (PickerWindow.IsEngineError(error))
        {
            if (Current()) ShowCitationProblem(error is PickerRequestException refusal ? refusal.Error.Text : Word("requestFailed"));
        }
    }

    // The line beside the button has room for a citation, not for a reason.
    private void ShowCitationProblem(string text)
    {
        Citation.Text = " ";
        if (Notice.IsOpen && Notice.Message == citationProblem && citationProblemPage == place.Page &&
            citationProblem.EndsWith(text, StringComparison.Ordinal))
            return;
        // Why this page opened stays readable above it.
        citationProblem = Notice is { IsOpen: true, Severity: InfoBarSeverity.Informational, Message: { Length: > 0 } said }
            ? said + Environment.NewLine + text : text;
        citationProblemPage = place.Page;
        SetNotice(citationProblem, InfoBarSeverity.Warning);
    }

    private void DrawFooter(PreviewWireScreen next, PreviewWireScreen? old)
    {
        if (pages.Text != next.Field)
        {
            fillingPages = true;
            pages.Text = next.Field;
            fillingPages = false;
        }
        if (old?.Number != next.Number || old.Field != next.Field || old.Submit != next.Submit
            || old.CanCite != next.CanCite || old.Selection?.Id != next.Selection?.Id)
            RefreshCitation();
        Quotation.Opacity = next.Quote ? 1 : 0;
        Quotation.IsTabStop = Quotation.IsHitTestVisible = next.Quote;
        AutomationProperties.SetAccessibilityView(Quotation, next.Quote ? AccessibilityView.Content : AccessibilityView.Raw);
        since.Content = next.Through ?? "";
        since.Visibility = next.Through is null ? Visibility.Collapsed : Visibility.Visible;
    }

    private void DismissPages()
    {
        if (screen?.Submit == PreviewWireAction.Resume) _ = Step(new PreviewWireInputDismiss(NumberShown), false);
    }
}
