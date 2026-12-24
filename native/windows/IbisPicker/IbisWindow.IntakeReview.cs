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

    private static Func<IntakeChoice?> IntakeMenu(StackPanel panel, string name, IntakeOption[] options)
    {
        if (options.Length == 0)
            return () => null;
        var menu = new ComboBox
        {
            ItemsSource = options, DisplayMemberPath = nameof(IntakeOption.Label),
            SelectedIndex = 0, HorizontalAlignment = HorizontalAlignment.Stretch,
        };
        AutomationProperties.SetName(menu, name);
        panel.Children.Add(menu);
        return () => (menu.SelectedItem as IntakeOption)?.Choice;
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
            var picks = new List<(CheckBox Check, Func<IntakePick> Read)>();
            dialog.PrimaryButtonText = review.Save;
            void EnableSave() => dialog.IsPrimaryButtonEnabled = picks.Any(p => p.Check.IsChecked == true);
            foreach (var (row, index) in review.Rows.Select((row, i) => (row, i)))
            {
                var panel = new StackPanel { Spacing = DesignTokens.GapRelated };
                content.Children.Add(panel);
                bool readable = row.State != IntakeState.Unreadable;
                var check = new CheckBox
                {
                    Content = ReviewText(row.Title), IsChecked = row.State == IntakeState.Selected, IsEnabled = readable,
                };
                AutomationProperties.SetName(check, row.Title);
                panel.Children.Add(check);
                panel.Children.Add(ReviewText(row.Reason));
                if (!readable) continue;
                var choice = IntakeMenu(panel, row.Reason, row.Choices);
                var details = new StackPanel { Spacing = DesignTokens.GapTight };
                foreach (var detail in row.Details)
                    details.Children.Add(ReviewText($"{detail.Label}  {detail.Value}"));
                panel.Children.Add(new Expander { Header = words.ReviewIntake, Content = details });
                picks.Add((check, () => new IntakePick(Index: (ulong)index, Choice: choice())));
                check.Checked += (_, _) => EnableSave();
                check.Unchecked += (_, _) => EnableSave();
            }
            EnableSave();
            dialog.SecondaryButtonText = review.LookUp ?? "";
            IntakePick[] Picks() => picks.Where(p => p.Check.IsChecked == true).Select(p => p.Read()).ToArray();
            lookUp = () => new HomeLibraryChangeLookUpIntake(Revision: review.Revision, Picks: Picks());
            save = () => new HomeLibraryChangeSaveIntake(Revision: review.Revision, Picks: Picks());
            if (Next(await dialog.ShowAsync()) is not { } next) return;
            change = next;
        }
    }
}
