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
        LibraryActions.Children.Clear();
        foreach (var action in overview.Actions)
        {
            var button = new Button { Content = action.Label };
            BindAction(button, action);
            LibraryActions.Children.Add(button);
        }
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
