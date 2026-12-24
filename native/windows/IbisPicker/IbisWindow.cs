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
    internal Action<ItemRef, string?>? OpenReferencePreview { get; set; }
    internal Action<string>? LookUpPdf { get; set; }
    private bool pendingCited;
    private readonly Queue<Func<PickerEngine, Task>> pendingFiles = new();
    private HomeDocument? document;
    private HomeDocumentTools? tools;
    private HomeResultBibliography? documentList;
    private StackPanel? inlinePreview;
    private FindingRow? previewRow;
    private abstract record ChangeUndo;
    private sealed record ManuscriptUndo(HomeWorkUndoRename Request) : ChangeUndo;
    private sealed record BibliographyUndo(HomeChange Request, string? Recheck) : ChangeUndo;
    private ChangeUndo? receipt;
    private bool busy;
    private bool canCancel;
    private CancellationTokenSource? cancelJob;

    internal void BindSyncReview(Action review, bool pending)
    {
        SyncReview.Click += (_, _) => review();
        SetSyncPending(pending);
    }

    internal void SetSyncPending(bool pending) =>
        SyncReview.Visibility = pending ? Visibility.Visible : Visibility.Collapsed;

    internal IbisWindow()
    {
        InitializeComponent();
        SettingsDeclaration.Mirror(this);
        WindowChrome.Extend(this, WindowTitleBar, SettingsDeclaration.Text("app"));
        RetryButton.Content = SettingsDeclaration.Text("tryAgain");
        SyncReview.Content = SettingsDeclaration.Text("syncAlertTitle");
        Navigation.Loaded += WindowLoaded;
        Navigation.SelectionChanged += NavigationSelectionChanged;
        Closed += (_, _) =>
        {
            closing.Cancel();
            sharePresenter.Dispose();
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
        var loaded = await client.HomeModelAsync(new(client.InterfaceLanguage), closing.Token);
        closing.Token.ThrowIfCancellationRequested();
        model = loaded;
        var words = loaded.Words;
        DocumentsItem.Content = DocumentsTitle.Text = words.Documents;
        ChooseItem.Content = HomeChooseDocument.Content = words.ChooseDocument;
        DropHint.Text = words.DropDocument;
        CancelButton.Content = words.Cancel;
        LibraryItem.Content = LibraryTitle.Text = loaded.Sections.First(row => row.Section == HomeSection.Library).Title;
        LibraryRefresh.Content = words.Refresh;
        LibraryAttentionTitle.Text = words.NeedsAttention;
        DocumentItem.Content = loaded.Sections.First(row => row.Section == HomeSection.ThisDocument).Title;
        CitedItem.Content = CitedTitle.Text = loaded.Sections.First(row => row.Section == HomeSection.Cited).Title;
        foreach (var combo in new[] { DocumentStyle, CitedStyle })
        {
            AutomationProperties.SetName(combo, words.CitationStyle);
            combo.DisplayMemberPath = nameof(SettingsCatalogueOption.Label);
            combo.ItemsSource = loaded.Styles.Prepend(new SettingsCatalogueOption("", words.DefaultStyle)).ToArray();
            combo.SelectedIndex = 0;
        }
        DocumentStyle.SelectionChanged += async (_, _) =>
        {
            if (!busy) await RunAsync(DocumentBibliographyAsync);
        };
        CitedScope.Header = words.Bibliography;
        CitedScope.SelectionChanged += CitedSelectionChanged;
        CitedStyle.SelectionChanged += CitedSelectionChanged;
        CitedHistory.Header = words.History;
        CitedAll.Content = words.HistoryAll;
        CitedSinceOpening.Content = words.HistorySinceOpening;
        CitedHistory.SelectedItem = pendingCited ? CitedSinceOpening : CitedAll;
        CitedRefresh.Content = words.Refresh;
        UndoChange.Content = words.Undo;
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
        SaveReceipt.IsOpen = false;
        RefreshControls();
        if (model is null || busy)
            return;
        if (ReferenceEquals(args.SelectedItem, CitedItem))
            await ReadCitedAsync();
        else if (ReferenceEquals(args.SelectedItem, LibraryItem))
            await RunAsync(ReadLibraryAsync);
        else if (ReferenceEquals(args.SelectedItem, DocumentsItem))
            await RunAsync(_ => ReadRecentDocumentsAsync());
    }

    private async void CitedHistoryChanged(object sender, SelectionChangedEventArgs args)
    {
        if (model is not null && ReferenceEquals(Navigation.SelectedItem, CitedItem))
            await ReadCitedAsync();
    }

    private async void CitedRefreshClicked(object sender, RoutedEventArgs args) => await ReadCitedAsync();

    private Task ReadCitedAsync() => RunAsync(async client =>
    {
        CitedScope.ItemsSource = null;
        CitedScope.Visibility = Visibility.Collapsed;
        CitedStyle.Visibility = Visibility.Collapsed;
        CitedList.ItemsSource = null;
        CitedMessage.Visibility = Visibility.Collapsed;
        CitedBibliography.Visibility = Visibility.Collapsed;
        HomeWork work = ReferenceEquals(CitedHistory.SelectedItem, CitedSinceOpening)
            ? new HomeWorkCitedSinceOpening() : new HomeWorkCited();
        if (await JobAsync(client, work) is HomeResultCited cited && model is not null)
        {
            var words = model.Words;
            CitedList.ItemsSource = cited.Groups.Select(group => new CitedGroup(group.Title, group.References
                .Select(reference => new CitedReference(reference.Title, reference.Item, group.App, words.Recopy, SettingsDeclaration.Text("reader-show"), SettingsDeclaration.Text("palette-actions-title"),
                    () => CitedMenu([reference.Item], words.ChosenReferences, reference.Item)))
                .ToArray(), words, () => CitedMenu(group.References.Select(row => row.Item).ToArray(), group.Title))).ToArray();
            CitedMessage.Text = cited.Message;
            CitedMessage.Visibility = cited.Groups.Length == 0 ? Visibility.Visible : Visibility.Collapsed;
            CitedScope.ItemsSource = cited.Scopes;
            CitedScope.SelectedIndex = 0;
            CitedScope.Visibility = cited.Scopes.Length > 1 ? Visibility.Visible : Visibility.Collapsed;
            if (CitedScope.SelectedItem is HomeCitedScope)
            {
                CitedStyle.Visibility = Visibility.Visible;
                await CitedBibliographyAsync(client);
            }
        }
    });

    private static string? StyleId(ComboBox combo) =>
        combo.SelectedItem is SettingsCatalogueOption { Id.Length: > 0 } option ? option.Id : null;

    private async void CitedSelectionChanged(object sender, SelectionChangedEventArgs args)
    {
        if (!busy)
            await RunAsync(CitedBibliographyAsync);
    }

    private async Task<HomeResultBibliography?> BibliographyAsync(PickerEngine client, ItemRef[]? items,
        string? style, StackPanel panel, string id)
    {
        panel.Visibility = Visibility.Collapsed;
        if (items is not { Length: > 0 } || model is null ||
            await JobAsync(client, new HomeWorkReviewBibliography(items, style)) is not HomeResultBibliography bibliography)
            return null;
        panel.Children.Clear();
        var heading = ReviewText(model.Words.Bibliography);
        AutomationProperties.SetHeadingLevel(heading, AutomationHeadingLevel.Level2);
        panel.Children.Add(heading);
        var list = ReviewText(bibliography.Text);
        AutomationProperties.SetAutomationId(list, id);
        panel.Children.Add(list);
        panel.Visibility = Visibility.Visible;
        return bibliography;
    }

    private async Task DocumentBibliographyAsync(PickerEngine client)
    {
        documentList = null;
        documentList = await BibliographyAsync(client, tools?.Items, StyleId(DocumentStyle),
            DocumentBibliography, "DocumentBibliographyText");
    }

    private async Task CitedBibliographyAsync(PickerEngine client)
    {
        if (model is null || CitedScope.SelectedItem is not HomeCitedScope scope) return;
        var panel = CitedBibliography;
        if (await BibliographyAsync(client, scope.Items, StyleId(CitedStyle), panel, "CitedBibliographyText")
            is not { } bibliography) return;
        var copy = new Button { Content = model.Words.CopyBibliography };
        copy.Click += (_, _) => CopyText(bibliography.Text, bibliography.Html, bibliography.Rtf);
        panel.Children.Add(copy);
        var selected = new DropDownButton { Content = model.Words.ExportReferences };
        selected.Flyout = CitedMenu(scope.Items, scope.Title);
        panel.Children.Add(selected);
    }

    private void CitedPreviewClicked(object sender, RoutedEventArgs args)
    {
        if (sender is Button { DataContext: CitedReference reference })
            OpenReferencePreview?.Invoke(reference.Item, BibFile);
    }

    private void ClearPreview()
    {
        previewRow?.ShowPreview(null);
        previewRow = null;
        inlinePreview = null;
        LibraryPreview.Content = AdditionsPreview.Content = null;
    }

    private async Task PreviewAsync(PickerEngine client, HomeOffer offer,
        string? recheck = null, FindingRow? row = null)
    {
        ClearPreview();
        var section = Navigation.SelectedItem;
        var result = await client.BibRunAsync(new HomeChangeOffered(offer), closing.Token);
        if (result is HomeChangeResultRefused refused)
            ShowProblem(refused.Message);
        if (result is not HomeChangeResultPreview preview || model is not { Words: var words })
            return;
        closing.Token.ThrowIfCancellationRequested();
        if (!ReferenceEquals(section, Navigation.SelectedItem))
            return;
        var changes = preview.Changes;
        var rows = new StackPanel { Spacing = DesignTokens.GapTight };
        var confirmed = changes.Presentation switch
        {
            ChangePresentation.Unchanged => null,
            ChangePresentation.Inline or ChangePresentation.Diff or ChangePresentation.Batch => preview.Apply,
        };
        rows.Children.Add(new ContentControl
        {
            Content = new ChangeReview(changes, words),
            ContentTemplate = (DataTemplate)Root.Resources["ChangeReview"],
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
        });
        if (changes.Presentation == ChangePresentation.Batch && confirmed is not null)
        {
            var review = ReferenceDialog(words.ReviewChanges, rows);
            review.PrimaryButtonText = changes.Apply;
            review.DefaultButton = changes.Destructive ? ContentDialogButton.Close : ContentDialogButton.Primary;
            review.Opened += (_, _) =>
            {
                string name = changes.Destructive ? "CloseButton" : "PrimaryButton";
                for (DependencyObject? node = rows; node is FrameworkElement part;
                     node = Microsoft.UI.Xaml.Media.VisualTreeHelper.GetParent(node))
                    if (part.FindName(name) is Button button && button.Focus(FocusState.Keyboard))
                        break;
            };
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
        cancel.Loaded += (_, _) =>
        {
            if (ReferenceEquals(inlinePreview, rows)) cancel.Focus(FocusState.Keyboard);
        };
    }

    private async Task ApplyAsync(PickerEngine client, HomeChange change, string? recheck = null)
    {
        var result = await client.BibRunAsync(change, closing.Token);
        ClearLibraryReport();
        if (result is HomeChangeResultRefused refused)
            ShowProblem(refused.Message);
        if (result is not HomeChangeResultApplied applied || model is null)
            return;
        receipt = applied.Undo is { } undo ? new BibliographyUndo(undo, recheck) : null;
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
                    if (await client.BibRunAsync(bib.Request, closing.Token) is HomeChangeResultRefused refused)
                    {
                        ShowProblem(refused.Message);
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
        DrawReport(await JobAsync(client, new HomeWorkCheckDocument(path)));
    }

    private void ClearLibraryReport()
    {
        ClearPreview();
        LibraryReport.Visibility = Visibility.Collapsed;
    }

    private void ReviewKeyDown(object sender, Microsoft.UI.Xaml.Input.KeyRoutedEventArgs args)
    {
        if (args.Key == VirtualKey.V && !busy && ReferenceEquals(Navigation.SelectedItem, LibraryItem)
            && PickerKeys.IsDown(VirtualKey.Control)
            && Microsoft.UI.Xaml.Input.FocusManager.GetFocusedElement(Navigation.XamlRoot) is not (TextBox or RichEditBox))
        {
            args.Handled = true;
            PasteIntake();
        }
        if (args.Key == VirtualKey.Escape && inlinePreview is not null && !busy)
        {
            ClearPreview();
            args.Handled = true;
        }
    }

    private static TextBlock ReviewText(string text) =>
        new() { Text = text, TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true };

    private async void CitedCopyClicked(object sender, RoutedEventArgs args)
    {
        if (sender is not Button { DataContext: CitedReference reference })
            return;

        await RunAsync(client => CopyCitationAsync(client, [reference.Item], reference.App, CitedStatus));
        if (sender is Button { IsLoaded: true } button && ReferenceEquals(button.DataContext, reference))
            button.Focus(FocusState.Programmatic);
    }

    private async Task CopyCitationAsync(PickerEngine client, ItemRef[] items, string? app, TextBlock status)
    {
        if (await JobAsync(client, new HomeWorkCopyCitation(items, app)) is not HomeResultCopied copied)
            return;

        if (CopyText(copied.Text, copied.Html, copied.Rtf))
            status.Text = copied.Message;
    }

    private bool CopyText(string text, string? html, string? rtf)
    {
        try
        {
            var data = new DataPackage();
            data.SetText(text);
            if (html is not null)
                data.SetHtmlFormat(HtmlFormatHelper.CreateHtmlFormat(html));
            if (rtf is not null)
                data.SetRtf(rtf);
            Clipboard.SetContent(data);
            Clipboard.Flush();
            return true;
        }
        catch (COMException)
        {
            ShowProblem(SettingsDeclaration.Text("requestFailed"));
            return false;
        }
    }

    private Task OpenReferenceAsync(ItemRef item) => RunAsync(async client =>
    {
        switch (await JobAsync(client, new HomeWorkOpenReference(item)))
        {
            case HomeResultRead reading: OpenReferencePreview?.Invoke(reading.Item, null); break;
            case HomeResultOpen reference: await OpenLinkAsync(reference.Uri); break;
        }
    });

    private MenuFlyout CitedMenu(ItemRef[] items, string title, ItemRef? reference = null)
    {
        var menu = new MenuFlyout();
        if (reference is not null)
        {
            var open = new MenuFlyoutItem { Text = model!.Words.OpenReference };
            open.Click += async (_, _) => await OpenReferenceAsync(reference);
            menu.Items.Add(open);
            menu.Items.Add(new MenuFlyoutSeparator());
        }
        var share = new MenuFlyoutItem { Text = model!.Words.Share };
        share.Click += (_, _) => SharePack(new HomePackSourceSelection(items), null, title, StyleId(CitedStyle));
        menu.Items.Add(share);
        AddExports(menu, model.Exports, items);
        return menu;
    }

    private void AddExports(MenuFlyout menu, HomeExport[] choices, ItemRef[]? items)
    {
        foreach (var choice in choices)
        {
            var item = new MenuFlyoutItem { Text = choice.Label };
            item.Click += (_, _) => DispatcherQueue.TryEnqueue(async () =>
                await SaveAsync(choice.File, choice.Label, path => items is null
                    ? new HomeWorkExportDocument(path, choice.Format, tools!.Path, StyleId(DocumentStyle))
                    : new HomeWorkExportReferences(path, choice.Format, items, StyleId(CitedStyle))));
            menu.Items.Add(item);
        }
    }

    private async Task SaveAsync(HomeSave file, string label, Func<string, HomeWork> request)
    {
        if (model is not { Words: var words } || busy || closing.IsCancellationRequested)
            return;
        try
        {
            if (LibraryFilePicker.SaveNew(this, file.Extension, label, file.Basename, label) is not { } path)
                return;
            await RunAsync(async client =>
            {
                if (await JobAsync(client, request(path)) is not HomeResultReport result)
                    return;
                var report = result.Report;
                SaveReceipt.Title = report.Message;
                SaveReceipt.Message = string.Join("\n", report.Findings.Select(row => row.Text));
                SaveReceipt.Severity = report.Saved is null ? InfoBarSeverity.Warning : InfoBarSeverity.Success;
                SaveReceipt.ActionButton = null;
                if (report.Saved is { } saved)
                {
                    var actions = new DropDownButton { Content = Path.GetFileName(saved) };
                    var menu = new MenuFlyout();
                    var open = new MenuFlyoutItem { Text = words.OpenDocument };
                    open.Click += async (_, _) => await OpenDocumentAsync(saved);
                    var reveal = new MenuFlyoutItem { Text = words.RevealFile };
                    reveal.Click += (_, _) => Reveal(saved);
                    menu.Items.Add(open);
                    menu.Items.Add(reveal);
                    actions.Flyout = menu;
                    SaveReceipt.ActionButton = actions;
                }
                SaveReceipt.IsOpen = true;
            });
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
        if (model is not null && (args.DataView.Contains(StandardDataFormats.StorageItems)
            || ReferenceEquals(Navigation.SelectedItem, LibraryItem) && args.DataView.Contains(StandardDataFormats.Text)))
            args.AcceptedOperation = DataPackageOperation.Copy;
    }

    private async void DocumentDropped(object sender, DragEventArgs args)
    {
        if (model is null)
            return;
        // The page at drop time decides, even when the provider responds later.
        var place = ReferenceEquals(Navigation.SelectedItem, LibraryItem) ? DropPlace.Library : DropPlace.Window;
        if (!args.DataView.Contains(StandardDataFormats.StorageItems))
        {
            if (place == DropPlace.Library && await DroppedPaths.ReadTextAsync(args) is { Length: > 0 } text
                && !closing.IsCancellationRequested)
                await QueueFilesAsync(client => IntakeReviewAsync(client, [], text));
            return;
        }
        var paths = await DroppedPaths.ReadAsync(args);
        if (closing.IsCancellationRequested || paths is { Length: 0 })
            return;
        if (paths is null)
        {
            ShowProblem(SettingsDeclaration.Text("requestFailed"));
            return;
        }
        await QueueFilesAsync(async client =>
        {
            switch (await DroppedPaths.UseAsync(client, place, paths, closing.Token))
            {
                case DroppedFilesImport import:
                    await IntakeReviewAsync(client, import.Paths, "");
                    break;
                case DroppedFilesOpenDocument document:
                    await OpenPathAsync(client, document.Path);
                    break;
                case DroppedFilesLookUpPdf pdf:
                    LookUpPdf?.Invoke(pdf.Path);
                    break;
                case DroppedFilesRefused refused:
                    ShowProblem(refused.Text);
                    break;
            }
        });
    }

    internal void OpenDocument(string path) => _ = QueueFilesAsync(client => OpenPathAsync(client, path));

    internal void OpenManuscript(PickerLaunch request) =>
        _ = QueueFilesAsync(client => request.IsDocument(model!.DocumentExtensions)
            ? OpenPathAsync(client, request.Target) : Task.CompletedTask);

    // Open with may arrive before Navigation loads or while a prior document is being checked.
    private Task QueueFilesAsync(Func<PickerEngine, Task> operation)
    {
        pendingFiles.Enqueue(operation);
        return model is not null && !busy ? RunAsync(pendingFiles.Dequeue()) : Task.CompletedTask;
    }

    private Task OpenPathAsync(string path) => RunAsync(client => OpenPathAsync(client, path));

    private async Task OpenPathAsync(PickerEngine client, string path) =>
        DrawReport(await JobAsync(client, new HomeWorkOpenDocument(path)));

    private void ClearFindings()
    {
        ClearPreview();
        Findings.ItemsSource = null;
        tools = null;
        documentList = null;
        ReviewControls.Children.Clear();
        DocumentStyle.Visibility = DocumentBibliography.Visibility = Visibility.Collapsed;
        DocumentActions.SecondaryCommands.Clear();
        SaveReceipt.IsOpen = false;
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
        DocumentActions.PrimaryCommands.Clear();
        foreach (var action in opened.Actions)
        {
            var button = new AppBarButton { Label = action.Label, Icon = action.Target switch
            {
                HomeTargetCheckDocument => new SymbolIcon(Symbol.Find),
                HomeTargetOpenDocument => new SymbolIcon(Symbol.OpenFile),
                HomeTargetReveal => new SymbolIcon(Symbol.Folder),
                _ => null,
            } };
            BindAction(button, action);
            DocumentActions.PrimaryCommands.Add(button);
        }
        HomeDocumentName.Text = opened.Name;
        DocumentItem.Visibility = Visibility.Visible;
        ToolTipService.SetToolTip(DocumentItem, opened.Name);
        Navigation.SelectedItem = DocumentItem;
        RefreshControls();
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
        LibraryStatus.Text = CitedStatus.Text = "";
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
                else if (model is not null && pendingFiles.TryDequeue(out var files))
                    _ = RunAsync(files);
                else if (pendingSearch is { } text)
                    _ = SearchLibraryAsync(text);
            }
        }
    }

    private async Task<HomeResult?> JobAsync(PickerEngine client, HomeWork work, string? libraryFile = null)
    {
        var token = closing.Token;
        using var cancel = new CancellationTokenSource();
        cancelJob = cancel;
        if (work is HomeWorkCheckDocument or HomeWorkCheckDocumentLocal or HomeWorkUndoRename)
            ClearFindings();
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
        // The new report takes the place of the one its action came from.
        if (work is HomeWorkOffered && job.Result is HomeResultReport) ClearFindings();
        if (job.Result is HomeResultReport { Report.Tools: { } checkedTools })
        {
            tools = checkedTools;
            if (work is HomeWorkOpenDocument) LibraryFilePicker.RememberDocument(tools.Path);
            if (tools.Items.Length > 0)
                await DocumentBibliographyAsync(client);
        }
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
        if (report.Tools is { } controls)
        {
            if (controls.Pack is { } source)
            {
                var share = new AppBarButton { Label = words.Share, Icon = new SymbolIcon(Symbol.Share) };
                share.Click += (_, _) => SharePack(source, null, Path.GetFileName(controls.Path), StyleId(DocumentStyle));
                DocumentActions.SecondaryCommands.Add(share);
            }
            if (controls.Exports.Length > 0)
            {
                DocumentStyle.Visibility = Visibility.Visible;
                var menu = new MenuFlyout();
                AddExports(menu, controls.Exports, null);
                DocumentActions.SecondaryCommands.Add(new AppBarButton { Label = words.ExportReferences, Flyout = menu });
            }
            if (controls.Finish is { } file)
            {
                var finish = new AppBarButton { Label = words.FinishDocument };
                finish.Click += async (_, _) => await SaveAsync(file, words.FinishDocument,
                    path => new HomeWorkFinishDocument(path, controls.Path, StyleId(DocumentStyle)));
                DocumentActions.SecondaryCommands.Add(finish);
            }
        }
        ReportMessage.Text = report.Tools is { } checkedTools ? $"{report.Message} · {checkedTools.Summary}" : report.Message;
        ReportNote.Text = report.Note ?? "";
        ReportNote.Visibility = report.Note is null ? Visibility.Collapsed : Visibility.Visible;
        ShowEvidence(report, null);
        Citations.Children.Clear();
        foreach (var action in report.Actions ?? [])
        {
            var button = new Button { Content = action.Label };
            BindAction(button, action);
            Citations.Children.Add(button);
        }
        if (report.Citations is { Length: > 0 } citations)
        {
            var title = ReviewText(words.Citations);
            AutomationProperties.SetHeadingLevel(title, AutomationHeadingLevel.Level2);
            Citations.Children.Add(title);
            foreach (var citation in citations)
            {
                var row = ReviewText(string.Join("\n", new[] { citation.Text }.Concat(citation.Works ?? []).Append(citation.Place)));
                AutomationProperties.SetAutomationId(row, "HomeCitation");
                Citations.Children.Add(row);
                if (citation.Items is [var single])
                {
                    var open = new Button { Content = words.OpenReference };
                    open.Click += async (_, _) => await OpenReferenceAsync(single);
                    Citations.Children.Add(open);
                }
                else if (citation.Items.Length > 1)
                {
                    var menu = new MenuFlyout();
                    foreach (var (item, index) in citation.Items.Select((item, index) => (item, index)))
                    {
                        var open = new MenuFlyoutItem { Text = citation.Works?.ElementAtOrDefault(index) ?? item.Key };
                        open.Click += async (_, _) => await OpenReferenceAsync(item);
                        menu.Items.Add(open);
                    }
                    Citations.Children.Add(new DropDownButton { Content = words.OpenReference, Flyout = menu });
                }
            }
        }
        ReviewAdditions.Tag = report.Batch;
        Additions.Visibility = Visibility.Collapsed;
        if (report.Batch is { Batch: { } additions } batch)
        {
            AdditionsFile.Text = additions.Name;
            ToolTipService.SetToolTip(AdditionsFile, additions.Path);
            AdditionsKeys.Text = additions.Entries;
            ReviewAdditions.Content = batch.Label;
            Describe(ReviewAdditions, batch);
            Additions.Visibility = Visibility.Visible;
        }
        if (report.Undo is { } undo)
        {
            receipt = new ManuscriptUndo(new HomeWorkUndoRename(undo.Path, undo.Token));
            ShowReceipt(undo.Text);
        }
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
        bool documents = ReferenceEquals(Navigation.SelectedItem, DocumentsItem);
        bool reading = ReferenceEquals(Navigation.SelectedItem, DocumentItem) && document is not null;
        DocumentItem.IsEnabled = document is not null && (!busy || reading);
        LibraryItem.IsEnabled = model is not null && (!busy || library);
        CitedItem.IsEnabled = model is not null && (!busy || cited);
        ChooseItem.IsEnabled = HomeChooseDocument.IsEnabled = RecentDocuments.IsEnabled = model is not null && !busy;
        DocumentsItem.IsEnabled = model is not null && (!busy || documents);
        LibraryHeader.Visibility = LibraryBrowser.Visibility = library ? Visibility.Visible : Visibility.Collapsed;
        LibraryDocuments.Visibility = documents ? Visibility.Visible : Visibility.Collapsed;
        LibraryScroll.Visibility = cited || documents ? Visibility.Visible : Visibility.Collapsed;
        LibrarySources.Visibility = library && librarySourceAvailable ? Visibility.Visible : Visibility.Collapsed;
        LibraryCommands.IsEnabled = LibraryInspector.IsEnabled = !busy;
        LibraryStatus.Visibility = LibraryStatus.Text.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        DocumentHeader.Visibility = reading ? Visibility.Visible : Visibility.Collapsed;
        Findings.Visibility = reading && Findings.ItemsSource is not null ? Visibility.Visible : Visibility.Collapsed;
        Findings.IsEnabled = !busy;
        foreach (var button in ReviewControls.Children.OfType<Button>())
            button.IsEnabled = tools?.Review.Primary.Kind != ReviewKind.Bibliography || documentList is not null;
        CitedHeader.Visibility = CitedContent.Visibility = cited ? Visibility.Visible : Visibility.Collapsed;
        LibraryScroll.IsEnabled = !cited || !busy;
        DocumentActions.IsEnabled = CitedScope.IsEnabled = CitedStyle.IsEnabled = CitedHistory.IsEnabled = CitedRefresh.IsEnabled = !busy;
        LibraryRefresh.IsEnabled = !busy;
        foreach (var control in LibraryActions.Children.OfType<Button>())
            control.IsEnabled = !busy;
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

public sealed record CitedGroup(string Title, CitedReference[] References, HomeWords Words, Func<MenuFlyout> CreateMenu)
{
    public MenuFlyout Commands => CreateMenu();
}

public sealed record CitedReference(string Title, ItemRef Item, string? App, string CopyLabel, string PreviewLabel, string ActionsLabel, Func<MenuFlyout> CreateMenu)
{
    public MenuFlyout Commands => CreateMenu();
}
