using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace IbisPicker;

public sealed partial class PickerWindow
{
    private bool reviewingAddition;

    private async Task ReviewAddition(PickerAdditionReview review, long source, long input)
    {
        if (reviewingAddition || layoutRoot is not { } root)
            return;

        var content = new StackPanel { Spacing = DesignTokens.GapRelated };
        content.Children.Add(new ScrollViewer
        {
            MaxHeight = 200,
            Content = new TextBlock
            {
                Text = review.Contents.Trim(),
                FontFamily = new FontFamily("Consolas"),
                TextWrapping = TextWrapping.Wrap,
                IsTextSelectionEnabled = true,
            },
        });
        if (review.Attachment is { } attachment)
            content.Children.Add(new TextBlock { Text = $"{review.AttachmentLabel} · {attachment}" });

        var dialog = new ContentDialog
        {
            XamlRoot = root,
            RequestedTheme = Layout.ActualTheme,
            Title = review.Target,
            Content = content,
            PrimaryButtonText = review.CiteLabel ?? review.SaveLabel,
            SecondaryButtonText = review.CiteLabel is null ? "" : review.SaveLabel,
            CloseButtonText = review.CancelLabel,
            DefaultButton = screen?.EnterAction == PickerEnterAction.ConfirmAddition
                ? ContentDialogButton.Primary : ContentDialogButton.None,
        };
        PickerKeys.AnswerOnlyNewReturn(dialog);
        reviewingAddition = true;
        try
        {
            Resize();
            var choice = await dialog.ShowAsync();
            if (!IsCurrent(source, input) || screen?.Addition?.Review?.Confirm != review.Confirm)
                return;
            if (choice == ContentDialogResult.None)
                SubmitAct(new PickerIntentCancelLookupPreview());
            // The press Return sends: the engine saves, then hands back the citation where one can follow.
            else if (choice == ContentDialogResult.Primary && screen?.EnterAction == PickerEnterAction.ConfirmAddition)
                Press(runAction: true);
            else
                SubmitAct(new PickerIntentConfirmLookup(review.Confirm));
        }
        finally
        {
            reviewingAddition = false;
            if (!closing.IsCancellationRequested && AppWindow.IsVisible)
                Resize();
            // The shortcut was pressed in another window meanwhile. Saving comes first, and a
            // refused one goes back to the review.
            if (capture != openedFor)
                Enqueue(_ =>
                {
                    if (capture != openedFor && AppWindow.IsVisible && screen?.Addition?.Review is null)
                        OpenForTarget();
                    return Task.CompletedTask;
                });
        }
    }
}
