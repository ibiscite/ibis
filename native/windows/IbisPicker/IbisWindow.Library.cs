using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;

namespace IbisPicker;

public sealed partial class IbisWindow
{
    private HomeLibraryOverview? overview;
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

    private void DrawFindings(StackPanel rows, HomeFinding[] findings)
    {
        rows.Children.Clear();
        foreach (var finding in findings)
        {
            rows.Children.Add(ReviewText(finding.Location is { } place ? $"{finding.Text}\n{place}" : finding.Text));
            var actions = new[] { finding.Action, finding.Leave }.OfType<HomeAction>().ToArray();
            if (actions.Length == 0) continue;
            var controls = new PickerFooter();
            DrawActions(controls, actions);
            rows.Children.Add(controls);
        }
    }

    private async Task ReadOverviewAsync(PickerEngine client)
    {
        var previous = overview;
        try
        {
            overview = await client.HomeOverviewAsync(new(client.InterfaceLanguage), closing.Token);
            closing.Token.ThrowIfCancellationRequested();
        }
        catch
        {
            overview = null;
            librarySourceAvailable = false;
            LibraryAttention.Visibility = Visibility.Collapsed;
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
        DrawFindings(LibraryAttentionLines, overview.Attention);
        LibraryAttention.Visibility = overview.Attention.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        LibrarySource.Visibility = Visibility.Visible;
        librarySourceAvailable = overview.Kind.Length > 0 || overview.Actions.Length > 0 || overview.Problem is not null;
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
        DrawFindings(LibraryFindings, report.Findings);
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
