using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.System;

namespace IbisPicker;

public sealed partial class PickerWindow
{
    private PickerLibraryChooser? libraryChooser;
    private bool choosingLibrary;
    private bool formatAvailable;
    private string? actionLabel;

    private static string ChooseLibraryLabel => SettingsDeclaration.Text("chooseLibrary");

    private bool IsCurrentInput(long input) =>
        !closing.IsCancellationRequested && input == inputRevision && Search.Text == inputQuery;

    private void SourceMarkClicked(object sender, RoutedEventArgs args)
    {
        if (sender is not Button { DataContext: PickerRow row } || shownQueryRevision != queryRevision)
            return;

        long input = ++inputRevision;
        InvalidatePreview();
        Enqueue(async engine =>
        {
            if (!IsCurrentInput(input))
                return;
            var state = await engine.ActAsync(new PickerIntentHighlight(row.Id), closing.Token);
            if (!IsCurrentInput(input))
                return;

            int index = Array.FindIndex(state.Citation, entry => entry.Row.Id == row.Id);
            if (index < 0 || !AppWindow.IsVisible)
            {
                Show(state, currentInput: true);
                return;
            }

            state = await engine.ActAsync(new PickerIntentChooseSource((ulong)index), closing.Token);
            if (!closing.IsCancellationRequested && (!IsCurrentInput(input) || !AppWindow.IsVisible))
                state = await engine.ActAsync(new PickerIntentCancelSource(), closing.Token);
            if (!IsCurrentInput(input))
                return;

            Show(state, currentInput: true);
            if (PickerLibraryChooser.Choices(state.Preview).FirstOrDefault(choice => choice.Item == (ulong)index) is { } choice)
                ShowLibraryChooser(choice, finishDelivery: false);
        });
    }

    private void ShowLibraryChooser(LibraryChoice choice, bool finishDelivery)
    {
        libraryChooser = new PickerLibraryChooser(choice, finishDelivery);
        choosingLibrary = false;
        Results.Visibility = Visibility.Collapsed;
        Search.IsReadOnly = true;
        Search.IsTabStop = false;
        OpenSettingsButton.IsEnabled = false;
        FormatChooser.IsEnabled = false;
        AutomationProperties.SetName(LibraryChoices, ChooseLibraryLabel);
        LibraryChoices.ItemsSource = choice.Candidates;
        LibraryChoices.SelectedIndex = -1;
        LibraryChoices.Visibility = Visibility.Visible;
        LibraryChoices.Focus(FocusState.Programmatic);
        ShowLibrarySelection();
    }

    private void CloseLibraryChooser(bool focus)
    {
        if (libraryChooser is null)
            return;

        libraryChooser = null;
        choosingLibrary = false;
        LibraryChoices.Visibility = Visibility.Collapsed;
        LibraryChoices.ItemsSource = null;
        Results.Visibility = Visibility.Visible;
        Search.IsReadOnly = false;
        Search.IsTabStop = true;
        OpenSettingsButton.IsEnabled = true;
        FormatChooser.IsEnabled = formatAvailable;
        Preview.Text = preview?.Text ?? "";
        if (focus)
            Search.Focus(FocusState.Programmatic);
        UpdateCopyButton();
    }

    private void CancelLibraryChooser(bool focus)
    {
        if (libraryChooser is not { } chooser)
            return;
        CloseLibraryChooser(focus);
        SubmitAct(chooser.Cancel());
    }

    private bool HandleLibraryChooserKey(KeyRoutedEventArgs args)
    {
        if (libraryChooser is not { } chooser || args.Key is not
            (VirtualKey.Escape or VirtualKey.Enter or VirtualKey.Up or VirtualKey.Down))
            return false;

        args.Handled = true;
        if (args.Key == VirtualKey.Escape)
            CancelLibraryChooser(focus: true);
        else if (args.Key == VirtualKey.Enter)
            SelectLibrary();
        else if (!choosingLibrary)
        {
            int index = chooser.Move(LibraryChoices.SelectedIndex, args.Key == VirtualKey.Up ? -1 : 1);
            if (index >= 0)
            {
                LibraryChoices.SelectedIndex = index;
                LibraryChoices.ScrollIntoView(chooser.Choice.Candidates[index]);
            }
        }
        return true;
    }

    private void LibrarySelectionChanged(object sender, SelectionChangedEventArgs args) => ShowLibrarySelection();

    private void LibraryChoiceContainerChanged(ListViewBase sender, ContainerContentChangingEventArgs args)
    {
        if (args.Item is CandidateOutput output)
            args.ItemContainer.IsEnabled = PickerLibraryChooser.CanSelect(output);
    }

    private void ShowLibrarySelection()
    {
        if (libraryChooser is null)
            return;

        Preview.Text = (LibraryChoices.SelectedItem as CandidateOutput)?.Text ?? "";
        UpdateCopyButton();
    }

    private void UpdateCopyButton()
    {
        if (libraryChooser is { } chooser)
        {
            CopyCitation.Content = SettingsDeclaration.Text(chooser.FinishDelivery ? "copyCitation" : "useLibrary");
            CopyCitation.IsEnabled = !choosingLibrary && chooser.Selection(LibraryChoices.SelectedIndex) is not null;
        }
        else
        {
            CopyCitation.Content = actionLabel ?? CopyCitation.Content;
            CopyCitation.IsEnabled = preview is not null;
        }
    }

    private void SelectLibrary()
    {
        if (choosingLibrary || libraryChooser is not { } chooser ||
            chooser.Selection(LibraryChoices.SelectedIndex) is not { } intent)
            return;

        choosingLibrary = true;
        long input = ++inputRevision;
        InvalidatePreview();
        Enqueue(async engine =>
        {
            try
            {
                var state = await engine.ActAsync(intent, closing.Token);
                if (!IsCurrentInput(input))
                    return;

                var choices = PickerLibraryChooser.Choices(state.Preview);
                // A changed bibliography returns the same row with fresh choices.
                var next = choices.FirstOrDefault(choice => choice.RowId == chooser.Choice.RowId)
                    ?? (chooser.FinishDelivery ? choices.FirstOrDefault() : null);
                if (next is not null)
                {
                    Show(state, currentInput: true);
                    ShowLibraryChooser(next, chooser.FinishDelivery);
                    return;
                }

                CloseLibraryChooser(focus: true);
                Show(state, currentInput: true);
                if (chooser.FinishDelivery)
                    await Copy(engine, input);
            }
            finally
            {
                if (IsCurrentInput(input))
                {
                    choosingLibrary = false;
                    UpdateCopyButton();
                }
            }
        });
    }
}
