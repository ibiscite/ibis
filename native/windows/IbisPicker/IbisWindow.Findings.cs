using System.ComponentModel;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;

namespace IbisPicker;

public sealed partial class IbisWindow
{
    private static void Describe(ButtonBase button, HomeAction action)
    {
        AutomationProperties.SetAutomationId(button, action.LabelId);
        AutomationProperties.SetName(button, action.Label);
        AutomationProperties.SetHelpText(button, action.Help);
        ToolTipService.SetToolTip(button, action.Help);
    }

    private void BindAction(ButtonBase button, HomeAction action)
    {
        Describe(button, action);
        if (action.Target is HomeTargetSaveRevision save)
        {
            var source = libraryGeneration;
            button.Click += async (_, _) => await WhenFreeAsync(() =>
                SaveAsync(save.File, action.Label, (path, _) => new HomeWorkSaveRevision(path, save.Offer), source));
            return;
        }
        button.Click += async (_, _) => await WhenFreeAsync(() => InvokeAsync(action));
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

    private Task InvokeAsync(HomeAction action, FindingRow? row = null) => RunAsync(client => ActAsync(client, action, row));

    private async Task ActAsync(PickerEngine client, HomeAction action, FindingRow? row = null)
    {
        switch (action.Target)
        {
            case HomeTargetOpenReference open:
                await OpenReferenceAsync(client, open.Item);
                break;
            case HomeTargetCheckDocument check:
                DrawReport(await JobAsync(client, new HomeWorkCheckDocument(check.Path)));
                break;
            case HomeTargetCompareReply compare:
                if (PickLocalFile(compare.Extensions, action.Label) is { } reply && this.document?.Path == compare.Path)
                    DrawReport(await JobAsync(client, new HomeWorkCompareReply(compare.Path, reply)));
                break;
            case HomeTargetCopyReply copy:
                if (CopyText(copy.Text, null, null)) ShowLibraryStatus(copy.Message);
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
            case HomeTargetRun run:
                if (run.ClearsReport) ClearFindings();
                var result = await JobAsync(client, new HomeWorkOffered(run.Offer));
                if (result is HomeResultOpen page) await OpenLinkAsync(page.Uri);
                else DrawReport(result);
                break;
            case HomeTargetChange { Recheck: { } document } change:
                await PreviewAsync(client, change.Offer, document, row);
                break;
            case HomeTargetChange change:
                await PreviewLibraryAsync(client, action, change.Offer);
                break;
            case HomeTargetMerge merge:
                var generation = libraryGeneration;
                if (PickLocalFile(merge.Extensions, action.Label) is { } file && generation == libraryGeneration)
                    await AnsweredAsync(client, await JobAsync(client, new HomeWorkLibraryChange(new HomeLibraryChangeReadMerge(file))));
                break;
            case HomeTargetCheckLibrary:
                await CheckLibraryAsync(client, action.Label);
                break;
        }
    }

    /// <summary>A report's form. It stays as typed until a newer report takes its place.</summary>
    private void DrawForm(HomeForm form)
    {
        var fields = form.Fields.Where(field => field.Visible).ToArray();
        var boxes = new Dictionary<string, TextBox>();
        foreach (var field in fields)
        {
            var box = new TextBox { Header = field.Label, Text = field.Value };
            AutomationProperties.SetAutomationId(box, "HomeForm-" + field.Id);
            boxes.Add(field.Id, box);
            Citations.Children.Add(box);
            if (field.Problem is not { } problem) continue;
            AutomationProperties.SetHelpText(box, problem);
            var text = ReviewText(problem);
            text.Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"];
            Citations.Children.Add(text);
            box.DispatcherQueue.TryEnqueue(() => box.Focus(FocusState.Programmatic));
        }
        var submit = new Button { Content = form.Submit, Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
        AutomationProperties.SetAutomationId(submit, "HomeForm-submit");
        AutomationProperties.SetHelpText(submit, form.Help);
        ToolTipService.SetToolTip(submit, form.Help);
        submit.Click += async (_, _) => await WhenFreeAsync(() => RunAsync(async client =>
        {
            var values = form.Fields.Select(field =>
                new RecordValue(field.Id, boxes.TryGetValue(field.Id, out var box) ? box.Text : field.Value)).ToArray();
            DrawReport(await JobAsync(client, new HomeWorkAnswered(form.Offer, values)));
        }));
        Citations.Children.Add(submit);
    }

    /// Page corrections to tick one by one, and the copy that gets the ticked ones.
    private void DrawCorrections(HomeCorrections corrections)
    {
        var title = ReviewText(corrections.Title);
        AutomationProperties.SetHeadingLevel(title, AutomationHeadingLevel.Level2);
        Citations.Children.Add(title);
        var save = new Button
        {
            Content = corrections.Save,
            IsEnabled = false,
            Style = (Style)Application.Current.Resources["AccentButtonStyle"],
        };
        var boxes = new List<(string Id, CheckBox Box)>();
        foreach (var row in corrections.Rows)
        {
            var text = $"{row.Text}\n\u2212 {row.Line.Before}\n+ {row.Line.After}\n{row.Location}";
            var box = new CheckBox { Content = new TextBlock { Text = text, TextWrapping = TextWrapping.Wrap } };
            AutomationProperties.SetAutomationId(box, "HomeCorrection-" + row.Id);
            AutomationProperties.SetName(box, text);
            box.Checked += (_, _) => save.IsEnabled = true;
            box.Unchecked += (_, _) => save.IsEnabled = boxes.Any(other => other.Box.IsChecked == true);
            boxes.Add((row.Id, box));
            Citations.Children.Add(box);
        }
        AutomationProperties.SetAutomationId(save, "HomeCorrections-save");
        AutomationProperties.SetHelpText(save, corrections.Help);
        ToolTipService.SetToolTip(save, corrections.Help);
        save.Click += async (_, _) =>
        {
            var chosen = boxes.Where(row => row.Box.IsChecked == true).Select(row => row.Id).ToArray();
            await SaveAsync(corrections.File, corrections.Save, (path, replace) =>
                new HomeWorkSaveCorrections(Chosen: chosen, Destination: path, Offer: corrections.Offer, Replace: replace));
        };
        Citations.Children.Add(save);
    }

    private HomeReport? shownReport;
    private int? shownFinding;

    /// <summary>The same document's newer list. The chosen line stays while it is still there.</summary>
    private void RefreshReport(HomeReport report)
    {
        var earlier = shownReport;
        var chosen = shownFinding is { } index ? earlier?.Findings.ElementAtOrDefault(index) : null;
        DocumentStyle.Visibility = Visibility.Collapsed;
        DocumentActions.SecondaryCommands.Clear();
        DrawReport(new HomeResultReport(report));
        int at = chosen is null ? -1
            : Array.FindIndex(report.Findings, finding => finding.Text == chosen.Text && finding.Kind == chosen.Kind);
        if (at >= 0) ShowEvidence(report, at);
        if (report.Message != earlier?.Message)
            FrameworkElementAutomationPeer.CreatePeerForElement(ReportMessage)
                ?.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
    }

    private static ScrollViewer? FindScroll(DependencyObject part)
    {
        for (int i = 0; i < VisualTreeHelper.GetChildrenCount(part); i++)
        {
            var child = VisualTreeHelper.GetChild(part, i);
            if ((child as ScrollViewer ?? FindScroll(child)) is { } found) return found;
        }
        return null;
    }

    private void ShowEvidence(HomeReport report, int? index)
    {
        shownFinding = index;
        ClearPreview();
        ReviewControls.Children.Clear();
        AttentionTitle.Text = report.Findings.Any(finding => finding.Kind != HomeFindingKind.NewWork) ? model!.Words.NeedsAttention : "";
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
    public string ActionName => Finding.Action?.Label ?? "";
    public string ActionHelp => Finding.Action?.Help ?? "";
    public Visibility FixVisibility => Finding.Action is null || Preview is not null ? Visibility.Collapsed : Visibility.Visible;
    public string? RenamePreview => Finding.Action?.Line is { } line ? $"\u2212 {line.Before}\n+ {line.After}" : null;
    public Visibility PreviewVisibility => RenamePreview is null ? Visibility.Collapsed : Visibility.Visible;
}
