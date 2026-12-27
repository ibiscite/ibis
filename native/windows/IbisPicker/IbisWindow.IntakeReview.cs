using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using System.Runtime.InteropServices;
using Windows.ApplicationModel.DataTransfer;

namespace IbisPicker;

public sealed partial class IbisWindow
{
    private ContentDialog? intakeDialog;

    internal void AddReference() => RunWhenReady((client, _) => IntakeReviewAsync(client, [], ""));

    private void PasteIntake() => RunWhenReady(async (client, _) =>
    {
        try
        {
            var source = libraryGeneration;
            var data = Clipboard.GetContent();
            if (data.Contains(StandardDataFormats.StorageItems))
            {
                var files = await data.GetStorageItemsAsync();
                if (source != libraryGeneration) return;
                await IntakeReviewAsync(client, files.Select(f => f.Path).Where(p => p.Length > 0).ToArray(), "");
            }
            else if (data.Contains(StandardDataFormats.Text))
            {
                var text = await data.GetTextAsync();
                if (source == libraryGeneration) await IntakeReviewAsync(client, [], text);
            }
        }
        catch (OperationCanceledException) { }
        catch (COMException) { ShowProblem(SettingsDeclaration.Text("requestFailed")); }
    });

    /// <summary>What a person decided for one row of a review. It outlives the row's controls.</summary>
    private sealed class IntakeLine(IntakeRow row, int index)
    {
        internal IntakeRow Row { get; } = row;
        internal bool Picked { get; set; } = row.State == IntakeState.Selected;
        internal string Title { get; set; } = row.Draft;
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

    private static void DrawIntakeLine(StackPanel panel, IntakeLine line, Action picked, Action<IntakeLine>? inspect)
    {
        var row = line.Row;
        if (row.Heading.Length > 0) panel.Children.Add(ReviewText(row.Heading));
        var pair = new Grid();
        pair.ColumnDefinitions.Add(new() { Width = GridLength.Auto });
        pair.ColumnDefinitions.Add(new() { Width = new(1, GridUnitType.Star) });
        var check = new CheckBox { IsChecked = line.Picked, IsEnabled = row.State != IntakeState.Blocked, MinWidth = 0 };
        AutomationProperties.SetName(check, row.Title);
        check.Click += (_, _) =>
        {
            line.Picked = check.IsChecked == true;
            inspect?.Invoke(line);
            picked();
        };
        pair.Children.Add(check);
        var title = new TextBlock { Text = row.Title, TextWrapping = TextWrapping.Wrap, MaxLines = 2 };
        FrameworkElement paper = title;
        if (inspect is not null)
        {
            var button = new Button { Content = title, HorizontalAlignment = HorizontalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Left };
            button.Click += (_, _) => inspect(line);
            paper = button;
        }
        Grid.SetColumn(paper, 1);
        pair.Children.Add(paper);
        panel.Children.Add(pair);
        if (row.Reason.Length > 0) panel.Children.Add(ReviewText(row.Reason));
    }

    private async Task IntakeReviewAsync(PickerEngine client, string[] paths, string text, bool dropped = false)
    {
        var source = libraryGeneration;
        Navigation.SelectedItem = LibraryItem;
        var words = model!.Words;
        var content = new StackPanel { Spacing = DesignTokens.GapGroup };
        var dialog = ReferenceDialog(words.AddReference, content);
        async Task<ContentDialogResult> ShowAsync()
        {
            if (source != libraryGeneration) return ContentDialogResult.None;
            intakeDialog = dialog;
            try { return await dialog.ShowAsync(); }
            finally { intakeDialog = null; }
        }
        dialog.Resources["ContentDialogMaxWidth"] = 760d;
        dialog.CloseButtonText = words.Cancel;
        dialog.DefaultButton = ContentDialogButton.Primary;
        TextBlock failure = ReviewText("");
        failure.Visibility = Visibility.Collapsed;
        Func<HomeLibraryChange>? save = null;
        Func<HomeLibraryChange>? lookUp = null;
        if (paths.Length == 0 && string.IsNullOrWhiteSpace(text))
        {
            if (overview is { } current) content.Children.Add(ReviewText(current.Name));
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
            if (await ShowAsync() != ContentDialogResult.Primary) return;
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
        while (!closing.IsCancellationRequested && source == libraryGeneration)
        {
            var result = await JobAsync(client, new HomeWorkLibraryChange(change));
            if (source != libraryGeneration) return;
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
                if (Next(await ShowAsync()) is not { } again) return;
                change = again;
                continue;
            }
            if (result is not HomeResultIntake { Review: var review }) return;
            content.Children.Clear();
            failure = ReviewText("");
            failure.Visibility = Visibility.Collapsed;
            content.Children.Add(failure);
            content.Children.Add(ReviewText(review.Save));
            if (review.Message is { } message) content.Children.Add(ReviewText(message));
            var lines = review.Rows.Select((row, index) => new IntakeLine(row, index)).ToArray();
            var limit = ReviewText(review.LimitMessage);
            content.Children.Add(limit);
            bool NeedsTitle() => lines.Any(line => line.Picked && line.Row.TitlePrompt is not null);
            void EnableSave()
            {
                ulong count = lines.Aggregate(0UL, (sum, line) => sum + (line.Picked ? line.Row.Weight : 0));
                limit.Visibility = count > review.Limit ? Visibility.Visible : Visibility.Collapsed;
                dialog.PrimaryButtonText = NeedsTitle() ? words.ReviewIntake : count == 0 ? words.AddReference : review.SaveCount.Replace("%n", count.ToString());
                dialog.IsPrimaryButtonEnabled = count > 0 && count <= review.Limit
                    && lines.All(line => !line.Picked || line.Row.TitlePrompt is null || !string.IsNullOrWhiteSpace(line.Title));
            }
            var panes = new Grid { Height = Math.Min(340, Navigation.ActualHeight * 0.42), ColumnSpacing = DesignTokens.GapGroup };
            panes.ColumnDefinitions.Add(new() { Width = new(1, GridUnitType.Star) });
            var detail = new StackPanel { Spacing = DesignTokens.GapRelated };
            void Inspect(IntakeLine line)
            {
                detail.Children.Clear();
                if (line.Row.TitlePrompt is { } prompt)
                {
                    var title = new TextBox { Header = prompt, Text = line.Title };
                    title.TextChanged += (_, _) => { line.Title = title.Text; EnableSave(); };
                    detail.Children.Add(title);
                }
                void Fields(string label, RecordProperty[] fields)
                {
                    if (fields.Length == 0) return;
                    detail.Children.Add(ReviewText(label));
                    foreach (var field in fields) detail.Children.Add(ReviewText($"{field.Label}  {field.Value}"));
                }
                Fields(words.Library, line.Row.Comparison);
                if (line.Row.Existing is { } item)
                    AddLibraryButton(detail, words.OpenReference, () => source == libraryGeneration ? OpenReferenceAsync(client, item) : Task.CompletedTask);
                Fields(review.Incoming, line.Row.Details);
            }
            var inspector = new ScrollViewer();
            if (lines.Length == 1)
            {
                var form = new StackPanel { Spacing = DesignTokens.GapRelated };
                DrawIntakeLine(form, lines[0], EnableSave, null);
                form.Children.Add(detail);
                inspector.Content = form;
            }
            else
            {
                panes.ColumnDefinitions.Add(new() { Width = new(1, GridUnitType.Star) });
                var list = new ItemsRepeater
                {
                    Layout = new StackLayout { Spacing = DesignTokens.GapRelated }, ItemsSource = lines,
                    ItemTemplate = new ReviewRows((panel, line) => DrawIntakeLine(panel, (IntakeLine)line, EnableSave, Inspect)),
                };
                inspector.Content = detail;
                Grid.SetColumn(inspector, 1);
                panes.Children.Add(new ScrollViewer { Content = list });
            }
            panes.Children.Add(inspector);
            content.Children.Add(panes);
            if (lines.Length > 0) Inspect(lines[0]);
            EnableSave();
            dialog.SecondaryButtonText = review.LookUp ?? "";
            ulong[] Picks() => lines.Where(line => line.Picked).Select(line => line.Index).ToArray();
            lookUp = () => new HomeLibraryChangeLookUpIntake(Picks(), review.Revision, lines.Select(l => l.Title).ToArray());
            save = () => NeedsTitle()
                ? new HomeLibraryChangeReviewTitles(Revision: review.Revision, Picks: Picks(),
                    Titles: lines.Where(line => line.Picked).Select(line => line.Title).ToArray())
                : new HomeLibraryChangeSaveIntake(Revision: review.Revision, Picks: Picks());
            var answer = await ShowAsync();
            if (Next(answer) is not { } next) return;
            change = next;
        }
    }
}
