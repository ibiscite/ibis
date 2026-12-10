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

        var content = new StackPanel { Spacing = 8 };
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
            Title = review.Target,
            Content = content,
            PrimaryButtonText = review.SaveLabel,
            CloseButtonText = review.CancelLabel,
            DefaultButton = ContentDialogButton.Close,
        };
        reviewingAddition = true;
        try
        {
            var choice = await dialog.ShowAsync();
            if (IsCurrent(source, input))
                SubmitAct(choice == ContentDialogResult.Primary
                    ? new PickerIntentConfirmLookup(review.Confirm)
                    : new PickerIntentCancelLookupPreview());
        }
        finally
        {
            reviewingAddition = false;
        }
    }
}
