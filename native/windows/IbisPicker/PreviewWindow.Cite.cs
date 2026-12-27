using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace IbisPicker;

/// The page field beside Cite, already filled when the page's number is known.
/// What a person types stays until the page or the selection changes.
public sealed partial class PreviewWindow
{
    private const int CiteOverflowOrder = 4;
    private readonly TextBox pages = new() { Width = 110, MaxLength = 128, VerticalAlignment = VerticalAlignment.Center };
    private readonly HyperlinkButton since = new() { Visibility = Visibility.Collapsed };
    /// Null until the page has loaded.
    private string? filledPages;

    private void AddPages()
    {
        pages.PlaceholderText = Word("reader-printed-page");
        AutomationProperties.SetName(pages, pages.PlaceholderText);
        AutomationProperties.SetAutomationId(pages, "PreviewPages");
        ToolTipService.SetToolTip(since, Word("preview-since-cited"));
        AutomationProperties.SetHelpText(since, Word("preview-since-cited"));
        since.Click += (_, _) => _ = RunAction("cite-through", asShown: true);
        Toolbar.PrimaryCommands.Add(new AppBarElementContainer
        {
            DynamicOverflowOrder = CiteOverflowOrder,
            VerticalContentAlignment = VerticalAlignment.Center,
            Content = new StackPanel
            {
                Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapTight, Children = { since, pages },
            },
        });
    }

    /// `again` when the page or the selection changed.
    private void FillPages(bool again)
    {
        bool onPassage = passage.OnPage(place.Page);
        string? known = onPassage ? selection?.Pages : page?.Page == place.Page ? page.Label ?? "" : null;
        if (again || pages.Text == (filledPages ?? ""))
            pages.Text = known ?? "";
        filledPages = known;
        // The pages from the last citation through this one.
        string? through = !onPassage && page?.Page == place.Page ? page.Through : null;
        since.Content = through ?? "";
        since.Visibility = through is null ? Visibility.Collapsed : Visibility.Visible;
    }

    private void AskPages(string message, bool failed = false)
    {
        if (failed) ShowProblem(message);
        else SetNotice(message);
        pages.Focus(FocusState.Programmatic);
    }
}
