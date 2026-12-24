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
        internal bool Open { get; set; }
        internal int Option { get; set; }
        internal IntakePick Pick => new(Index: (ulong)index, Choice: Row.Choices.ElementAtOrDefault(Option)?.Choice);
    }

    /// <summary>Draws only the rows near the ones on screen: a whole library can be in one review.</summary>
    private sealed partial class IntakeRows(Action<StackPanel, IntakeLine> draw) : IElementFactory
    {
        private readonly Stack<StackPanel> spare = new();

        public UIElement GetElement(ElementFactoryGetArgs args)
        {
            var panel = spare.TryPop(out var used) ? used : new StackPanel { Spacing = DesignTokens.GapRelated };
            draw(panel, (IntakeLine)args.Data);
            return panel;
        }

        public void RecycleElement(ElementFactoryRecycleArgs args)
        {
            var panel = (StackPanel)args.Element;
            panel.Children.Clear();
            spare.Push(panel);
        }
    }

    private static void DrawIntakeLine(StackPanel panel, IntakeLine line, string more, Action picked)
    {
        var row = line.Row;
        bool readable = row.State != IntakeState.Unreadable;
        var check = new CheckBox { Content = ReviewText(row.Title), IsChecked = line.Picked, IsEnabled = readable };
        AutomationProperties.SetName(check, row.Title);
        check.Click += (_, _) =>
        {
            line.Picked = check.IsChecked == true;
            picked();
        };
        panel.Children.Add(check);
        panel.Children.Add(ReviewText(row.Reason));
        if (!readable) return;
        if (row.Choices.Length > 0)
        {
            var menu = new ComboBox
            {
                ItemsSource = row.Choices, DisplayMemberPath = nameof(IntakeOption.Label),
                SelectedIndex = line.Option, HorizontalAlignment = HorizontalAlignment.Stretch,
            };
            AutomationProperties.SetName(menu, row.Reason);
            menu.SelectionChanged += (_, _) => line.Option = Math.Max(menu.SelectedIndex, 0);
            panel.Children.Add(menu);
        }
        var details = new StackPanel { Spacing = DesignTokens.GapTight };
        foreach (var detail in row.Details)
            details.Children.Add(ReviewText($"{detail.Label}  {detail.Value}"));
        var expander = new Expander { Header = more, Content = details, IsExpanded = line.Open };
        expander.Expanding += (_, _) => line.Open = true;
        expander.Collapsed += (_, _) => line.Open = false;
        panel.Children.Add(expander);
    }

    private Task PdfActionAsync(LibraryPdfAction action) => RunAsync(async client =>
    {
        switch (action.Operation)
        {
            case LibraryPdfOperation.Prefer:
                await ApplyLibraryChangeAsync(client, new HomeLibraryChangePreferPdf(action.Target));
                break;
            case LibraryPdfOperation.Unlink:
                await ApplyLibraryChangeAsync(client, new HomeLibraryChangeUnlinkPdf(action.Target));
                break;
            case LibraryPdfOperation.Choose:
                try
                {
                    if (LibraryFilePicker.Pick(this, ["pdf"], null, button: action.Label) is { } file)
                        await IntakeReviewAsync(client, [file], "", action.Target);
                }
                catch (COMException) { ShowProblem(SettingsDeclaration.Text("requestFailed")); }
                break;
        }
    });

    private async Task IntakeReviewAsync(PickerEngine client, string[] paths, string text, HomeLibraryItem? target = null)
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
            dialog.Opened += FocusInput;
            void FocusInput(ContentDialog sender, ContentDialogOpenedEventArgs args) => input.Focus(FocusState.Programmatic);
            if (await dialog.ShowAsync() != ContentDialogResult.Primary) return;
            dialog.Opened -= FocusInput;
            text = input.Text;
            save = () => new HomeLibraryChangeReadIntake(Paths: paths, Text: input.Text, Target: target);
        }
        HomeLibraryChange change = new HomeLibraryChangeReadIntake(Paths: paths, Text: text, Target: target);
        HomeLibraryChange? Next(ContentDialogResult button) => button switch
        {
            ContentDialogResult.Primary => save?.Invoke(),
            ContentDialogResult.Secondary => lookUp?.Invoke(),
            _ => null,
        };
        while (!closing.IsCancellationRequested)
        {
            var result = await JobAsync(client, new HomeWorkLibraryChange(change));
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
            dialog.PrimaryButtonText = review.Save;
            void EnableSave() => dialog.IsPrimaryButtonEnabled = lines.Any(line => line.Picked);
            content.Children.Add(new ItemsRepeater
            {
                Layout = new StackLayout { Spacing = DesignTokens.GapGroup }, ItemsSource = lines,
                ItemTemplate = new IntakeRows((panel, line) => DrawIntakeLine(panel, line, words.ReviewIntake, EnableSave)),
            });
            EnableSave();
            dialog.SecondaryButtonText = review.LookUp ?? "";
            IntakePick[] Picks() => lines.Where(line => line.Picked).Select(line => line.Pick).ToArray();
            lookUp = () => new HomeLibraryChangeLookUpIntake(Revision: review.Revision, Picks: Picks());
            save = () => new HomeLibraryChangeSaveIntake(Revision: review.Revision, Picks: Picks());
            if (Next(await dialog.ShowAsync()) is not { } next) return;
            change = next;
        }
    }
}
