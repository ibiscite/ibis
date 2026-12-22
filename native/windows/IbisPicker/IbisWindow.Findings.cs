using System.ComponentModel;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;

namespace IbisPicker;

public sealed partial class IbisWindow
{
    private static void Describe(ButtonBase button, HomeAction action)
    {
        AutomationProperties.SetAutomationId(button, action.LabelId);
        AutomationProperties.SetName(button, action.AccessibleName);
        AutomationProperties.SetHelpText(button, action.Help);
        ToolTipService.SetToolTip(button, action.Help);
    }

    private void BindAction(ButtonBase button, HomeAction action)
    {
        Describe(button, action);
        button.Click += async (_, _) => await InvokeAsync(action);
    }

    private async void ReviewAdditionsClicked(object sender, RoutedEventArgs args)
    {
        if (ReviewAdditions.Tag is HomeAction action)
            await InvokeAsync(action);
    }

    private async void FixFindingClicked(object sender, RoutedEventArgs args)
    {
        if (sender is Button { DataContext: FindingRow { Finding.Action: { } action } row })
            await InvokeAsync(action, row);
    }

    private Task InvokeAsync(HomeAction action, FindingRow? row = null) => RunAsync(async client =>
    {
        switch (action.Target)
        {
            case HomeTargetCopyCitation copy:
                await CopyCitationAsync(client, copy.Item, null, LibraryStatus);
                break;
            case HomeTargetOpenReference reference:
                if (await JobAsync(client, new HomeWorkOpenReference(reference.Item)) is HomeResultOpen opened)
                    await OpenLinkAsync(opened.Uri);
                break;
            case HomeTargetCheckDocument check:
                DrawReport(await JobAsync(client, new HomeWorkCheckDocument(check.Path)));
                break;
            case HomeTargetOpenDocument open:
                await OpenDocumentAsync(open.Path);
                break;
            case HomeTargetReveal reveal:
                Reveal(reveal.Path);
                break;
            case HomeTargetOpenLink link:
                await OpenLinkAsync(link.Url);
                break;
            case HomeTargetZoteroCollection collection:
                DrawReport(await JobAsync(client, new HomeWorkZoteroCollection(
                    Library: collection.Library, Path: collection.Path, Revision: action.Revision, Confirm: collection.Confirm)));
                break;
            case HomeTargetArchive archive:
                if (await JobAsync(client, new HomeWorkArchiveLink(action.Revision, archive.Url)) is HomeResultOpen snapshot)
                    await OpenLinkAsync(snapshot.Uri);
                break;
            case HomeTargetAdd add:
                var entries = add.Entries.Select(entry => new CitedAs(new ItemSelectorId(entry.Item), entry.Key)).ToArray();
                await PreviewAsync(client, apply => new BibRequestAdd(entries, add.File, apply, action.Revision), add.Path, row);
                break;
            case HomeTargetRename rename:
                DrawReport(await JobAsync(client,
                    new HomeWorkRenameKey(rename.From, rename.Line, rename.Path, action.Revision, rename.To)));
                break;
            case HomeTargetCheckLibrary:
                await CheckLibraryAsync(client);
                break;
            case HomeTargetTidyFile tidy:
                await PreviewLibraryAsync(client, action, new BibRequestFix(tidy.Path, Capitals: true, Journals: true));
                break;
            case HomeTargetRenameFiles files:
                await PreviewLibraryAsync(client, action, new BibRequestFix(files.Path, Files: true));
                break;
            case HomeTargetFreePdfs pdfs:
                await PreviewLibraryAsync(client, action, new BibRequestFix(pdfs.Path, Pdfs: true));
                break;
        }
    });

    private void ShowEvidence(HomeReport report, int? index)
    {
        ClearPreview();
        ReviewControls.Children.Clear();
        var plan = report.Tools?.Review;
        var step = index is int i ? plan?.Evidence[i] : null;
        var primary = step?.Primary ?? plan?.Primary;
        Findings.ItemsSource = index is int selected
            ? new[] { new FindingRow(report.Findings[selected], primary?.Kind == ReviewKind.Finding) }
            : report.Findings.Select(finding => new FindingRow(finding)).ToArray();
        if (primary is null) return;
        foreach (var link in new[] { step?.Previous, step?.Next })
        {
            if (link is null) continue;
            var move = new Button { Content = link.Label };
            move.Click += (_, _) => ShowEvidence(report, (int)link.Index);
            ReviewControls.Children.Add(move);
        }
        if (primary.Kind == ReviewKind.Finding) return;
        var button = new Button { Content = primary.Label, Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
        button.Click += async (_, _) =>
        {
            switch (primary.Kind)
            {
                case ReviewKind.ReviewNext: ShowEvidence(report, 0); break;
                case ReviewKind.Recheck: await RunAsync(client => RecheckAsync(client, report.Tools!.Path)); break;
                case ReviewKind.Bibliography:
                    if (documentList is { } list) CopyText(list.Text, list.Html, list.Rtf);
                    break;
            }
        };
        ReviewControls.Children.Add(button);
    }

    private void Reveal(string path)
    {
        if (!PickerWindow.Reveal(new Uri(path).AbsoluteUri))
            ShowProblem(SettingsDeclaration.Text("requestFailed"));
    }

    private async Task OpenLinkAsync(string url)
    {
        if (!await PickerWindow.LaunchAsync(url))
            ShowProblem(SettingsDeclaration.Text("requestFailed"));
    }
}

public sealed class FindingRow(HomeFinding finding, bool primary = false) : INotifyPropertyChanged
{
    public Style FixStyle => (Style)Application.Current.Resources[primary ? "AccentButtonStyle" : "DefaultButtonStyle"];
    public HomeFinding Finding { get; } = finding;
    public StackPanel? Preview { get; private set; }
    public event PropertyChangedEventHandler? PropertyChanged;

    internal void ShowPreview(StackPanel? preview)
    {
        Preview = preview;
        PropertyChanged?.Invoke(this, new(nameof(Preview)));
        PropertyChanged?.Invoke(this, new(nameof(FixVisibility)));
    }

    public string? FixLabel => Finding.Action?.Label;
    public string ActionId => Finding.Action?.LabelId ?? "";
    public string ActionName => Finding.Action?.AccessibleName ?? "";
    public string ActionHelp => Finding.Action?.Help ?? "";
    public Visibility FixVisibility => Finding.Action is null || Preview is not null ? Visibility.Collapsed : Visibility.Visible;
    public string? RenamePreview => Finding.Action?.Target is HomeTargetRename rename ? $"\u2212 {rename.Before}\n+ {rename.After}" : null;
    public Visibility PreviewVisibility => RenamePreview is null ? Visibility.Collapsed : Visibility.Visible;
}
