using Microsoft.UI.Xaml;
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

    /// <summary>An addition that still waits for a yes is asked about first. The ones made since are a list of the Library.</summary>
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
                SystemActionResultAiAdditions { State: { Confirmation: { } request } state })
        {
            var body = new StackPanel { Spacing = DesignTokens.GapGroup };
            body.Children.Add(ReviewText(request.Explanation));
            if ((problem ?? state.ZoteroStatus) is { } status) body.Children.Add(ReviewText(status));
            var dialog = ReferenceDialog(request.Title, body);
            dialog.PrimaryButtonText = SettingsDeclaration.Text("aiConfirmAdd");
            dialog.SecondaryButtonText = SettingsDeclaration.Text("aiDontAdd");
            AiAdditionDecision decision;
            switch (await dialog.ShowAsync())
            {
                case ContentDialogResult.Primary: decision = new AiAdditionDecisionAdd(request.Id); break;
                case ContentDialogResult.Secondary: decision = new AiAdditionDecisionDontAdd(request.Id); break;
                default: return;
            }
            problem = null;
            // What could not be written still waits, so it is asked about again with the reason.
            try { await client.SystemReferenceChangeAsync(new SystemReferenceChangeReviewAiAddition(decision), closing.Token); }
            catch (PickerRequestException refusal) when (!refusal.ClosesConnection) { problem = refusal.Error.Text; }
        }
    }
}
