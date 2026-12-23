using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace IbisPicker;

/// The page field beside Cite, already filled when the page's number is known.
/// What a person types stays until the page or the selection changes.
public sealed partial class PreviewWindow
{
    private readonly TextBox pages = new() { Width = 110, MaxLength = 128, VerticalAlignment = VerticalAlignment.Center };
    private readonly HyperlinkButton since = new() { Visibility = Visibility.Collapsed };
    private string filledPages = "";

    private void AddPages()
    {
        pages.PlaceholderText = Word("reader-printed-page");
        AutomationProperties.SetName(pages, pages.PlaceholderText);
        AutomationProperties.SetAutomationId(pages, "PreviewPages");
        ToolTipService.SetToolTip(since, Word("preview-since-cited"));
        AutomationProperties.SetHelpText(since, Word("preview-since-cited"));
        since.Click += (_, _) => pages.Text = (string)since.Content;
        pages.TextChanged += (_, _) => OfferSince();
        Toolbar.PrimaryCommands.Add(new AppBarElementContainer
        {
            VerticalContentAlignment = VerticalAlignment.Center,
            Content = new StackPanel
            {
                Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapTight, Children = { since, pages },
            },
        });
    }

    private void FillPages(bool again)
    {
        string known = selection?.Pages ?? page?.Label ?? "";
        if (again || pages.Text == filledPages)
            pages.Text = known;
        filledPages = known;
        OfferSince();
    }

    /// The pages from the last citation through this one.
    private void OfferSince()
    {
        string? through = selection is null ? page?.Through : null;
        since.Content = through ?? "";
        since.Visibility = through is null || through == pages.Text ? Visibility.Collapsed : Visibility.Visible;
    }

    /// Left out, the core cites the number it has.
    private string? TypedPages(string action)
    {
        bool unread = selection is null && page?.Page != place.Page;
        bool filled = pages.Text == filledPages && pages.Text.Length > 0;
        return action is "cite" or "cite-through" or "copy-with-citation" && !unread && !filled ? pages.Text : null;
    }

    private void AskPages(string problem)
    {
        SetNotice(problem);
        pages.Focus(FocusState.Programmatic);
    }
}
