using CommunityToolkit.WinUI.Controls;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Automation.Provider;

namespace IbisPicker;

/// <summary>
/// A settings card that screen readers can press. The toolkit's own card says it can be invoked
/// and then fails, because its peer leaves out the provider.
/// </summary>
public sealed partial class PressCard : SettingsCard
{
    private Action? press;

    internal PressCard()
    {
        InitializeComponent();
        Click += (_, _) => press?.Invoke();
    }

    /// <summary>What pressing the whole card does, by pointer, key or screen reader.</summary>
    internal Action Press
    {
        set
        {
            press = value;
            IsClickEnabled = true;
        }
    }

    protected override AutomationPeer OnCreateAutomationPeer() => new Peer(this);

    private sealed partial class Peer(PressCard owner) : SettingsCardAutomationPeer(owner), IInvokeProvider
    {
        public void Invoke()
        {
            if (!IsEnabled())
                throw new ElementNotEnabledException();
            // The press can open a dialog, and the screen reader waits for this call.
            owner.DispatcherQueue.TryEnqueue(() => owner.press?.Invoke());
        }
    }
}
