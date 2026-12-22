using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;

namespace IbisPicker;

/// <summary>Expose the page and its text as a group, independently of the PDF image.</summary>
public sealed class PreviewPageGroup : Grid
{
    protected override AutomationPeer OnCreateAutomationPeer() => new PagePeer(this);

    private sealed class PagePeer(PreviewPageGroup owner) : FrameworkElementAutomationPeer(owner)
    {
        protected override AutomationControlType GetAutomationControlTypeCore() => AutomationControlType.Group;
    }
}
