using Microsoft.UI.Xaml;
using Windows.ApplicationModel.DataTransfer;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;

namespace IbisPicker;

public sealed partial class IbisWindow
{
    private HomeLibraryOverview? overview;
    private string? BibFile => overview?.Actions.Select(action => action.Target).OfType<HomeTargetTidyFile>().FirstOrDefault()?.Path;

    private async void LibraryRefreshClicked(object sender, RoutedEventArgs args) => await RunAsync(ReadLibraryAsync);

    private async Task ReadLibraryAsync(PickerEngine client)
    {
        if (model is null)
            return;
        var recent = LibraryFilePicker.RecentDocumentsAsync(model.DocumentExtensions);
        try
        {
            await BrowseAsync(client);
            await ReadOverviewAsync(client);
        }
        finally
        {
            var documents = await recent;
            if (!closing.IsCancellationRequested)
                RecentDocuments.ItemsSource = documents;
        }
    }

    private ulong libraryRevision;
    private readonly List<Func<string>> libraryInputs = [];
    private readonly List<CheckBox> libraryRows = [];

    private async Task BrowseAsync(PickerEngine client, LibraryCommand? command = null)
    {
        var request = new HomeLibraryRequest(SettingsDeclaration.Language, libraryRevision,
            libraryRows.Where(row => row.IsChecked == true).Select(row => (string)row.Tag).ToArray(),
            command is null ? [] : libraryInputs.Select(read => read()).ToArray(), command);
        var page = await client.CallAsync(EngineMethods.HomeLibrary, request, closing.Token);
        closing.Token.ThrowIfCancellationRequested();
        libraryRevision = page.Revision;
        LocalLibrary.Children.Clear();
        libraryInputs.Clear();
        libraryRows.Clear();
        LocalLibrary.Children.Add(new TextBlock { Text = page.Heading, Style = LibraryName.Style });
        if (page.Message is { } message)
        {
            var status = ReviewText(message);
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetLiveSetting(status, AutomationLiveSetting.Polite);
            LocalLibrary.Children.Add(status);
        }
        var fields = new PickerFooter();
        foreach (var field in page.Fields)
        {
            if (field.Choices.Length == 0)
            {
                var entry = new TextBox { Header = field.Label, Text = field.Value };
                fields.Children.Add(entry);
                libraryInputs.Add(() => entry.Text);
            }
            else
            {
                var menu = new ComboBox { Header = field.Label, ItemsSource = field.Choices, SelectedItem = field.Value };
                fields.Children.Add(menu);
                libraryInputs.Add(() => menu.SelectedItem as string ?? field.Value);
            }
        }
        LocalLibrary.Children.Add(fields);
        var actions = new PickerFooter();
        foreach (var action in page.Buttons)
        {
            var button = new Button { Content = action.Label };
            button.Click += async (_, _) => await RunAsync(engine => BrowseAsync(engine, action.Command));
            actions.Children.Add(button);
        }
        LocalLibrary.Children.Add(actions);
        foreach (var row in page.Rows)
        {
            var label = row.Detail.Length == 0 ? row.Title : row.Title + Environment.NewLine + row.Detail;
            var check = new CheckBox { Content = ReviewText(label), Tag = row.Id, IsChecked = row.Selected };
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(check, label);
            libraryRows.Add(check);
            LocalLibrary.Children.Add(check);
        }
        LibraryScroll.ChangeView(null, 0, null, true);
        if (page.Copy is { } text)
        {
            var data = new DataPackage();
            data.SetText(text);
            Clipboard.SetContent(data);
            Clipboard.Flush();
        }
    }

    private async void RecentDocumentClicked(object sender, RoutedEventArgs args)
    {
        if (sender is Button { DataContext: RecentDocument recent })
            await OpenPathAsync(recent.Path);
    }

    private async void LibrarySearchSubmitted(AutoSuggestBox sender, AutoSuggestBoxQuerySubmittedEventArgs args) =>
        await BrowseAsync(new HomeLibraryQuery(Offset: 0, Text: args.QueryText, Year: overview?.Page?.Query.Year));

    private async void LibraryYearChanged(object sender, SelectionChangedEventArgs args)
    {
        if (!busy && LibraryYear.SelectedIndex >= 0)
            await BrowseAsync(new HomeLibraryQuery(Offset: 0, Text: LibrarySearch.Text,
                Year: LibraryYear.SelectedIndex == 0 ? null : LibraryYear.SelectedItem as string));
    }

    private async void LibraryPageClicked(object sender, RoutedEventArgs args)
    {
        if (overview?.Page is { } page && (ReferenceEquals(sender, LibraryNext) ? page.Next : page.Previous) is { } offset)
            await BrowseAsync(page.Query with { Offset = offset, Selected = null });
    }

    private async void LibraryRowSelected(object sender, SelectionChangedEventArgs args)
    {
        if (!busy && overview?.Page is { } page && LibraryRows.SelectedItem is HomeLibraryRow row)
            await BrowseAsync(page.Query with { Selected = row.Item });
    }

    private Task BrowseAsync(HomeLibraryQuery query) => RunAsync(client => ReadOverviewAsync(client, query));

    private void DrawLibraryPage(HomeBrowsePage page, HomeWords words)
    {
        LibrarySearch.Text = page.Query.Text;
        LibraryYear.ItemsSource = new[] { words.AllReferences }.Concat(page.Years).ToArray();
        LibraryYear.SelectedItem = page.Query.Year ?? words.AllReferences;
        LibraryMatches.Text = page.Matches;
        LibraryRows.ItemsSource = page.Rows;
        LibraryRows.SelectedItem = page.Rows.FirstOrDefault(row => row.Item == page.Query.Selected);
        if (LibraryRows.SelectedItem is { } selected)
            LibraryRows.ScrollIntoView(selected);
        LibraryPeek.Visibility = page.Peek is null ? Visibility.Collapsed : Visibility.Visible;
        PeekText.Text = page.Peek ?? "";
        DrawActions(ReferenceActions, page.Actions);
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

    private async Task ReadOverviewAsync(PickerEngine client, HomeLibraryQuery? browse = null)
    {
        var previous = overview;
        try
        {
            overview = await client.ReadHomeOverviewAsync(closing.Token, browse ?? previous?.Page?.Query);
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
        DrawActions(LibraryActions, overview.Actions);
        if (overview.Page is { } page && model is not null)
            DrawLibraryPage(page, model.Words);
        LibrarySource.Visibility = Visibility.Visible;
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
        if (report.FixesFile is { } path && report.Fixes is { Length: > 0 } fixes)
            await PreviewAsync(client, apply => new BibRequestFix(path, Apply: apply, Set: fixes));
    }

    private Task PreviewLibraryAsync(PickerEngine client, HomeAction action, BibRequestFix request)
    {
        ClearLibraryReport();
        LibraryReportMessage.Text = action.Label;
        LibraryReportNote.Visibility = Visibility.Collapsed;
        LibraryReport.Visibility = Visibility.Visible;
        return PreviewAsync(client, apply => request with { Apply = apply });
    }
}
