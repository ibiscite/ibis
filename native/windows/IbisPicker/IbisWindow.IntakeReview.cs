using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using System.Runtime.InteropServices;
using Windows.ApplicationModel.DataTransfer;

namespace IbisPicker;

public sealed partial class IbisWindow
{
    internal void AddReference() => RunWhenReady((client, _) => IntakeReviewAsync(client, [], ""));

    private void PasteIntake() => RunWhenReady(async (client, _) =>
    {
        try
        {
            var data = Clipboard.GetContent();
            if (data.Contains(StandardDataFormats.StorageItems))
            {
                var files = await data.GetStorageItemsAsync();
                await IntakeReviewAsync(client, files.Select(f => f.Path).Where(p => p.Length > 0).ToArray(), "");
            }
            else if (data.Contains(StandardDataFormats.Text))
                await IntakeReviewAsync(client, [], await data.GetTextAsync());
        }
        catch (OperationCanceledException) { }
        catch (COMException) { ShowProblem(SettingsDeclaration.Text("requestFailed")); }
    });

    /// <summary>What a person decided for one row of a review. It outlives the row's controls.</summary>
    private sealed class IntakeLine(IntakeRow row, int index)
    {
        internal IntakeRow Row { get; } = row;
        internal bool Picked { get; set; } = row.State == IntakeState.Selected;
        internal string Title { get; set; } = "";
        internal bool Open { get; set; }
        internal ulong Index { get; } = (ulong)index;
    }

    /// <summary>Draws only the rows near the ones on screen: a whole library can be in one review.</summary>
    private sealed partial class ReviewRows(Action<StackPanel, object> draw) : IElementFactory
    {
        private readonly Stack<StackPanel> spare = new();

        public UIElement GetElement(ElementFactoryGetArgs args)
        {
            var panel = spare.TryPop(out var used) ? used : new StackPanel { Spacing = DesignTokens.GapRelated };
            draw(panel, args.Data);
            return panel;
        }

        public void RecycleElement(ElementFactoryRecycleArgs args)
        {
            var panel = (StackPanel)args.Element;
            panel.Children.Clear();
            spare.Push(panel);
        }
    }

    private static void DrawIntakeLine(StackPanel panel, IntakeLine line, string more, Action picked, string open, Action<ItemRef> show)
    {
        var row = line.Row;
        var check = new CheckBox { Content = ReviewText(row.Title), IsChecked = line.Picked, IsEnabled = row.State != IntakeState.Blocked };
        AutomationProperties.SetName(check, row.Title);
        check.Click += (_, _) =>
        {
            line.Picked = check.IsChecked == true;
            picked();
        };
        panel.Children.Add(check);
        panel.Children.Add(ReviewText(row.Reason));
        if (row.Existing is { } existing)
        {
            var button = new Button { Content = open };
            button.Click += (_, _) => show(existing);
            panel.Children.Add(button);
        }
        if (row.TitlePrompt is { } prompt)
        {
            var title = new TextBox { Header = prompt, Text = line.Title };
            title.TextChanged += (_, _) =>
            {
                line.Title = title.Text;
                picked();
            };
            panel.Children.Add(title);
        }
        if (row.Details.Length == 0) return;
        var details = new StackPanel { Spacing = DesignTokens.GapTight };
        foreach (var detail in row.Details)
            details.Children.Add(ReviewText($"{detail.Label}  {detail.Value}"));
        var expander = new Expander { Header = more, Content = details, IsExpanded = line.Open };
        expander.Expanding += (_, _) => line.Open = true;
        expander.Collapsed += (_, _) => line.Open = false;
        panel.Children.Add(expander);
    }

    private async Task IntakeReviewAsync(PickerEngine client, string[] paths, string text, bool dropped = false)
    {
        Navigation.SelectedItem = LibraryItem;
        var words = model!.Words;
        var content = new StackPanel { Spacing = DesignTokens.GapGroup };
        var dialog = ReferenceDialog(words.AddReference, content);
        dialog.CloseButtonText = words.Cancel;
        dialog.DefaultButton = ContentDialogButton.Primary;
        TextBlock failure = ReviewText("");
        failure.Visibility = Visibility.Collapsed;
        Func<HomeLibraryChange>? save = null;
        Func<HomeLibraryChange>? lookUp = null;
        if (paths.Length == 0 && string.IsNullOrWhiteSpace(text))
        {
            var input = new TextBox
            {
                PlaceholderText = words.ReferenceInput, AcceptsReturn = true,
                TextWrapping = TextWrapping.Wrap, MinHeight = 112, MaxHeight = 240,
            };
            AutomationProperties.SetName(input, words.ReferenceInput);
            content.Children.Add(failure);
            content.Children.Add(input);
            dialog.PrimaryButtonText = words.ReviewIntake;
            dialog.IsPrimaryButtonEnabled = false;
            void Ready() => dialog.IsPrimaryButtonEnabled = paths.Length > 0 || !string.IsNullOrWhiteSpace(input.Text);
            input.TextChanged += (_, _) => Ready();
            if (libraryView is { } library)
            {
                var buttons = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapRelated };
                var files = ReviewText("");
                content.Children.Add(buttons);
                content.Children.Add(files);
                Task Choose(bool folder)
                {
                    if (PickIntakeFiles(library.Words, folder) is { Length: > 0 } chosen)
                    {
                        paths = chosen;
                        files.Text = string.Join(", ", paths.Select(p => Path.GetFileName(p)));
                        Ready();
                    }
                    return Task.CompletedTask;
                }
                AddLibraryButton(buttons, library.Words.ImportFiles, () => Choose(false));
                AddLibraryButton(buttons, words.ChooseFolder, () => Choose(true));
            }
            dialog.StartIn(input);
            if (await dialog.ShowAsync() != ContentDialogResult.Primary) return;
            text = input.Text;
            save = () => new HomeLibraryChangeReadIntake(Paths: paths, Text: input.Text);
        }
        HomeLibraryChange change = dropped ? new HomeLibraryChangeDropFiles(paths)
            : new HomeLibraryChangeReadIntake(Paths: paths, Text: text);
        HomeLibraryChange? Next(ContentDialogResult button) => button switch
        {
            ContentDialogResult.Primary => save?.Invoke(),
            ContentDialogResult.Secondary => lookUp?.Invoke(),
            _ => null,
        };
        while (!closing.IsCancellationRequested)
        {
            var result = await JobAsync(client, new HomeWorkLibraryChange(change));
            if (result is HomeResultMerge merge)
            {
                await MergeReviewAsync(client, merge.Review);
                return;
            }
            if (result is HomeResultLibraryChanged saved)
            {
                await LibraryChangedAsync(client, saved);
                return;
            }
            if (result is null && save is not null)
            {
                // Nothing was read or saved. What the person typed or reviewed can be tried again.
                failure.Text = Problem.Title;
                failure.Visibility = Visibility.Visible;
                if (Next(await dialog.ShowAsync()) is not { } again) return;
                change = again;
                continue;
            }
            if (result is not HomeResultIntake { Review: var review }) return;
            content.Children.Clear();
            failure = ReviewText("");
            failure.Visibility = Visibility.Collapsed;
            content.Children.Add(failure);
            if (review.Message is { } message) content.Children.Add(ReviewText(message));
            var lines = review.Rows.Select((row, index) => new IntakeLine(row, index)).ToArray();
            bool NeedsTitle() => lines.Any(line => line.Picked && line.Row.TitlePrompt is not null);
            void EnableSave()
            {
                dialog.PrimaryButtonText = NeedsTitle() ? words.ReviewIntake : review.Save;
                dialog.IsPrimaryButtonEnabled = lines.Any(line => line.Picked)
                    && lines.All(line => !line.Picked || line.Row.TitlePrompt is null || !string.IsNullOrWhiteSpace(line.Title));
            }
            ItemRef? existing = null;
            content.Children.Add(new ItemsRepeater
            {
                Layout = new StackLayout { Spacing = DesignTokens.GapGroup }, ItemsSource = lines,
                ItemTemplate = new ReviewRows((panel, line) => DrawIntakeLine(panel, (IntakeLine)line, words.ReviewIntake, EnableSave,
                    words.OpenReference, item => { existing = item; dialog.Hide(); })),
            });
            EnableSave();
            dialog.SecondaryButtonText = review.LookUp ?? "";
            ulong[] Picks() => lines.Where(line => line.Picked).Select(line => line.Index).ToArray();
            lookUp = () => new HomeLibraryChangeLookUpIntake(Revision: review.Revision, Picks: Picks());
            save = () => NeedsTitle()
                ? new HomeLibraryChangeReviewTitles(Revision: review.Revision, Picks: Picks(),
                    Titles: lines.Where(line => line.Picked).Select(line => line.Title).ToArray())
                : new HomeLibraryChangeSaveIntake(Revision: review.Revision, Picks: Picks());
            var answer = await dialog.ShowAsync();
            if (existing is not null)
            {
                await OpenReferenceAsync(client, existing);
                return;
            }
            if (Next(answer) is not { } next) return;
            change = next;
        }
    }
}
