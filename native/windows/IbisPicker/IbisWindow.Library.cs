using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;

namespace IbisPicker;

public sealed partial class IbisWindow
{
    private HomeLibraryOverview? overview;
    private bool readingAgain;
    private string? BibFile => overview?.Bibliography;

    private async void LibraryRefreshClicked(object sender, RoutedEventArgs args) => await RunAsync(ReadLibraryAsync);

    internal void LibrarySourcesChanged()
    {
        // Welcome can change the source while the initial Library read is still in flight.
        if (model is null || ReferenceEquals(Navigation.SelectedItem, LibraryItem))
            _ = QueueFilesAsync(ReadLibraryAsync);
    }

    private async Task ReadLibraryAsync(PickerEngine client)
    {
        await ReadOverviewAsync(client);
        await ReadLibraryBrowseAsync(client);
    }

    private async Task ReadRecentDocumentsAsync()
    {
        if (model is not { } loaded)
            return;
        var documents = await LibraryFilePicker.RecentDocumentsAsync(loaded.DocumentExtensions);
        if (!closing.IsCancellationRequested)
            RecentDocuments.ItemsSource = documents;
    }

    private async void RecentDocumentClicked(object sender, RoutedEventArgs args)
    {
        if (sender is Button { DataContext: RecentDocument recent })
            await OpenPathAsync(recent.Path);
    }

    private void DrawActions(PickerFooter controls, HomeAction[] actions)
    {
        controls.Children.Clear();
        foreach (var action in actions)
        {
            var button = new Button { Content = action.Label };
            BindAction(button, action);
            controls.Children.Add(button);
        }
    }

    // Zotero is still being read: the page shows what was last known and asks again.
    private async Task ReadLibraryAgainAsync(PickerEngine client, ulong wait)
    {
        if (readingAgain)
            return;
        readingAgain = true;
        try
        {
            do await Task.Delay((int)wait, closing.Token);
            while (busy);
            readingAgain = false;
            if (!ReferenceEquals(client, engine))
                return;
            await ReadOverviewAsync(client, again: true);
            if (overview is not { RowsChanged: true })
                return;
            while (busy) await Task.Delay((int)wait, closing.Token);
            await RunAsync(current => ReadLibraryBrowseAsync(current));
        }
        catch (Exception error) when (PickerWindow.IsEngineError(error) || error is PickerRequestException)
        {
            if (!closing.IsCancellationRequested)
                ShowProblem(SettingsDeclaration.Text("requestFailed"));
        }
    }

    private async Task ReadOverviewAsync(PickerEngine client, bool again = false)
    {
        var previous = overview;
        try
        {
            overview = await client.HomeOverviewAsync(new(client.InterfaceLanguage, Again: again), closing.Token);
            closing.Token.ThrowIfCancellationRequested();
        }
        catch
        {
            overview = null;
            librarySourceAvailable = false;
            ClearLibraryReport();
            throw;
        }

        if (previous?.Path != overview.Path || previous?.Name != overview.Name || overview.Problem is not null)
            ClearLibraryReport();

        LibraryName.Text = overview.Name;
        LibraryLocation.Text = overview.Path ?? overview.Kind;
        ToolTipService.SetToolTip(LibraryLocation, LibraryLocation.Text);
        LibraryLocation.Visibility = LibraryLocation.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        LibraryReferences.Text = overview.References ?? "";
        LibraryReferences.Visibility = overview.References is null ? Visibility.Collapsed : Visibility.Visible;
        LibraryChecked.Text = overview.Checked;
        LibraryProblem.Message = overview.Problem ?? "";
        LibraryProblem.IsOpen = overview.Problem is not null;
        DrawActions(LibraryActions, overview.Actions);
        LibrarySource.Visibility = Visibility.Visible;
        librarySourceAvailable = overview.Kind.Length > 0 || overview.Actions.Length > 0 || overview.Problem is not null;
        if (overview.ReadAgainMs is { } wait)
            _ = ReadLibraryAgainAsync(client, wait);
    }

    private async Task CheckLibraryAsync(PickerEngine client)
    {
        if (overview is not { } source)
            return;
        ClearLibraryReport();
        var result = await JobAsync(client, new HomeWorkCheckLibrary(), source.Path);
        await ReadOverviewAsync(client);
        if (result is not HomeResultReport { Report: var report } || overview is not { Problem: null } current ||
            current.Path != source.Path || current.Name != source.Name)
            return;

        LibraryReportMessage.Text = report.Message;
        LibraryReportNote.Text = report.Note ?? "";
        LibraryReportNote.Visibility = report.Note is null ? Visibility.Collapsed : Visibility.Visible;
        foreach (var finding in report.Findings)
        {
            var label = ReviewText(finding.Text);
            LibraryFindings.Children.Add(label);
            if (finding.Action is { } action)
            {
                var button = new Button { Content = action.Label };
                BindAction(button, action);
                LibraryFindings.Children.Add(button);
            }
        }
        LibraryReport.Visibility = Visibility.Visible;
        FrameworkElementAutomationPeer.CreatePeerForElement(LibraryReportMessage)
            ?.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
        if (report.Fixes is { } fixes)
            await PreviewAsync(client, fixes);
    }

    private async Task PreviewLibraryAsync(PickerEngine client, HomeAction action, HomeOffer offer)
    {
        ClearLibraryReport();
        LibraryReportMessage.Text = action.Label;
        LibraryReportNote.Visibility = Visibility.Collapsed;
        LibraryReport.Visibility = Visibility.Visible;
        try { await PreviewAsync(client, offer); }
        catch (PickerRequestException)
        {
            // This tool may no longer be on offer: read them again.
            await ReadOverviewAsync(client);
            throw;
        }
    }
}
