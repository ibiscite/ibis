using System.ComponentModel;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using System.Runtime.InteropServices;
using Windows.ApplicationModel.DataTransfer;
using Windows.Graphics;
using Windows.Storage;
using Windows.System;

namespace IbisPicker;

/// <summary>The Ibis window draws the shared Home model and runs its jobs on a window-owned engine connection.</summary>
public sealed partial class IbisWindow : Window
{
    private readonly CancellationTokenSource closing = new();
    private PickerEngine? engine;
    private HomeModel? model;
    internal Action<ProjectAppendUndo?>? DidAppendProject { get; set; }
    private Func<PickerEngine, HomeWords, Task>? pendingCommand;
    internal Action<ItemRef, string?>? OpenCitedPreview { get; set; }
    private bool pendingCited;
    private HomeDocument? document;
    private StackPanel? inlinePreview;
    private FindingRow? previewRow;
    private abstract record ChangeUndo;
    private sealed record ManuscriptUndo(HomeWorkUndoRename Request) : ChangeUndo;
    private sealed record BibliographyUndo(BibRequestUndo Request, string? Recheck) : ChangeUndo;
    private ChangeUndo? receipt;
    private bool busy;
    private bool canCancel;
    private CancellationTokenSource? cancelJob;

    internal IbisWindow()
    {
        InitializeComponent();
        SettingsDeclaration.Mirror(this);
        WindowChrome.Extend(this, WindowTitleBar, SettingsDeclaration.Text("app"));
        RetryButton.Content = SettingsDeclaration.Text("tryAgain");
        Navigation.Loaded += WindowLoaded;
        Navigation.SelectionChanged += NavigationSelectionChanged;
        Closed += (_, _) =>
        {
            closing.Cancel();
            engine?.Dispose();
            engine = null;
        };
    }

    private async void WindowLoaded(object sender, RoutedEventArgs args)
    {
        Navigation.Loaded -= WindowLoaded;
        SizeOnOpen();
        await LoadAsync();
    }

    private Task LoadAsync() => RunAsync(async client =>
    {
        var loaded = await client.ReadHomeAsync(closing.Token);
        closing.Token.ThrowIfCancellationRequested();
        model = loaded;
        var words = loaded.Words;
        DocumentsHeader.Content = DocumentsTitle.Text = words.Documents;
        ChooseItem.Content = HomeChooseDocument.Content = words.ChooseDocument;
        HomeCheckDocument.Label = words.CheckDocument;
        DropHint.Text = words.DropDocument;
        OpenDocumentButton.Label = words.OpenDocument;
        CancelButton.Content = words.Cancel;
        LibraryItem.Content = LibraryTitle.Text = words.Library;
        LibraryRefresh.Content = words.Refresh;
        CitedItem.Content = CitedTitle.Text = loaded.Sections.First(row => row.Section == HomeSection.Cited).Title;
        CitedHistory.Header = words.History;
        CitedAll.Content = words.HistoryAll;
        CitedSinceOpening.Content = words.HistorySinceOpening;
        CitedHistory.SelectedItem = pendingCited ? CitedSinceOpening : CitedAll;
        CitedRefresh.Content = words.Refresh;
        CheckLibrary.Content = words.CheckLibrary;
        TidyFile.Content = words.TidyFile;
        RenameFiles.Content = words.RenameFiles;
        FreePdfs.Content = words.FreePdfs;
        UndoChange.Content = words.Undo;
        ReviewAdditions.Content = words.ReviewChanges;
        CitedBibliographyHeading.Text = words.Bibliography;
        if (!pendingCited)
        {
            Navigation.SelectedItem = LibraryItem;
            await ReadLibraryAsync(client);
        }
    });

    /// <summary>The picker's Cited Since Opening: Cited, narrowed to this run of Ibis.</summary>
    internal void ShowCitedSinceOpening()
    {
        // A selection starts a read, which would be skipped while the overview or another job runs.
        if (model is null || busy)
        {
            pendingCited = true;
            return;
        }
        pendingCited = false;
        // Changing either selection reads Cited again; asked again while it shows, read it here.
        bool shown = ReferenceEquals(Navigation.SelectedItem, CitedItem) && ReferenceEquals(CitedHistory.SelectedItem, CitedSinceOpening);
        CitedHistory.SelectedItem = CitedSinceOpening;
        Navigation.SelectedItem = CitedItem;
        if (shown)
            _ = ReadCitedAsync();
    }

    private async void RetryClicked(object sender, RoutedEventArgs args) => await LoadAsync();

    private async void ChooseDocumentClicked(object sender, RoutedEventArgs args) => await ChooseDocumentAsync();

    private async void NavigationItemInvoked(NavigationView sender, NavigationViewItemInvokedEventArgs args)
    {
        if (args.InvokedItemContainer == ChooseItem)
            await ChooseDocumentAsync();
    }

    private async void NavigationSelectionChanged(NavigationView sender, NavigationViewSelectionChangedEventArgs args)
    {
        ClearPreview();
        RefreshControls();
        if (model is null || busy)
            return;
        LibraryScroll.ChangeView(null, 0, null, true);
        if (ReferenceEquals(args.SelectedItem, CitedItem))
            await ReadCitedAsync();
        else if (ReferenceEquals(args.SelectedItem, LibraryItem))
            await RunAsync(ReadLibraryAsync);
    }

    private async void CitedHistoryChanged(object sender, SelectionChangedEventArgs args)
    {
        if (model is not null && ReferenceEquals(Navigation.SelectedItem, CitedItem))
            await ReadCitedAsync();
    }

    private async void CitedRefreshClicked(object sender, RoutedEventArgs args) => await ReadCitedAsync();

    private Task ReadCitedAsync() => RunAsync(async client =>
    {
        CitedList.ItemsSource = null;
        CitedMessage.Visibility = Visibility.Collapsed;
        CitedBibliography.Visibility = Visibility.Collapsed;
        CitedBibliographyText.Text = "";
        HomeWork work = ReferenceEquals(CitedHistory.SelectedItem, CitedSinceOpening)
            ? new HomeWorkCitedSinceOpening() : new HomeWorkCited();
        if (await JobAsync(client, work) is HomeResultCited cited && model is not null)
        {
            var words = model.Words;
            CitedList.ItemsSource = cited.Groups.Select(group => new CitedGroup(group.Title, group.References
                .Select(reference => new CitedReference(reference.Title, reference.Item, group.App, words.Recopy, SettingsDeclaration.Text("reader-show")))
                .ToArray(), words)).ToArray();
            CitedMessage.Text = cited.Message;
            CitedMessage.Visibility = cited.Groups.Length == 0 ? Visibility.Visible : Visibility.Collapsed;
            var items = cited.Groups.SelectMany(group => group.References).Select(reference => reference.Item).Distinct().ToArray();
            if (items.Length > 0 && await JobAsync(client, new HomeWorkReviewBibliography(items)) is HomeResultBibliography bibliography)
            {
                CitedBibliographyText.Text = bibliography.Text;
                CitedBibliography.Visibility = Visibility.Visible;
            }
        }
        await ReadOverviewAsync(client);
    });

    private void CitedPreviewClicked(object sender, RoutedEventArgs args)
    {
        if (sender is Button { DataContext: CitedReference reference })
            OpenCitedPreview?.Invoke(reference.Item, BibFile);
    }

    private void ClearPreview()
    {
        previewRow?.ShowPreview(null);
        previewRow = null;
        inlinePreview = null;
        LibraryPreview.Content = AdditionsPreview.Content = null;
    }

    private async Task PreviewAsync(PickerEngine client, Func<string?, BibRequest> request,
        string? recheck = null, FindingRow? row = null)
    {
        ClearPreview();
        var section = Navigation.SelectedItem;
        if (model is not { Words: var words } ||
            await client.BibAsync(request(null), closing.Token) is not BibResultPreview preview)
        {
            ShowProblem(SettingsDeclaration.Text("requestFailed"));
            return;
        }
        closing.Token.ThrowIfCancellationRequested();
        if (!ReferenceEquals(section, Navigation.SelectedItem))
            return;
        var changes = preview.Changes;
        var rows = new StackPanel { Spacing = DesignTokens.GapTight };
        var confirmed = changes.Presentation switch
        {
            ChangePresentation.Unchanged => null,
            ChangePresentation.Inline or ChangePresentation.Diff or ChangePresentation.Batch => request(changes.Confirm),
        };
        if (confirmed is not null)
        {
            var file = ReviewText(changes.File);
            file.FontWeight = Microsoft.UI.Text.FontWeights.SemiBold;
            ToolTipService.SetToolTip(file, changes.File);
            rows.Children.Add(file);
        }
        DrawChanges(rows, changes, words);
        if (changes.Presentation == ChangePresentation.Batch && confirmed is not null)
        {
            var review = ReferenceDialog(words.ReviewChanges, rows);
            review.PrimaryButtonText = changes.Apply;
            if (await review.ShowAsync() == ContentDialogResult.Primary && !closing.IsCancellationRequested)
                await ApplyAsync(client, confirmed, recheck);
            return;
        }

        // A recycled list container can represent another finding. Attach to the originating row.
        inlinePreview = rows;
        previewRow = row;
        if (row is not null)
            row.ShowPreview(rows);
        else if (recheck is not null)
            AdditionsPreview.Content = rows;
        else
            LibraryPreview.Content = rows;
        var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapRelated };
        if (confirmed is not null)
        {
            var apply = new Button { Content = changes.Apply, Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
            apply.Click += async (_, _) =>
            {
                if (!busy && ReferenceEquals(inlinePreview, rows))
                {
                    ClearPreview();
                    await RunAsync(engine => ApplyAsync(engine, confirmed, recheck));
                }
            };
            actions.Children.Add(apply);
        }
        var cancel = new Button { Content = words.Cancel };
        cancel.Click += (_, _) =>
        {
            if (ReferenceEquals(inlinePreview, rows))
                ClearPreview();
        };
        actions.Children.Add(cancel);
        rows.Children.Add(actions);
    }

    private async Task ApplyAsync(PickerEngine client, BibRequest change, string? recheck = null)
    {
        var result = await client.BibAsync(change, closing.Token);
        ClearLibraryReport();
        if (result is not BibResultApplied applied || model is null)
        {
            ShowProblem(SettingsDeclaration.Text("requestFailed"));
            return;
        }
        string? path = change switch
        {
            BibRequestAdd add => add.Path,
            BibRequestFix fix => fix.Path,
            _ => null,
        };
        receipt = applied.Undo is { } token && path is not null
            ? new BibliographyUndo(new BibRequestUndo(path, token), recheck) : null;
        ShowReceipt($"{model.Words.Applied} {applied.Changes.File} · {applied.Changes.Summary}");
        if (recheck is not null)
            await RecheckAsync(client, recheck);
        else
            await ReadOverviewAsync(client);
    }

    private void ShowReceipt(string message)
    {
        ChangeReceipt.Message = message;
        UndoChange.Visibility = receipt is null ? Visibility.Collapsed : Visibility.Visible;
        ChangeReceipt.IsOpen = true;
    }

    private async void UndoChangeClicked(object sender, RoutedEventArgs args)
    {
        if (receipt is not { } undo)
            return;
        await RunAsync(async client =>
        {
            ClearPreview();
            switch (undo)
            {
                case ManuscriptUndo manuscript:
                    if (await JobAsync(client, manuscript.Request) is not HomeResultReport report)
                        return;
                    DrawReport(report);
                    break;
                case BibliographyUndo bib:
                    if (await client.BibAsync(bib.Request, closing.Token) is not BibResultUndone)
                    {
                        ShowProblem(SettingsDeclaration.Text("requestFailed"));
                        return;
                    }
                    ClearLibraryReport();
                    break;
            }
            receipt = null;
            ChangeReceipt.IsOpen = false;
            if (undo is BibliographyUndo { Recheck: { } path })
                await RecheckAsync(client, path);
            else if (undo is BibliographyUndo)
                await ReadOverviewAsync(client);
        });
    }

    private async Task RecheckAsync(PickerEngine client, string path)
    {
        // If the recheck fails, the old report must not offer the same write again.
        ClearFindings();
        DrawReport(await JobAsync(client, new HomeWorkCheckDocument(path)));
    }

    private void ClearLibraryReport()
    {
        ClearPreview();
        LibraryReport.Visibility = Visibility.Collapsed;
        LibraryFindings.Children.Clear();
    }

    private static void DrawChanges(StackPanel rows, ChangeSet changes, HomeWords words)
    {
        rows.Children.Add(ReviewText(changes.Summary));
        if (changes.Presentation == ChangePresentation.Unchanged)
            return;
        if (changes.Presentation == ChangePresentation.Diff)
        {
            rows.Children.Add(ReviewText(changes.Diff));
            return;
        }
        foreach (var entry in changes.Entries)
        {
            string kind = entry.Change switch
            {
                EntryChangeKind.Added => words.ChangeAdded,
                EntryChangeKind.Removed => words.ChangeRemoved,
                EntryChangeKind.Changed => words.ChangeChanged,
                EntryChangeKind.Moved => words.ChangeMoved,
            };
            var heading = ReviewText($"{kind} · {entry.DisplayKey}");
            heading.FontWeight = Microsoft.UI.Text.FontWeights.SemiBold;
            AutomationProperties.SetHeadingLevel(heading, AutomationHeadingLevel.Level3);
            rows.Children.Add(heading);
            if (entry.Title is { Length: > 0 } title)
                rows.Children.Add(ReviewText(title));
            foreach (var field in entry.Fields)
                rows.Children.Add(ReviewText($"{field.Field}  {field.Comparison}"));
        }
        rows.Children.Add(new Expander
        {
            Header = words.ShowDiff, Content = ReviewText(changes.Diff),
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
        });
    }

    private static TextBlock ReviewText(string text) =>
        new() { Text = text, TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true };

    private async void CitedCopyClicked(object sender, RoutedEventArgs args)
    {
        if (sender is not Button { DataContext: CitedReference reference })
            return;

        await RunAsync(async client =>
        {
            if (await JobAsync(client, new HomeWorkCopyCitation([reference.Item], reference.App)) is not HomeResultCopied copied)
                return;

            try
            {
                var data = new DataPackage();
                data.SetText(copied.Text);
                if (copied.Html is { } html)
                    data.SetHtmlFormat(HtmlFormatHelper.CreateHtmlFormat(html));
                if (copied.Rtf is { } rtf)
                    data.SetRtf(rtf);
                Clipboard.SetContent(data);
                Clipboard.Flush();
                CitedStatus.Text = copied.Message;
            }
            catch (COMException)
            {
                ShowProblem(SettingsDeclaration.Text("requestFailed"));
            }
        });
    }

    private void CitedExportBibtexClicked(object sender, RoutedEventArgs args) =>
        QueueCitedExport(sender, HomeExportFormat.Bibtex, "bib");

    private void CitedExportCslJsonClicked(object sender, RoutedEventArgs args) =>
        QueueCitedExport(sender, HomeExportFormat.CslJson, "json");

    private void QueueCitedExport(object sender, HomeExportFormat format, string extension)
    {
        if (sender is MenuFlyoutItem { CommandParameter: ItemRef[] { Length: > 0 } items, Text: var label })
            DispatcherQueue.TryEnqueue(async () => await ExportCitedAsync(items, format, extension, label));
    }

    private async Task ExportCitedAsync(ItemRef[] items, HomeExportFormat format, string extension, string label)
    {
        if (model is not { Words: var words } || busy || closing.IsCancellationRequested)
            return;
        try
        {
            if (LibraryFilePicker.SaveNew(this, extension, words.ExportReferences, words.ReferencesFilename, label) is { } path)
            {
                await RunAsync(async client =>
                {
                    if (await JobAsync(client, new HomeWorkExportReferences(path, format, items)) is HomeResultReport exported)
                        CitedStatus.Text = exported.Report.Message;
                });
            }
        }
        catch (COMException)
        {
            ShowProblem(SettingsDeclaration.Text("requestFailed"));
        }
    }

    private async Task ChooseDocumentAsync()
    {
        if (model is not { } loaded || busy)
            return;
        try
        {
            if (LibraryFilePicker.Pick(this, loaded.DocumentExtensions, null, button: loaded.Words.OpenDocument) is { } file)
                await OpenPathAsync(file);
        }
        catch (COMException)
        {
            ShowProblem(SettingsDeclaration.Text("requestFailed"));
        }
    }

    private void DocumentDragOver(object sender, DragEventArgs args)
    {
        if (model is not null && !busy && args.DataView.Contains(StandardDataFormats.StorageItems))
            args.AcceptedOperation = DataPackageOperation.Copy;
    }

    private async void DocumentDropped(object sender, DragEventArgs args)
    {
        if (model is null || busy || !args.DataView.Contains(StandardDataFormats.StorageItems))
            return;
        var deferral = args.GetDeferral();
        string? path = null;
        try
        {
            if ((await args.DataView.GetStorageItemsAsync()).OfType<StorageFile>().FirstOrDefault() is { } file)
                path = file.Path;
        }
        catch (COMException)
        {
            ShowProblem(SettingsDeclaration.Text("requestFailed"));
        }
        finally
        {
            deferral.Complete();
        }
        if (path is not null)
            await OpenPathAsync(path);
    }

    private Task OpenPathAsync(string path) =>
        RunAsync(async client => DrawReport(await JobAsync(client, new HomeWorkOpenDocument(path))));

    private void ClearFindings()
    {
        ClearPreview();
        Findings.ItemsSource = null;
        ReviewAdditions.Tag = null;
        Additions.Visibility = Visibility.Collapsed;
    }

    private void ShowOpenedDocument(HomeDocument opened)
    {
        ClearFindings();
        if (document?.Path != opened.Path && receipt is ManuscriptUndo or BibliographyUndo { Recheck: not null })
        {
            receipt = null;
            ChangeReceipt.IsOpen = false;
        }
        document = opened;
        HomeDocumentName.Text = opened.Name;
        DocumentItem.Content = opened.Name;
        DocumentItem.Visibility = Visibility.Visible;
        LibraryFilePicker.RememberDocument(opened.Path);
        ToolTipService.SetToolTip(DocumentItem, opened.Name);
        Navigation.SelectedItem = DocumentItem;
        RefreshControls();
    }

    private async void CheckDocumentClicked(object sender, RoutedEventArgs args)
    {
        if (document is { } selected)
            await RunAsync(async client => DrawReport(await JobAsync(client, new HomeWorkCheckDocument(selected.Path))));
    }

    private async void OpenDocumentClicked(object sender, RoutedEventArgs args)
    {
        if (document is { } selected)
            await OpenDocumentAsync(selected.Path);
    }

    private async Task OpenDocumentAsync(string path)
    {
        try
        {
            if (await Launcher.LaunchFileAsync(await StorageFile.GetFileFromPathAsync(path)))
                return;
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or COMException)
        {
            // Windows could not open the selected file.
        }
        ShowProblem(SettingsDeclaration.Text("requestFailed"));
    }

    private async Task RunAsync(Func<PickerEngine, Task> operation)
    {
        if (busy || closing.IsCancellationRequested)
            return;
        busy = true;
        JobStatus.Text = "";
        CitedStatus.Text = "";
        Problem.IsOpen = false;
        RefreshControls();
        try
        {
            engine ??= new PickerEngine(Path.Combine(AppContext.BaseDirectory, "ibis.exe"), useDaemon: true,
                interfaceLanguage: SettingsDeclaration.Language);
            await operation(engine);
        }
        catch (PickerRequestException refusal)
        {
            ShowProblem(refusal.Error.Text);
        }
        catch (Exception error) when (PickerWindow.IsEngineError(error))
        {
            engine?.Dispose();
            engine = null;
            ShowProblem(SettingsDeclaration.Text("requestFailed"));
        }
        finally
        {
            busy = canCancel = false;
            cancelJob = null;
            if (!closing.IsCancellationRequested)
            {
                RefreshControls();
                if (model is not null && pendingCited)
                    ShowCitedSinceOpening();
                else if (model is not null && pendingCommand is { } command)
                {
                    pendingCommand = null;
                    RunWhenReady(command);
                }
            }
        }
    }

    private async Task<HomeResult?> JobAsync(PickerEngine client, HomeWork work, string? libraryFile = null)
    {
        var token = closing.Token;
        using var cancel = new CancellationTokenSource();
        cancelJob = cancel;
        bool showedDocument = false;
        void Draw(HomeJobState state)
        {
            token.ThrowIfCancellationRequested();
            if (!showedDocument && state.OpenedDocument is { } opened)
            {
                ShowOpenedDocument(opened);
                showedDocument = true;
            }
            if (state.Running) JobStatus.Text = state.Status;
            canCancel = state.Cancellable;
            RefreshControls();
        }
        var job = await client.RunHomeAsync(work, token, libraryFile, Draw, cancel.Token);
        cancelJob = null;
        Draw(job);
        if (job.Result is null)
            ShowProblem(job.Status);
        if (job.Result is HomeResultReport { Report.ProjectAppend: { } append })
            DidAppendProject?.Invoke(append);
        return job.Result;
    }

    private void CancelClicked(object sender, RoutedEventArgs args)
    {
        cancelJob?.Cancel();
        CancelButton.IsEnabled = false;
    }

    private void DrawReport(HomeResult? result)
    {
        if (result is not HomeResultReport checkedDocument || model is not { Words: var words })
            return;
        ClearPreview();
        var report = checkedDocument.Report;
        ReportMessage.Text = report.Message;
        ReportNote.Text = report.Note ?? "";
        ReportNote.Visibility = report.Note is null ? Visibility.Collapsed : Visibility.Visible;
        Findings.ItemsSource = report.Findings.Select(finding => new FindingRow(finding, words)).ToArray();
        ReviewAdditions.Tag = report.Additions;
        Additions.Visibility = Visibility.Collapsed;
        if (report.Additions is { Batch: true } additions)
        {
            AdditionsFile.Text = Path.GetFileName(additions.File);
            ToolTipService.SetToolTip(AdditionsFile, additions.File);
            AdditionsKeys.Text = string.Join(", ", additions.Entries.Select(entry => entry.Key));
            AutomationProperties.SetHelpText(ReviewAdditions, $"{additions.File}\n{AdditionsKeys.Text}");
            Additions.Visibility = Visibility.Visible;
        }
        if (report.Undo is { } undo)
        {
            receipt = new ManuscriptUndo(new HomeWorkUndoRename(undo.Path, undo.Token));
            ShowReceipt(undo.Text);
        }
    }

    private async void ReviewAdditionsClicked(object sender, RoutedEventArgs args)
    {
        if (document is { } selected && ReviewAdditions.Tag is HomeAdditions { Batch: true } additions)
            await RunAsync(client => PreviewAdditionsAsync(client, additions, selected.Path));
    }

    private Task PreviewAdditionsAsync(PickerEngine client, HomeAdditions additions, string path)
    {
        var entries = additions.Entries.Select(entry => new CitedAs(new ItemSelectorId(entry.Item), entry.Key)).ToArray();
        return PreviewAsync(client, apply => new BibRequestAdd(entries, additions.File, apply), path);
    }

    private async void FixFindingClicked(object sender, RoutedEventArgs args)
    {
        if (sender is not Button { DataContext: FindingRow row })
            return;
        var finding = row.Finding;
        await RunAsync(async client =>
        {
            if (finding.ArchiveUrl is { } url)
            {
                if (await JobAsync(client, new HomeWorkArchiveLink(url)) is HomeResultOpen snapshot &&
                    (!Uri.TryCreate(snapshot.Uri, UriKind.Absolute, out var link) || link.Scheme is not ("http" or "https")
                    || !await Launcher.LaunchUriAsync(link)))
                    ShowProblem(SettingsDeclaration.Text("requestFailed"));
                return;
            }
            switch (finding.Fix)
            {
                case HomeFixAdd add:
                    var entry = new CitedAs(new ItemSelectorId(add.Item), add.Key);
                    await PreviewAsync(client, apply => new BibRequestAdd([entry], add.File, apply), finding.Document, row);
                    break;
                case HomeFixRename rename:
                    DrawReport(await JobAsync(client,
                        new HomeWorkRenameKey(rename.From, rename.Line, finding.Document, rename.To)));
                    break;
                case null when finding.Document.Length > 0:
                    await OpenDocumentAsync(finding.Document);
                    break;
            }
        });
    }

    private void ShowProblem(string text)
    {
        if (closing.IsCancellationRequested)
            return;
        Problem.Title = text;
        RetryButton.Visibility = model is null ? Visibility.Visible : Visibility.Collapsed;
        Problem.IsOpen = true;
    }

    private void RefreshControls()
    {
        bool cited = ReferenceEquals(Navigation.SelectedItem, CitedItem);
        bool library = ReferenceEquals(Navigation.SelectedItem, LibraryItem);
        bool reading = ReferenceEquals(Navigation.SelectedItem, DocumentItem) && document is not null;
        DocumentItem.IsEnabled = document is not null && (!busy || reading);
        LibraryItem.IsEnabled = model is not null && (!busy || library);
        CitedItem.IsEnabled = model is not null && (!busy || cited);
        ChooseItem.IsEnabled = HomeChooseDocument.IsEnabled = RecentDocuments.IsEnabled = model is not null && !busy;
        LibraryHeader.Visibility = LibraryDocuments.Visibility = library ? Visibility.Visible : Visibility.Collapsed;
        LibraryScroll.Visibility = library || cited ? Visibility.Visible : Visibility.Collapsed;
        DocumentHeader.Visibility = reading ? Visibility.Visible : Visibility.Collapsed;
        Findings.Visibility = reading && Findings.ItemsSource is not null ? Visibility.Visible : Visibility.Collapsed;
        Findings.IsEnabled = !busy;
        CitedHeader.Visibility = CitedContent.Visibility = cited ? Visibility.Visible : Visibility.Collapsed;
        HomeCheckDocument.IsEnabled = OpenDocumentButton.IsEnabled = CitedHistory.IsEnabled = CitedRefresh.IsEnabled = !busy;
        LibraryRefresh.IsEnabled = CheckLibrary.IsEnabled = TidyFile.IsEnabled = RenameFiles.IsEnabled = FreePdfs.IsEnabled = !busy;
        UndoChange.IsEnabled = !busy;
        Activity.Visibility = busy ? Visibility.Visible : Visibility.Collapsed;
        Progress.IsActive = busy;
        CancelButton.Visibility = canCancel ? Visibility.Visible : Visibility.Collapsed;
        CancelButton.IsEnabled = cancelJob is { IsCancellationRequested: false };
    }

    private void SizeOnOpen()
    {
        double scale = Navigation.XamlRoot?.RasterizationScale ?? 1.0;
        var work = DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Nearest).WorkArea;
        AppWindow.ResizeClient(new SizeInt32(Math.Min((int)Math.Ceiling(900 * scale), work.Width),
            Math.Min((int)Math.Ceiling((600 + WindowTitleBar.ActualHeight) * scale), work.Height)));
        var size = AppWindow.Size;
        if (AppWindow.Presenter is OverlappedPresenter presenter)
        {
            var client = AppWindow.ClientSize;
            presenter.PreferredMinimumWidth = (int)Math.Ceiling(720 * scale) + size.Width - client.Width;
            presenter.PreferredMinimumHeight = (int)Math.Ceiling((480 + WindowTitleBar.ActualHeight) * scale) + size.Height - client.Height;
        }
        AppWindow.Move(new PointInt32(work.X + Math.Max(0, (work.Width - size.Width) / 2),
            work.Y + Math.Max(0, (work.Height - size.Height) / 2)));
    }
}

public sealed class FindingRow(HomeFinding finding, HomeWords words) : INotifyPropertyChanged
{
    public HomeFinding Finding { get; } = finding;
    private HomeWords Words { get; } = words;
    public StackPanel? Preview { get; private set; }
    public event PropertyChangedEventHandler? PropertyChanged;

    internal void ShowPreview(StackPanel? preview)
    {
        Preview = preview;
        PropertyChanged?.Invoke(this, new(nameof(Preview)));
        PropertyChanged?.Invoke(this, new(nameof(FixVisibility)));
    }

    public string? FixLabel => Finding.ArchiveUrl is not null ? Words.ArchiveSnapshot : Finding.Fix switch
    {
        HomeFixAdd add => add.Label,
        HomeFixRename rename => rename.Label,
        null when Finding.Document.Length > 0 => Words.OpenDocument,
        _ => null,
    };
    public Visibility FixVisibility => FixLabel is null || Preview is not null ? Visibility.Collapsed : Visibility.Visible;
    public string? RenamePreview => Finding.Fix is HomeFixRename rename ? $"− {rename.Before}\n+ {rename.After}" : null;
    public Visibility PreviewVisibility => Finding.Fix is HomeFixRename ? Visibility.Visible : Visibility.Collapsed;
}

public sealed record CitedGroup(string Title, CitedReference[] References, HomeWords Words)
{
    public ItemRef[] Items { get; } = References.Select(reference => reference.Item).ToArray();
}

public sealed record CitedReference(string Title, ItemRef Item, string? App, string CopyLabel, string PreviewLabel);
