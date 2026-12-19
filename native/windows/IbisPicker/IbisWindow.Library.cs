using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;

namespace IbisPicker;

public sealed partial class IbisWindow
{
    private HomeLibraryOverview? overview;
    private string? BibFile => overview is { Problem: null, Bib: true } ? overview.Path : null;

    private async void LibraryRefreshClicked(object sender, RoutedEventArgs args) => await RunAsync(ReadLibraryAsync);

    private async Task ReadLibraryAsync(PickerEngine client)
    {
        if (model is null)
            return;
        var recent = LibraryFilePicker.RecentDocumentsAsync(model.DocumentExtensions);
        try
        {
            await ReadOverviewAsync(client);
        }
        finally
        {
            var documents = await recent;
            if (!closing.IsCancellationRequested)
                RecentDocuments.ItemsSource = documents;
        }
    }

    private async void RecentDocumentClicked(object sender, RoutedEventArgs args)
    {
        if (sender is Button { DataContext: RecentDocument recent })
            await OpenPathAsync(recent.Path);
    }

    private async Task ReadOverviewAsync(PickerEngine client)
    {
        var previous = overview;
        try
        {
            overview = await client.ReadHomeOverviewAsync(closing.Token);
            closing.Token.ThrowIfCancellationRequested();
        }
        catch
        {
            overview = null;
            LibrarySource.Visibility = Visibility.Collapsed;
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
        LibraryActions.Visibility = overview.Problem is null ? Visibility.Visible : Visibility.Collapsed;
        TidyFile.Visibility = RenameFiles.Visibility = FreePdfs.Visibility =
            BibFile is null ? Visibility.Collapsed : Visibility.Visible;
        LibrarySource.Visibility = Visibility.Visible;
    }

    private async void CheckLibraryClicked(object sender, RoutedEventArgs args)
    {
        if (overview is not { Problem: null } source)
            return;
        await RunAsync(async client =>
        {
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
                LibraryFindings.Children.Add(finding.Kind == HomeFindingKind.FreeCopy &&
                    Uri.TryCreate(finding.Link, UriKind.Absolute, out var link) &&
                    (link.Scheme is "http" or "https") && !string.IsNullOrEmpty(link.Host)
                    ? new HyperlinkButton { Content = label, NavigateUri = link }
                    : label);
            }
            LibraryReport.Visibility = Visibility.Visible;
            FrameworkElementAutomationPeer.CreatePeerForElement(LibraryReportMessage)
                ?.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
            if (report.FixesFile is { } path && report.Fixes is { Length: > 0 } fixes)
                await PreviewAsync(client, apply => new BibRequestFix(path, Apply: apply, Set: fixes));
        });
    }

    private async void TidyFileClicked(object sender, RoutedEventArgs args) =>
        await PreviewLibraryAsync(words => words.TidyFile,
            path => apply => new BibRequestFix(path, Apply: apply, Capitals: true, Journals: true));

    /// <summary>Renames the .bib file's attached files after their references, shown first.</summary>
    private async void RenameFilesClicked(object sender, RoutedEventArgs args) =>
        await PreviewLibraryAsync(words => words.RenameFiles, path => apply => new BibRequestFix(path, Apply: apply, Files: true));

    /// <summary>Saves free PDFs beside the .bib file and attaches them, shown first.</summary>
    private async void FreePdfsClicked(object sender, RoutedEventArgs args) =>
        await PreviewLibraryAsync(words => words.FreePdfs, path => apply => new BibRequestFix(path, Apply: apply, Pdfs: true));

    /// <summary>Shows what a change to the selected .bib file would do, under its button's name.</summary>
    private async Task PreviewLibraryAsync(Func<HomeWords, string> title, Func<string, Func<string?, BibRequest>> request)
    {
        await RunAsync(async client =>
        {
            if (BibFile is not { } path || model is null)
                return;
            ClearLibraryReport();
            LibraryReportMessage.Text = title(model.Words);
            LibraryReportNote.Visibility = Visibility.Collapsed;
            LibraryReport.Visibility = Visibility.Visible;
            await PreviewAsync(client, request(path));
        });
    }
}
