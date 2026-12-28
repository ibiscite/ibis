using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace IbisPicker;

public sealed partial class IbisWindow
{
    // A tray or picker command can arrive before Navigation loads or during a Home job.
    private void RunWhenReady(Func<PickerEngine, HomeWords, Task> command)
    {
        if (busy || model is null)
            pendingCommand = command;
        else
            _ = RunAsync(client => command(client, model.Words));
    }

    private ContentDialog ReferenceDialog(string title, FrameworkElement content) => new()
    {
        XamlRoot = Navigation.XamlRoot,
        RequestedTheme = Navigation.ActualTheme,
        Title = title,
        Content = new ScrollViewer { Content = content, MaxHeight = Navigation.ActualHeight * 0.6 },
        CloseButtonText = SettingsDeclaration.Text("cancel"),
    };

    /// <summary>Review pending requests together before showing additions already in the Library.</summary>
    internal void ReviewAiAdditions()
    {
        var list = new HomeLibraryListIdAddedByAi();
        if (model is null) libraryQuery = new(0, "", list);
        RunWhenReady(async (client, _) =>
        {
            await ConfirmAdditionsAsync(client);
            await ShowLibraryListAsync(client, list);
        });
    }

    private async Task ConfirmAdditionsAsync(PickerEngine client)
    {
        string? problem = null;
        while (!closing.IsCancellationRequested &&
            await client.SystemActionAsync(new SystemActionAiAdditions(0), closing.Token) is
                SystemActionResultAiAdditions { State: { Confirmations.Length: > 0 } state })
        {
            var body = new StackPanel { Spacing = DesignTokens.GapGroup };
            if ((problem ?? state.ZoteroStatus) is { } status) body.Children.Add(ReviewText(status));
            var dialog = ReferenceDialog(state.Label, body);
            AiAdditionDecision? decision = null;
            foreach (var request in state.Confirmations)
            {
                var row = new StackPanel { Spacing = DesignTokens.GapRelated };
                row.Children.Add(ReviewText(request.Title));
                row.Children.Add(ReviewText(request.Explanation));
                var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapRelated };
                void Choice(string key, AiAdditionDecision answer)
                {
                    var button = new Button { Content = SettingsDeclaration.Text(key) };
                    AutomationProperties.SetHelpText(button, request.Explanation);
                    button.Click += (_, _) =>
                    {
                        if (decision is not null) return;
                        decision = answer;
                        dialog.Hide();
                    };
                    actions.Children.Add(button);
                }
                Choice("aiDontAdd", new AiAdditionDecisionDontAdd(request.Id));
                Choice("aiConfirmAdd", new AiAdditionDecisionAdd(request.Id));
                row.Children.Add(actions);
                body.Children.Add(row);
            }
            await dialog.ShowAsync();
            if (decision is null) return;
            problem = null;
            // What could not be written still waits, so it is asked about again with the reason.
            try { await client.SystemReferenceChangeAsync(new SystemReferenceChangeReviewAiAddition(decision), closing.Token); }
            catch (PickerRequestException refusal) when (!refusal.ClosesConnection) { problem = refusal.Error.Text; }
        }
    }
}
