using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using System.Collections.ObjectModel;

namespace IbisPicker;

public sealed partial class IbisWindow
{
    private string? PickMergeFile(string[] extensions, string prompt)
    {
        try
        {
            return LibraryFilePicker.Pick(this, extensions, null, button: prompt.TrimEnd('…'));
        }
        catch (Exception error) when (PickerWindow.IsShellError(error))
        {
            ShowProblem(SettingsDeclaration.Text("requestFailed"));
            return null;
        }
    }

    private static IEnumerable<object> MergeRows(HomeMergeView review)
    {
        foreach (var pair in review.Clashes) yield return pair;
        foreach (var note in review.Notes) yield return note;
        foreach (var place in review.Places) yield return place;
        foreach (var line in review.Lines) yield return line;
        foreach (var note in review.OnlyYours) yield return note;
        if (review.Formatting is { } formatting) yield return formatting;
    }

    private static bool SameMergeRow(object old, object current)
    {
        if (Equals(old, current)) return true;
        // Empty arrays from separate replies need not have the same identity.
        return old is HomeMergeLine { Details: { } a } before
            && current is HomeMergeLine { Details: { } b } after
            && a.SequenceEqual(b) && (before with { Details = b }) == after;
    }

    private static void DrawMergeRow(StackPanel panel, object row, Action<StackPanel, CheckBox, HomeMergeLine> bind)
    {
        switch (row)
        {
            case HomeMergeClash pair:
                panel.Children.Add(ReviewText(pair.Heading));
                panel.Children.Add(ReviewText(pair.Ours));
                panel.Children.Add(ReviewText(pair.Theirs));
                break;
            case HomeMergePlace place:
                panel.Children.Add(ReviewText(place.Location));
                panel.Children.Add(ReviewText(place.Before));
                panel.Children.Add(ReviewText(place.After));
                break;
            case HomeMergeLine line:
                var title = ReviewText(line.Label);
                title.IsTextSelectionEnabled = false;
                var check = new CheckBox { Content = title, IsEnabled = line.Enabled, IsChecked = line.Taken };
                AutomationProperties.SetName(check, line.Label);
                panel.Children.Add(check);
                bind(panel, check, line);
                break;
            case string note:
                panel.Children.Add(ReviewText(note));
                break;
        }
    }

    // Keep one dialog and one scroll position. The repeater creates controls only
    // in view. Each request uses the revision of the last answer drawn here.
    private async Task MergeReviewAsync(PickerEngine client, HomeMergeView review)
    {
        Navigation.SelectedItem = LibraryItem;
        var content = new StackPanel { Spacing = DesignTokens.GapGroup };
        var source = libraryGeneration;
        var dialog = ReferenceDialog(review.Heading, content);
        mergeDialog = dialog;
        var message = ReviewText("");
        AutomationProperties.SetLiveSetting(message, Microsoft.UI.Xaml.Automation.Peers.AutomationLiveSetting.Polite);
        content.Children.Add(message);
        var rows = new ObservableCollection<object>(MergeRows(review));
        var next = new TaskCompletionSource<HomeLibraryChange>(TaskCreationOptions.RunContinuationsAsynchronously);
        ulong? focus = review.Lines.FirstOrDefault(line => line.Enabled)?.Id;
        void Bind(StackPanel panel, CheckBox check, HomeMergeLine line)
        {
            if (line.Enabled && line.Id == focus)
            {
                focus = null;
                check.Loaded += (_, _) => check.Focus(FocusState.Keyboard);
            }
            check.Click += (_, _) =>
            {
                check.IsChecked = line.Taken;
                next.TrySetResult(new HomeLibraryChangeToggleMerge(line.Id, review.Revision));
            };
            if (line.Details is not { } lines) return;
            var details = new StackPanel { Spacing = DesignTokens.GapRelated };
            foreach (string text in lines) details.Children.Add(ReviewText(text));
            var disclosure = new Expander { Header = review.DetailsLabel, Content = details, IsExpanded = lines.Length > 0 };
            AutomationProperties.SetName(disclosure, $"{review.DetailsLabel} {line.Label}");
            void ToggleDetails() => next.TrySetResult(new HomeLibraryChangeMergeDetails(line.Id, review.Revision));
            disclosure.Expanding += (_, _) => { if (lines.Length == 0) ToggleDetails(); };
            disclosure.Collapsed += (_, _) => { if (lines.Length > 0) ToggleDetails(); };
            panel.Children.Add(disclosure);
        }
        var list = new ItemsRepeater
        {
            Layout = new StackLayout { Spacing = DesignTokens.GapRelated },
            ItemsSource = rows,
            ItemTemplate = new ReviewRows((panel, row) => DrawMergeRow(panel, row, Bind)),
        };
        content.Children.Add(list);
        dialog.DefaultButton = ContentDialogButton.Primary;
        dialog.PrimaryButtonClick += (_, args) =>
        {
            args.Cancel = true;
            next.TrySetResult(new HomeLibraryChangeApplyMerge(review.Revision));
        };
        dialog.SecondaryButtonClick += (_, args) =>
        {
            args.Cancel = true;
            if (review.ChooseText is { } prompt)
            {
                if (PickMergeFile(review.TextExtensions, prompt) is { } file)
                    next.TrySetResult(new HomeLibraryChangePreviewMergeText(review.Revision, file));
            }
            else if (review.Back is not null)
                next.TrySetResult(new HomeLibraryChangePreviewMergeText(review.Revision));
        };
        bool waiting = false;
        dialog.Closing += (_, args) => args.Cancel = waiting && source == libraryGeneration && !closing.IsCancellationRequested;
        void Draw(string? error)
        {
            dialog.Title = review.Heading;
            dialog.CloseButtonText = review.Cancel;
            dialog.PrimaryButtonText = review.Apply;
            dialog.IsPrimaryButtonEnabled = review.CanApply;
            dialog.SecondaryButtonText = review.ChooseText ?? review.Back ?? "";
            dialog.IsSecondaryButtonEnabled = true;
            message.Text = error ?? review.Message ?? "";
            message.Visibility = message.Text.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        }
        Draw(null);
        async Task ShowAsync()
        {
            await dialog.ShowAsync();
        }
        var shown = ShowAsync();
        HomeResultLibraryChanged? saved = null;
        try
        {
            while (await Task.WhenAny(shown, next.Task) != shown)
            {
                waiting = true;
                list.IsHitTestVisible = false;
                dialog.IsPrimaryButtonEnabled = dialog.IsSecondaryButtonEnabled = false;
                var request = await next.Task;
                if (source != libraryGeneration) break;
                var answer = await JobAsync(client, new HomeWorkLibraryChange(request));
                if (source != libraryGeneration) break;
                waiting = false;
                list.IsHitTestVisible = true;
                if (answer is HomeResultLibraryChanged changed)
                {
                    saved = changed;
                    break;
                }
                if (answer is HomeResultMerge updated)
                {
                    review = updated.Review;
                    focus = request is HomeLibraryChangeToggleMerge tick && review.Message is null
                        ? tick.Id : review.Lines.FirstOrDefault(line => line.Enabled)?.Id;
                    var current = MergeRows(review).ToArray();
                    if (current.Length != rows.Count)
                    {
                        rows = new ObservableCollection<object>(current);
                        list.ItemsSource = rows;
                    }
                    else
                    {
                        for (int i = 0; i < rows.Count; i++)
                            if (!SameMergeRow(rows[i], current[i])) rows[i] = current[i];
                    }
                }
                next = new(TaskCreationOptions.RunContinuationsAsynchronously);
                Draw(answer is null ? Problem.Title : null);
                if (answer is null) Problem.IsOpen = false;
                if ((request is HomeLibraryChangePreviewMergeText || message.Visibility == Visibility.Visible)
                    && dialog.Content is ScrollViewer scroll)
                    scroll.ChangeView(null, 0, null, true);
            }
        }
        finally
        {
            waiting = false;
            mergeDialog = null;
            if (!shown.IsCompleted) dialog.Hide();
            await shown;
        }
        if (saved is null || source != libraryGeneration) return;
        ClearLibraryReport();
        await LibraryChangedAsync(client, saved);
        if (source != libraryGeneration) return;
        LibraryStatus.Text = "";
        receipt = saved.Undo is { } undo ? new MergeUndo(undo) : null;
        ShowReceipt(saved.Message);
    }
}
