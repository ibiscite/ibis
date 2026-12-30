using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using System.Runtime.InteropServices;
using Windows.ApplicationModel.DataTransfer;

namespace IbisPicker;

public sealed partial class IbisWindow
{
    internal void AddReference() => RunWhenReady(client => AddAsync(client, [], ""));

    private void PasteIntake() => RunWhenReady(async client =>
    {
        try
        {
            var source = libraryGeneration;
            var data = Clipboard.GetContent();
            if (data.Contains(StandardDataFormats.StorageItems))
            {
                var files = await data.GetStorageItemsAsync();
                if (source != libraryGeneration) return;
                await AddAsync(client, files.Select(f => f.Path).Where(p => p.Length > 0).ToArray(), "");
            }
            else if (data.Contains(StandardDataFormats.Text))
            {
                var text = await data.GetTextAsync();
                if (source == libraryGeneration) await AddAsync(client, [], text);
            }
        }
        catch (OperationCanceledException) { }
        catch (COMException) { ShowProblem(SettingsDeclaration.Text("requestFailed")); }
    });

    private async Task AddAsync(PickerEngine client, string[] paths, string text, bool dropped = false)
    {
        var source = libraryGeneration;
        Task<HomeResult?> Read() => JobAsync(client, new HomeWorkLibraryChange(
            dropped ? new HomeLibraryChangeDropFiles(paths) : new HomeLibraryChangeReadIntake(Paths: paths, Text: text)));
        if (paths.Length > 0 || !string.IsNullOrWhiteSpace(text))
        {
            await AnsweredAsync(client, await Read());
            return;
        }
        Navigation.SelectedItem = LibraryItem;
        var content = new StackPanel { Spacing = DesignTokens.GapGroup };
        var dialog = ReferenceDialog(SettingsDeclaration.Text("home-add-reference"), content);
        dialog.Resources["ContentDialogMaxWidth"] = 760d;
        dialog.CloseButtonText = SettingsDeclaration.Text("home-cancel");
        dialog.DefaultButton = ContentDialogButton.Primary;
        if (overview is { } current) content.Children.Add(ReviewText(current.Name));
        var failure = ReviewText("");
        failure.Visibility = Visibility.Collapsed;
        content.Children.Add(failure);
        var input = new TextBox
        {
            PlaceholderText = SettingsDeclaration.Text("home-reference-input"), AcceptsReturn = true,
            TextWrapping = TextWrapping.Wrap, MinHeight = 112, MaxHeight = 240,
        };
        AutomationProperties.SetName(input, SettingsDeclaration.Text("home-reference-input"));
        content.Children.Add(input);
        dialog.PrimaryButtonText = SettingsDeclaration.Text("intake-review");
        dialog.IsPrimaryButtonEnabled = false;
        void Ready() => dialog.IsPrimaryButtonEnabled = paths.Length > 0 || !string.IsNullOrWhiteSpace(input.Text);
        input.TextChanged += (_, _) => Ready();
        if (libraryView is not null)
        {
            var buttons = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapRelated };
            var files = ReviewText("");
            content.Children.Add(buttons);
            content.Children.Add(files);
            Task Choose(bool folder)
            {
                if (PickIntakeFiles(folder) is { Length: > 0 } chosen)
                {
                    paths = chosen;
                    files.Text = string.Join(", ", paths.Select(p => Path.GetFileName(p)));
                    Ready();
                }
                return Task.CompletedTask;
            }
            AddLibraryButton(buttons, SettingsDeclaration.Text("home-local-import"), () => Choose(false));
            AddLibraryButton(buttons, SettingsDeclaration.Text("intake-folder"), () => Choose(true));
        }
        dialog.StartIn(input);
        while (!closing.IsCancellationRequested && source == libraryGeneration)
        {
            libraryDialog = dialog;
            try
            {
                if (await dialog.ShowAsync() != ContentDialogResult.Primary) return;
            }
            finally { libraryDialog = null; }
            if (source != libraryGeneration) return;
            text = input.Text;
            var answer = await Read();
            if (source != libraryGeneration || await AnsweredAsync(client, answer)) return;
            // Nothing was read. What the person typed can be tried again.
            failure.Text = Problem.Title;
            failure.Visibility = Visibility.Visible;
            // The dialog says it, so the window behind it doesn't as well.
            Problem.IsOpen = false;
        }
    }
}
