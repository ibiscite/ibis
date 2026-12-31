using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;

namespace IbisPicker;

public sealed partial class IbisWindow
{
    private HomeLibraryOverview? overview;
    private bool readingAgain;
    private string libraryReportTitle = "";

    private int libraryGeneration;
    private ContentDialog? libraryDialog;

    internal void LibrarySourcesChanged()
    {
        libraryGeneration++;
        bool ended = libraryDialog is not null || libraryShareDialog is not null;
        libraryDialog?.Hide();
        libraryShareDialog?.Hide();
        overview = null;
        libraryBasis = null;
        libraryView = null;
        // A new query also retires delayed inspector, selection and Share requests.
        var list = libraryQuery.List is HomeLibraryListIdCitedIn or HomeLibraryListIdCollection ? null : libraryQuery.List;
        libraryQuery = new(0, "", list, Sort: libraryQuery.Sort);
        pendingSearch = null;
        pendingQuery = null;
        LibrarySearch.Text = fieldSearch = "";
        libraryEntries = [];
        LibraryRows.ItemsSource = libraryEntries;
        libraryDetails.Children.Clear();
        libraryPane = LibraryPaneKind.None;
        ClearLibraryReport();
        LayoutLibraryBrowser();
        LibrarySummary.Text = "";
        LibraryFilter.Flyout = LibraryAdd.Flyout = null;
        LibraryDetails.IsChecked = false;
        LibraryStatus.IsOpen = false;
        LibraryStatus.ActionButton = null;
        LibraryShare.IsEnabled = LibraryCite.IsEnabled = LibraryDetails.IsEnabled = false;
        LibraryCommands.IsOpen = false;
        LibraryCommands.SecondaryCommands.Clear();
        if (ended) ShowProblem(SettingsDeclaration.Text("home-library-switched"));
        // Welcome can change the source while the initial Library read is still in flight.
        if (model is null || ReferenceEquals(Navigation.SelectedItem, LibraryItem))
            _ = QueueFilesAsync(ReadLibraryAsync);
    }

    private async Task ReadLibraryAsync(PickerEngine client)
    {
        var source = libraryGeneration;
        await ReadOverviewAsync(client);
        if (source == libraryGeneration) await ReadLibraryBrowseAsync(client);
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
            await RunAsync(current => ReadLibraryBrowseAsync(current), reading: true);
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
        var sourceGeneration = libraryGeneration;
        librarySaved = false;
        try
        {
            var loaded = await client.HomeOverviewAsync(new(client.InterfaceLanguage, Again: again), closing.Token);
            closing.Token.ThrowIfCancellationRequested();
            if (sourceGeneration != libraryGeneration) return;
            // Settings can name another library before its change notification arrives.
            if (libraryBasis is { } old && old.Library != loaded.Basis.Library)
            {
                LibrarySourcesChanged();
                return;
            }
            overview = loaded;
            libraryBasis = loaded.Basis;
        }
        catch
        {
            if (sourceGeneration != libraryGeneration) return;
            overview = null;
            ClearLibraryReport();
            throw;
        }

        if (previous?.Path != overview.Path || previous?.Name != overview.Name || overview.Problem is not null)
            ClearLibraryReport();

        LibraryTitle.Text = overview.Kind.Length == 0 ? SettingsDeclaration.Text("home-library") : overview.Name;
        // What was said about another library's references no longer applies.
        if (previous is not null && (previous.Path != overview.Path || previous.Name != overview.Name)) Problem.IsOpen = false;
        if (overview.Problem is { } problem) ShowProblem(problem);
        else if (previous?.Problem == Problem.Title) Problem.IsOpen = false;
        DrawSelection();
        if (overview.ReadAgainMs is { } wait)
            _ = ReadLibraryAgainAsync(client, wait);
    }

    /// <summary>The check belongs to the library as it is now, so it is offered by a fresh overview.</summary>
    internal void CheckFromPicker() => RunWhenReady(async client =>
    {
        await ReadOverviewAsync(client);
        var check = overview?.Actions.FirstOrDefault(action => action.Target is HomeTargetLibraryReport);
        if (check?.Target is HomeTargetLibraryReport library) await CheckLibraryAsync(client, check.Label, library.Offer);
    });

    private async Task CheckLibraryAsync(PickerEngine client, string title, HomeOffer offer)
    {
        if (overview is not { } source)
            return;
        ClearLibraryReport();
        var generation = libraryGeneration;
        var result = await JobAsync(client, new HomeWorkOffered(offer), basis: source.Basis, fromLibrary: true);
        if (generation != libraryGeneration) return;
        await ReadOverviewAsync(client);
        if (generation != libraryGeneration) return;
        if (result is not HomeResultReport { Report: var report } || overview is not { Problem: null } current ||
            current.Path != source.Path || current.Name != source.Name)
            return;

        LibraryReportMessage.Text = report.Message;
        LibraryReportNote.Text = report.Note ?? "";
        LibraryReportNote.Visibility = report.Note is null ? Visibility.Collapsed : Visibility.Visible;
        foreach (var finding in report.Findings)
        {
            var found = new StackPanel { Spacing = DesignTokens.GapTight };
            found.Children.Add(ReviewText(finding.Text));
            if (finding.Action is { } action)
            {
                var button = new Button { Content = action.Label };
                BindAction(button, action);
                found.Children.Add(button);
            }
            LibraryFindings.Children.Add(found);
        }
        ShowReport(title);
        FrameworkElementAutomationPeer.CreatePeerForElement(LibraryReportMessage)
            ?.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
        if (report.Fixes is { } fixes)
            await PreviewAsync(client, fixes);
    }

    private void ShowReport(string title)
    {
        libraryReported = true;
        libraryReportTitle = title;
        ShowLibraryPane(LibraryPaneKind.Check);
    }

    private async Task PreviewLibraryAsync(PickerEngine client, HomeAction action, HomeOffer offer)
    {
        ClearLibraryReport();
        LibraryReportMessage.Text = "";
        LibraryReportNote.Visibility = Visibility.Collapsed;
        ShowReport(action.Label.TrimEnd('…'));
        try { await PreviewAsync(client, offer); }
        catch (PickerRequestException)
        {
            // This tool may no longer be on offer: read them again.
            await ReadOverviewAsync(client);
            throw;
        }
    }
}
