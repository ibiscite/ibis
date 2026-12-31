using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Windows.ApplicationModel.DataTransfer;
using Windows.Graphics;
using Windows.System;

namespace IbisPicker;

/// <summary>The Ibis window draws the shared Home model and runs its jobs on a window-owned engine connection.</summary>
public sealed partial class IbisWindow : Window
{
    private readonly CancellationTokenSource closing = new();
    private PickerEngine? engine;
    private HomeModel? model;
    private (Func<PickerEngine, Task> Run, HomeBasis? Basis)? pendingCommand;
    internal Action<ItemRef, string?>? OpenReferencePreview { get; set; }
    internal Action<string>? LookUpPdf { get; set; }
    internal Action? ShowSettings { get; set; }
    internal Action? StartReferences { get; set; }
    private readonly Queue<(Func<PickerEngine, Task> Run, HomeBasis? Basis)> pendingFiles = new();
    private HomeDocument? document;
    private HomeDocumentTools? tools;
    private HomeResultBibliography? documentList;
    private StackPanel? inlinePreview;
    private FindingRow? previewRow;
    private abstract record ChangeUndo;
    private sealed record ManuscriptUndo(HomeWorkUndoRename Request) : ChangeUndo;
    private sealed record BibliographyUndo(HomeChange Request, string Recheck) : ChangeUndo;
    private ChangeUndo? receipt;
    private bool busy;
    /// <summary>Something the person made is being written. Quit and closing the window wait for it.</summary>
    internal bool Saving { get; private set; }
    /// <summary>The last save didn't succeed, so what it held is only on screen.</summary>
    internal bool Unsaved { get; private set; }

    /// <summary>Brings an open form to the front, and says whether there is one.</summary>
    internal bool ShowForm()
    {
        if (Navigation.XamlRoot is not { } root ||
            !Microsoft.UI.Xaml.Media.VisualTreeHelper.GetOpenPopupsForXamlRoot(root).Any(popup => popup.Child is ContentDialog)) return false;
        AppWindow.Show();
        Activate();
        return true;
    }
    private bool canCancel;
    private CancellationTokenSource? cancelJob;

    internal IbisWindow()
    {
        InitializeComponent();
        SettingsDeclaration.Mirror(this);
        WindowChrome.Extend(this, WindowTitleBar, SettingsDeclaration.Text("app"));
        RetryButton.Content = SettingsDeclaration.Text("tryAgain");
        Navigation.Loaded += WindowLoaded;
        Root.PreviewKeyDown += ShortcutKeyDown;
        // Ctrl+comma. VirtualKey has no comma, and an accelerator with a key it lacks ends the app as the window shows.
        Root.KeyDown += (_, args) =>
        {
            if ((int)args.Key != 0xBC || !PickerKeys.IsDown(VirtualKey.Control) || PickerKeys.IsDown(VirtualKey.Shift)
                || PickerKeys.IsDown(VirtualKey.Menu))
                return;
            args.Handled = true;
            if (!args.KeyStatus.WasKeyDown)
                ShowSettings?.Invoke();
        };
        Navigation.SelectionChanged += NavigationSelectionChanged;
        Notices.PointerEntered += (_, _) => readingNotice = true;
        Notices.PointerExited += (_, _) => readingNotice = false;
        LibraryCommands.Closed += (_, _) =>
        {
            DrawSelection();
            RefreshControls();
        };
        AppWindow.Closing += (_, args) => args.Cancel = Saving || OpenForms.Hold(this);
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
        if (Navigation.SettingsItem is NavigationViewItem settings)
            settings.SelectsOnInvoked = false;
        SizeOnOpen();
        await LoadAsync();
    }

    private Task LoadAsync() => RunAsync(async client =>
    {
        var loaded = await client.HomeModelAsync(new(client.InterfaceLanguage), closing.Token);
        closing.Token.ThrowIfCancellationRequested();
        model = loaded;
        DocumentsItem.Content = DocumentsTitle.Text = SettingsDeclaration.Text("home-documents");
        ChooseItem.Content = HomeChooseDocument.Content = SettingsDeclaration.Text("home-choose-document");
        DropHint.Text = SettingsDeclaration.Text("home-drop-document");
        CancelButton.Content = SettingsDeclaration.Text("home-cancel");
        LibraryItem.Content = LibraryTitle.Text = loaded.Sections.First(row => row.Section == HomeSection.Library).Title;
        DocumentItem.Content = loaded.Sections.First(row => row.Section == HomeSection.ThisDocument).Title;
        DocumentShare.Label = SettingsDeclaration.Text("home-share-action");
        AutomationProperties.SetName(DocumentStyle, SettingsDeclaration.Text("home-citation-style"));
        DocumentStyle.DisplayMemberPath = nameof(SettingsCatalogueOption.Label);
        DocumentStyle.ItemsSource = StyleChoices(loaded);
        DocumentStyle.SelectedIndex = 0;
        DocumentStyle.SelectionChanged += async (_, _) =>
        {
            if (!busy) await RunAsync(DocumentBibliographyAsync);
        };
        UndoChange.Content = SettingsDeclaration.Text("picker-undo");
        Navigation.SelectedItem = LibraryItem;
        await ReadLibraryAsync(client);
    });

    private static SettingsCatalogueOption[] StyleChoices(HomeModel loaded) =>
        loaded.Styles.Prepend(new("", SettingsDeclaration.Text("settings-format-default"))).ToArray();

    private async void RetryClicked(object sender, RoutedEventArgs args)
    {
        Problem.IsOpen = false;
        if (model is null) await LoadAsync();
        else await RunAsync(ReadLibraryAsync);
    }

    private async void ChooseDocumentClicked(object sender, RoutedEventArgs args) => await ChooseDocumentAsync();

    private async void NavigationItemInvoked(NavigationView sender, NavigationViewItemInvokedEventArgs args)
    {
        if (args.IsSettingsInvoked)
            ShowSettings?.Invoke();
        else if (args.InvokedItemContainer == ChooseItem)
            await ChooseDocumentAsync();
    }

    private async void NavigationSelectionChanged(NavigationView sender, NavigationViewSelectionChangedEventArgs args)
    {
        ClearPreview();
        ClearNotices();
        RefreshControls();
        if (model is null || busy)
            return;
        if (ReferenceEquals(args.SelectedItem, LibraryItem))
            await RunAsync(ReadLibraryAsync);
        else if (ReferenceEquals(args.SelectedItem, DocumentsItem))
            await RunAsync(_ => ReadRecentDocumentsAsync());
    }

    private static string? StyleId(ComboBox combo) =>
        combo.SelectedItem is SettingsCatalogueOption { Id.Length: > 0 } option ? option.Id : null;

    private async Task<HomeResultBibliography?> BibliographyAsync(PickerEngine client, ItemRef[]? items,
        string? style, StackPanel panel, string id)
    {
        panel.Visibility = Visibility.Collapsed;
        if (items is not { Length: > 0 } || model is null ||
            await JobAsync(client, new HomeWorkReviewBibliography(items, style), basis: tools?.Basis) is not HomeResultBibliography bibliography)
            return null;
        panel.Children.Clear();
        var heading = ReviewText(SettingsDeclaration.Text("settings-project-bibliography"));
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
        var source = libraryGeneration;
        var result = await client.BibRunAsync(new HomeChangeOffered(offer), closing.Token);
        if (source != libraryGeneration) return;
        if (result is HomeChangeResultRefused refused)
            ShowProblem(refused.Message);
        if (result is not HomeChangeResultPreview preview || model is null)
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
            Content = new ChangeReview(changes),
            ContentTemplate = (DataTemplate)Root.Resources["ChangeReview"],
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
        });
        if (changes.Presentation == ChangePresentation.Batch && confirmed is not null)
        {
            var review = ReferenceDialog(SettingsDeclaration.Text("home-review-changes"), rows);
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
            if (await review.ShowAsync() == ContentDialogResult.Primary && !closing.IsCancellationRequested && source == libraryGeneration)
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
        var cancel = new Button { Content = SettingsDeclaration.Text(confirmed is null ? "onboarding-card-close" : "home-cancel") };
        cancel.Click += (_, _) =>
        {
            if (!ReferenceEquals(inlinePreview, rows)) return;
            ClearPreview();
            ReadSaved();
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
        var source = libraryGeneration;
        var result = await HoldOpenAsync(client.BibRunAsync(change, closing.Token), answer => answer is HomeChangeResultApplied);
        if (recheck is null && source != libraryGeneration) return;
        ClearLibraryReport();
        if (result is HomeChangeResultRefused refused)
            ShowProblem(refused.Message);
        if (result is not HomeChangeResultApplied applied || model is null)
            return;
        var message = $"{SettingsDeclaration.Text("home-applied")} {applied.Changes.Summary}";
        if (recheck is null)
        {
            await ReadLibraryAsync(client);
            if (source != libraryGeneration) return;
            var offer = libraryView?.Undo;
            ShowLibraryStatus(message, applied.Undo is HomeChangeUndo correction && offer?.Change == correction.Token ? offer : null, file: applied.Changes.File);
            return;
        }
        receipt = applied.Undo is { } undo ? new BibliographyUndo(undo, recheck) : null;
        ShowReceipt(message, applied.Changes.File);
        await RecheckAsync(client, recheck);
    }

    private DropDownButton FileActions(string path)
    {
        var menu = new MenuFlyout();
        var open = new MenuFlyoutItem { Text = SettingsDeclaration.Text("home-open-document") };
        open.Click += async (_, _) => await OpenDocumentAsync(path);
        var reveal = new MenuFlyoutItem { Text = SettingsDeclaration.Text("home-reveal-file") };
        reveal.Click += (_, _) => Reveal(path);
        menu.Items.Add(open);
        menu.Items.Add(reveal);
        return new DropDownButton { Content = Path.GetFileName(path), MaxWidth = 220, Flyout = menu };
    }

    private void ShowReceipt(string message, string? file = null)
    {
        ChangeReceipt.Content = file is null ? null : FileActions(file);
        ChangeReceipt.Message = message;
        UndoChange.Visibility = receipt is null ? Visibility.Collapsed : Visibility.Visible;
        Present(ChangeReceipt, 0);
    }

    private async void UndoChangeClicked(object sender, RoutedEventArgs args) => await UndoChangeAsync();

    private async Task UndoChangeAsync()
    {
        if (receipt is not { } undo)
            return;
        // The list may still be reading. The press waits for it.
        await QueueFilesAsync(async client =>
        {
            if (!ReferenceEquals(receipt, undo))
                return;
            ClearPreview();
            string? left = null;
            switch (undo)
            {
                case ManuscriptUndo manuscript:
                    if (await JobAsync(client, manuscript.Request) is not HomeResultReport report)
                        return;
                    DrawReport(report);
                    break;
                case BibliographyUndo bib:
                    var result = await HoldOpenAsync(client.BibRunAsync(bib.Request, closing.Token), answer => answer is HomeChangeResultUndone);
                    if (result is HomeChangeResultRefused refused)
                    {
                        ShowProblem(refused.Message);
                        return;
                    }
                    left = (result as HomeChangeResultUndone)?.Message;
                    ClearLibraryReport();
                    break;
            }
            receipt = null;
            ChangeReceipt.IsOpen = false;
            if (left is not null)
                ShowReceipt(left);
            if (undo is BibliographyUndo bibUndo) await RecheckAsync(client, bibUndo.Recheck);
        });
    }

    private async Task RecheckAsync(PickerEngine client, string path)
    {
        DrawReport(await JobAsync(client, new HomeWorkRecheckDocument(path)));
    }

    private void ClearLibraryReport()
    {
        ClearPreview();
        libraryReported = false;
        LibraryFindings.Children.Clear();
        if (libraryPane == LibraryPaneKind.Check) ShowLibraryPane(LibraryPaneKind.None);
    }

    /// <summary>What the keys do here, as saved in Settings.</summary>
    internal HomeShortcut[] Shortcuts
    {
        get;
        set
        {
            field = value;
            DrawSelection();
        }
    } = [];

    // Text keeps its own keys, so Select All, Undo and Paste stay with the list and the window.
    private void ShortcutKeyDown(object sender, Microsoft.UI.Xaml.Input.KeyRoutedEventArgs args)
    {
        if (PickerKeys.Pressed(args.Key, args.KeyStatus.ScanCode) is not { } pressed ||
            Shortcuts.FirstOrDefault(row => PickerKeys.Has(row.Keys, pressed)) is not { } shortcut)
            return;
        bool library = !busy && ReferenceEquals(Navigation.SelectedItem, LibraryItem);
        bool editing = Microsoft.UI.Xaml.Input.FocusManager.GetFocusedElement(Navigation.XamlRoot)
            is TextBox or RichEditBox or PasswordBox;
        Action? run = shortcut.Command switch
        {
            HomeCommand.FindReferences when model is not null => FindInLibrary,
            HomeCommand.SelectAll when library && !editing => () => _ = SelectAllLibraryAsync(),
            HomeCommand.UndoChange when library && !editing && libraryView?.Undo is { } undo =>
                () => _ = ChangeLibraryAsync(new HomeLibraryChangeUndo(undo.Change)),
            HomeCommand.PasteReferences when library && !editing => PasteIntake,
            HomeCommand.NewReference => AddReference,
            HomeCommand.ShowDetails when library && libraryPane != LibraryPaneKind.None => CloseLibraryPane,
            HomeCommand.ShowDetails when library && LibraryRows.SelectedItems.Count == 1 => OpenLibraryDetails,
            HomeCommand.RefreshLibrary when library => () => _ = RunAsync(ReadLibraryAsync),
            // The key's number is the page's place in the sidebar.
            HomeCommand.ShowPage => () => ShowPage(Array.FindIndex(shortcut.Keys, key => PickerKeys.Written(key) == pressed)),
            _ => null,
        };
        if (run is null)
            return;
        args.Handled = true;
        if (!args.KeyStatus.WasKeyDown)
            run();
    }

    private void FindInLibrary()
    {
        if (!ReferenceEquals(Navigation.SelectedItem, LibraryItem))
        {
            if (busy || Saving || Unsaved || OpenForms.Hold(this)) return;
            Navigation.SelectedItem = LibraryItem;
        }
        // Compact navigation covers the search until its pane closes.
        if (Navigation.DisplayMode != NavigationViewDisplayMode.Expanded)
            Navigation.IsPaneOpen = false;
        DispatcherQueue.TryEnqueue(() =>
        {
            if (!closing.IsCancellationRequested && ReferenceEquals(Navigation.SelectedItem, LibraryItem))
                LibrarySearch.Focus(FocusState.Keyboard);
        });
    }

    private void ShowPage(int index)
    {
        if (model?.Sections.ElementAtOrDefault(index) is not { } row)
            return;
        if (row.Section == HomeSection.Library)
            Navigation.SelectedItem = LibraryItem;
        else if (document is not null)
            Navigation.SelectedItem = DocumentItem;
        else if (!busy)
            _ = ChooseDocumentAsync();
    }

    private void ReviewKeyDown(object sender, Microsoft.UI.Xaml.Input.KeyRoutedEventArgs args)
    {
        if (args.Key == VirtualKey.Escape && inlinePreview is not null && !busy)
        {
            ClearPreview();
            args.Handled = true;
        }
        else if (args.Key == VirtualKey.Escape && libraryPane != LibraryPaneKind.None && !busy
            && ReferenceEquals(Navigation.SelectedItem, LibraryItem))
        {
            CloseLibraryPane();
            args.Handled = true;
        }
    }

    private static TextBlock ReviewText(string text) =>
        new() { Text = text, TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true };

    private async Task CopyCitationAsync(PickerEngine client, ItemRef[] items, string? app)
    {
        if (await JobAsync(client, new HomeWorkCopyCitation(items, app)) is not HomeResultCopied copied)
            return;

        if (CopyText(copied.Text, copied.Html, copied.Rtf))
            ShowLibraryStatus(copied.Message);
    }

    private bool CopyText(string text, string? html, string? rtf)
    {
        if (Copying.Put(text, html, rtf))
            return true;
        ShowProblem(SettingsDeclaration.Text("requestFailed"));
        return false;
    }

    private Task OpenReferenceAsync(ItemRef item) => RunAsync(client => OpenReferenceAsync(client, item));

    private async Task OpenReferenceAsync(PickerEngine client, ItemRef item)
    {
        switch (await JobAsync(client, new HomeWorkOpenReference(item)))
        {
            case HomeResultRead reading: OpenReferencePreview?.Invoke(reading.Item, null); break;
            case HomeResultOpen reference: await OpenLinkAsync(reference.Uri); break;
        }
    }

    private void AddExports(IList<MenuFlyoutItemBase> menu, HomeExport[] choices, ItemRef[]? items)
    {
        var query = items is null ? null : libraryQuery;
        foreach (var choice in choices)
        {
            var item = new MenuFlyoutItem { Text = choice.Label };
            item.Click += (_, _) => DispatcherQueue.TryEnqueue(async () =>
                await WhenFreeAsync(() => SaveAsync(choice.File, choice.Label, (path, replace) => items is null
                    ? new HomeWorkExportDocument(path, choice.Format, tools!.Path, Replace: replace, Style: StyleId(DocumentStyle))
                    : new HomeWorkExportReferences(path, choice.Format, items, Replace: replace, Style: libraryStyle,
                        View: items.Length == 0 ? query : null)), query, items is { Length: 0 }));
            menu.Add(item);
        }
    }

    private async Task SaveAsync(HomeSave file, string label, Func<string, bool, HomeWork> request)
    {
        var basis = PressBasis;
        if (model is null || busy || closing.IsCancellationRequested)
            return;
        try
        {
            if (LibraryFilePicker.SaveExport(this, file, label) is not { } destination)
                return;
            await RunAsync(async client =>
            {
                await client.EnsureSubscribedAsync(closing.Token);
                if (destination.Confirm(closing.Token) is not { } target)
                    return;
                if (await JobAsync(client, request(target.Path, target.Replace)) is not HomeResultReport result)
                    return;
                var report = result.Report;
                bool warning = report.Saved is null || report.Findings.Length > 0;
                SaveReceipt.Title = report.Message;
                SaveReceipt.Message = string.Join("\n", report.Findings.Select(row => row.Text));
                SaveReceipt.Severity = warning ? InfoBarSeverity.Warning : InfoBarSeverity.Success;
                SaveReceipt.ActionButton = report.Saved is { } saved ? FileActions(saved) : null;
                Present(SaveReceipt, warning ? 0 : 3);
            }, basis: basis);
        }
        catch (Exception error) when (PickerWindow.IsShellError(error))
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
            if (LibraryFilePicker.Pick(this, loaded.DocumentExtensions, null, button: SettingsDeclaration.Text("home-open-document")) is { } file)
                await OpenPathAsync(file);
        }
        catch (Exception error) when (PickerWindow.IsShellError(error))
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
        var basis = PageBasis;
        // The container can be recycled while the provider supplies the files. The whole window takes
        // the drop, so the row is the one under the pointer and never the event's own source.
        var row = place == DropPlace.Library
            ? Microsoft.UI.Xaml.Media.VisualTreeHelper.FindElementsInHostCoordinates(args.GetPosition(null), LibraryRows)
                .Select(LibraryHit).FirstOrDefault(hit => hit is not null)?.Entry.Row
            : null;
        var (paths, text) = await DroppedPaths.ReadAsync(args, allowText: place == DropPlace.Library);
        if (closing.IsCancellationRequested)
            return;
        if (paths is { Length: 0 })
        {
            if (text is { Length: > 0 })
                await QueueFilesAsync(client => AddAsync(client, [], text), basis);
            return;
        }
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
                    if (row is { CanAttach: true } && import.Paths is [var path]
                        && string.Equals(Path.GetExtension(path), ".pdf", StringComparison.OrdinalIgnoreCase))
                        await ApplyLibraryChangeAsync(client, Attachment(row, path));
                    else
                        await AddAsync(client, import.Paths, "", dropped: true);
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
        }, basis);
    }

    // The picker asks for a full check. Let Home validate the choice before changing the page.
    internal void CheckDocument(string path) => _ = QueueFilesAsync(async client =>
    {
        if (await JobAsync(client, new HomeWorkChooseDocument(path)) is not HomeResultDocument chosen)
            return;
        ShowOpenedDocument(chosen.Document);
        DrawReport(await JobAsync(client, new HomeWorkCheckDocument(chosen.Document.Path)));
    });

    internal void OpenDocument(string path) => _ = QueueFilesAsync(client => OpenPathAsync(client, path));

    internal void OpenManuscript(PickerLaunch request) =>
        _ = QueueFilesAsync(client => request.IsDocument(model!.DocumentExtensions)
            ? OpenPathAsync(client, request.Target) : Task.CompletedTask);

    // Open with may arrive before Navigation loads or while a prior document is being checked.
    private Task QueueFilesAsync(Func<PickerEngine, Task> operation, HomeBasis? basis = null)
    {
        pendingFiles.Enqueue((operation, basis ?? PressBasis));
        return model is not null && !busy ? RunNextFilesAsync() : Task.CompletedTask;
    }

    private Task RunNextFilesAsync()
    {
        var (operation, basis) = pendingFiles.Dequeue();
        return RunAsync(operation, basis: basis);
    }

    // What the page was drawn from. A press takes it along and every job gives it back:
    // the engine refuses the job once another library or a newer check has taken its place.
    private HomeBasis? libraryBasis;
    private HomeBasis? PageBasis => ReferenceEquals(Navigation.SelectedItem, LibraryItem) ? libraryBasis : tools?.Basis;
    // Of a press that waited for the work before it, and of the work under way.
    private HomeBasis? waitedBasis, jobBasis;
    private HomeBasis? PressBasis => waitedBasis ?? PageBasis;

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
        if (document?.Path != opened.Path)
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
                HomeTargetWithFile => new SymbolIcon(Symbol.Find),
                HomeTargetOpenDocument => new SymbolIcon(Symbol.OpenFile),
                HomeTargetReveal => new SymbolIcon(Symbol.Folder),
                _ => null,
            },
                // Keep Check available when the other file actions move into More.
                DynamicOverflowOrder = action.Target is HomeTargetCheckDocument ? 2 : 1
            };
            BindAction(button, action);
            DocumentActions.PrimaryCommands.Add(button);
        }
        DocumentActions.PrimaryCommands.Add(DocumentShare);
        HomeDocumentName.Text = opened.Name;
        DocumentItem.Visibility = Visibility.Visible;
        ToolTipService.SetToolTip(DocumentItem, opened.Name);
        Navigation.SelectedItem = DocumentItem;
        RefreshControls();
    }

    private async Task OpenDocumentAsync(string path)
    {
        if (!await PickerWindow.LaunchAsync(path))
            ShowProblem(SettingsDeclaration.Text("requestFailed"));
    }

    private PickerEngine OpenEngine()
    {
        var client = SettingsDeclaration.OpenEngine();
        client.DocumentSaved += path => DispatcherQueue.TryEnqueue(() =>
        {
            if (client != engine) return;
            savedDocument = path;
            ReadSaved();
        });
        client.LibrarySaved += () => DispatcherQueue.TryEnqueue(() =>
        {
            if (client != engine) return;
            librarySaved = true;
            ReadSaved();
        });
        return client;
    }

    // The checked document was saved again. Its list is read again once nothing else runs.
    private string? savedDocument;
    // Something else wrote the list the Library page shows. Any reading of that page settles it.
    private bool librarySaved;
    // The list on screen is being read again. It stays there until the new one takes its place.
    private bool refreshing;

    private void ReadSaved()
    {
        if (librarySaved && !busy && inlinePreview is null && !closing.IsCancellationRequested &&
            ReferenceEquals(Navigation.SelectedItem, LibraryItem))
            _ = RunAsync(async client =>
            {
                double? place = FindScroll(LibraryRows)?.VerticalOffset;
                await ReadLibraryAsync(client);
                LibraryRows.UpdateLayout();
                FindScroll(LibraryRows)?.ChangeView(null, place, null, disableAnimation: true);
            }, reading: true);
        else ReadSavedDocument();
    }

    /// <summary>Asks nothing online, and leaves any other report or an open review alone.</summary>
    private void ReadSavedDocument()
    {
        if (savedDocument is not { } path || busy || inlinePreview is not null || closing.IsCancellationRequested) return;
        savedDocument = null;
        if (tools?.Path != path || document?.Path != path) return;
        refreshing = true;
        _ = RunAsync(async client =>
        {
            var scroll = FindScroll(Findings);
            double? place = scroll?.VerticalOffset;
            if (await JobAsync(client, new HomeWorkCheckDocumentLocal(path)) is not HomeResultReport { Report: var report })
                return;
            RefreshReport(report);
            Findings.UpdateLayout();
            scroll?.ChangeView(null, place, null, disableAnimation: true);
        }, reading: true);
    }

    private int jobs;
    private bool slow;

    // What is done in a moment shows no progress, so the page does not jump while someone types.
    private async void ShowSlowJob(int job)
    {
        await Task.Delay(400);
        if (!busy || sharing || refreshing || job != jobs || closing.IsCancellationRequested) return;
        slow = true;
        RefreshControls();
    }

    private async Task WhenFreeAsync(Func<Task> action, HomeLibraryQuery? query = null, bool wholeList = false,
        UndoOffer? receipt = null)
    {
        var basis = PageBasis;
        var source = libraryGeneration;
        while (busy && !closing.IsCancellationRequested) await Task.Delay(50);
        if (closing.IsCancellationRequested) return;
        if (source != libraryGeneration)
        {
            ShowProblem(SettingsDeclaration.Text("home-library-switched"));
            return;
        }
        if (query?.AllowsCommand(libraryQuery, receipt, libraryView?.Undo) == false) return;
        if (wholeList && libraryView?.Limit is { } limit)
        {
            ShowProblem(limit);
            return;
        }
        waitedBasis = basis;
        // It takes the basis along before it first waits.
        Task running;
        try { running = action(); }
        finally { waitedBasis = null; }
        await running;
    }

    /// <summary>Only a command replaces the last message. Reading the list can end after it, and leaves it.</summary>
    private async Task RunAsync(Func<PickerEngine, Task> operation, bool reading = false, HomeBasis? basis = null)
    {
        if (busy || closing.IsCancellationRequested)
            return;
        busy = true;
        jobBasis = basis ?? PressBasis;
        slow = false;
        ShowSlowJob(++jobs);
        JobStatus.Text = "";
        if (!reading && !Problem.IsOpen && !WarningOpen) ClearNotices();
        RefreshControls();
        try
        {
            engine ??= OpenEngine();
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
            busy = canCancel = refreshing = false;
            cancelJob = null;
            if (!closing.IsCancellationRequested)
            {
                RefreshControls();
                if (model is not null && pendingCommand is { } command)
                {
                    pendingCommand = null;
                    RunWhenReady(command.Run, command.Basis);
                }
                else if (model is not null && pendingFiles.Count > 0)
                    _ = RunNextFilesAsync();
                else if (pendingQuery is { } query)
                    _ = FilterLibraryAsync(query);
                else if (pendingSearch is { } text)
                    _ = SearchLibraryAsync(text);
                else ReadSaved();
            }
        }
    }

    private async Task<HomeResult?> JobAsync(PickerEngine client, HomeWork work, Action<HomeJobState>? preparing = null, HomeBasis? basis = null, bool fromLibrary = false)
    {
        var token = closing.Token;
        basis ??= jobBasis;
        using var cancel = new CancellationTokenSource();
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
            if (state.Running && state.Result is HomeResultCard) preparing?.Invoke(state);
            canCancel = state.Cancellable;
            RefreshControls();
        }
        async Task<HomeJobState> Run()
        {
            await client.EnsureSubscribedAsync(token);
            cancelJob = cancel;
            if (work is HomeWorkCheckDocument or HomeWorkRecheckDocument or HomeWorkUndoRename)
                ClearFindings();
            return await client.RunHomeAsync(work, basis, token, Draw, cancel.Token);
        }
        // The window's first request is part of the save: Quit and Close wait for both.
        var job = PickerEngine.Saves(work)
            ? await HoldOpenAsync(Run(), answer => answer.Result is not (null or HomeResultRecordProblems or HomeResultCard)) : await Run();
        cancelJob = null;
        Draw(job);
        if (job.Result is null)
            ShowProblem(job.Status);
        // The new report takes the place of the one its action came from.
        if (!fromLibrary && work is (HomeWorkOffered or HomeWorkAnswered) && job.Result is HomeResultReport) ClearFindings();
        if (job.Result is HomeResultReport { Report.Tools: { } checkedTools })
        {
            tools = checkedTools;
            if (work is HomeWorkOpenDocument) LibraryFilePicker.RememberDocument(tools.Path);
            // Also with nothing to list: the last list must go.
            await DocumentBibliographyAsync(client);
        }
        return job.Result;
    }

    private async Task<T> HoldOpenAsync<T>(Task<T> work, Func<T, bool> saved)
    {
        Saving = Unsaved = true;
        try
        {
            var answer = await work;
            Unsaved = !saved(answer);
            return answer;
        }
        finally { Saving = false; }
    }

    private void CancelClicked(object sender, RoutedEventArgs args)
    {
        cancelJob?.Cancel();
        CancelButton.IsEnabled = false;
    }

    private void DrawReport(HomeResult? result)
    {
        if (result is not HomeResultReport checkedDocument || model is null)
            return;
        ClearPreview();
        var report = checkedDocument.Report;
        shownReport = report;
        if (report.Tools is { } controls)
        {
            if (controls.Exports.Length > 0)
            {
                DocumentStyle.MaxWidth = 220 * textSize.TextScaleFactor;
                DocumentStyle.Visibility = Visibility.Visible;
                var menu = new MenuFlyout();
                AddExports(menu.Items, controls.Exports, null);
                DocumentActions.SecondaryCommands.Add(new AppBarButton { Label = SettingsDeclaration.Text("home-export-references"), Flyout = menu });
            }
            if (controls.Finish is { } file)
            {
                var finish = new AppBarButton { Label = SettingsDeclaration.Text("home-finish-document") };
                finish.Click += async (_, _) => await SaveAsync(file, SettingsDeclaration.Text("home-finish-document"),
                    (path, replace) => new HomeWorkFinishDocument(path, controls.Path, Replace: replace, Style: StyleId(DocumentStyle)));
                DocumentActions.SecondaryCommands.Add(finish);
            }
        }
        ReportMessage.Text = report.Tools is { } checkedTools ? $"{report.Message} · {checkedTools.Summary}" : report.Message;
        ReportNote.Text = report.Note ?? "";
        ReportNote.Visibility = report.Note is null ? Visibility.Collapsed : Visibility.Visible;
        ShowEvidence(report, null);
        Citations.Children.Clear();
        if (report.Form is { } form) DrawForm(form);
        if (report.Card is { } card) Citations.Children.Add(InlineCard(card));
        foreach (var action in report.Actions ?? [])
        {
            var button = new Button { Content = action.Label };
            BindAction(button, action);
            Citations.Children.Add(button);
        }
        if (report.Citations is { Length: > 0 } citations)
        {
            var title = ReviewText(SettingsDeclaration.Text("home-citations"));
            AutomationProperties.SetHeadingLevel(title, AutomationHeadingLevel.Level2);
            Citations.Children.Add(title);
            foreach (var citation in citations)
            {
                var lines = new[] { citation.Text }.Concat(citation.Works ?? []).Concat(citation.Revisions ?? []).Append(citation.Place);
                var row = ReviewText(string.Join("\n", lines));
                AutomationProperties.SetAutomationId(row, "HomeCitation");
                Citations.Children.Add(row);
                if (citation.Items is [var single])
                {
                    var open = new Button { Content = SettingsDeclaration.Text("home-open-reference") };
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
                    Citations.Children.Add(new DropDownButton { Content = SettingsDeclaration.Text("home-open-reference"), Flyout = menu });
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
            receipt = new ManuscriptUndo(new HomeWorkUndoRename(undo.Change));
            ShowReceipt(undo.Label);
        }
    }

    private int noticeVersion;
    private bool readingNotice;

    private bool WarningOpen => LibraryStatus.IsOpen && LibraryStatus.Severity == InfoBarSeverity.Warning
        || SaveReceipt.IsOpen && SaveReceipt.Severity != InfoBarSeverity.Success;

    private void ClearNotices()
    {
        ++noticeVersion;
        LibraryStatus.IsOpen = ChangeReceipt.IsOpen = SaveReceipt.IsOpen = ShareReceipt.IsOpen = Problem.IsOpen = false;
    }

    private async void Present(InfoBar bar, int seconds)
    {
        ClearNotices();
        int version = noticeVersion;
        bar.IsOpen = true;
        if (seconds == 0) return;
        for (int left = seconds * 4; left > 0;)
        {
            await Task.Delay(250);
            if (closing.IsCancellationRequested || version != noticeVersion || !bar.IsOpen) return;
            if (!readingNotice && bar.ActionButton is not { FocusState: not FocusState.Unfocused }) left--;
        }
        bar.IsOpen = false;
    }

    private void ShowLibraryStatus(string message, UndoOffer? undo = null, bool problem = false, string? file = null)
    {
        LibraryStatus.Content = file is null ? null : FileActions(file);
        LibraryStatus.Message = message;
        AutomationProperties.SetName(LibraryStatus, message);
        LibraryStatus.Severity = problem ? InfoBarSeverity.Warning : InfoBarSeverity.Success;
        LibraryStatus.ActionButton = null;
        if (undo is not null)
        {
            var button = new Button { Content = undo.Label };
            button.Click += async (_, _) => await ChangeLibraryAsync(new HomeLibraryChangeUndo(undo.Change));
            LibraryStatus.ActionButton = button;
        }
        Present(LibraryStatus, problem ? 0 : undo is null ? 3 : 6);
    }

    internal void ShowProblem(string text)
    {
        if (closing.IsCancellationRequested)
            return;
        Problem.Title = text;
        RetryButton.Visibility = model is null || ReferenceEquals(Navigation.SelectedItem, LibraryItem) ? Visibility.Visible : Visibility.Collapsed;
        if (model is not null) RetryButton.Content = SettingsDeclaration.Text("home-refresh");
        Present(Problem, 0);
    }

    private void RefreshControls()
    {
        bool library = ReferenceEquals(Navigation.SelectedItem, LibraryItem);
        bool documents = ReferenceEquals(Navigation.SelectedItem, DocumentsItem);
        bool reading = ReferenceEquals(Navigation.SelectedItem, DocumentItem) && document is not null;
        DocumentItem.IsEnabled = document is not null && (!busy || reading);
        LibraryItem.IsEnabled = model is not null && (!busy || library);
        ChooseItem.IsEnabled = HomeChooseDocument.IsEnabled = RecentDocuments.IsEnabled = model is not null && !busy;
        DocumentsItem.IsEnabled = model is not null && (!busy || documents);
        LibraryHeader.Visibility = LibraryBrowser.Visibility = library ? Visibility.Visible : Visibility.Collapsed;
        LibraryDocuments.Visibility = documents ? Visibility.Visible : Visibility.Collapsed;
        LibraryScroll.Visibility = documents ? Visibility.Visible : Visibility.Collapsed;
        LibraryInspector.IsEnabled = !busy;
        LibraryCommands.IsEnabled = !busy || LibraryCommands.IsOpen;
        RefreshLibraryShare();
        DocumentHeader.Visibility = reading ? Visibility.Visible : Visibility.Collapsed;
        Findings.Visibility = reading && Findings.ItemsSource is not null ? Visibility.Visible : Visibility.Collapsed;
        Findings.IsEnabled = !busy || refreshing;
        foreach (var button in ReviewControls.Children.OfType<Button>())
            button.IsEnabled = tools?.Review.Primary.Kind != ReviewKind.Bibliography || documentList is not null;
        DocumentShare.IsEnabled = tools?.Pack is not null;
        DocumentActions.IsEnabled = !busy || refreshing;
        Activity.Visibility = busy && slow ? Visibility.Visible : Visibility.Collapsed;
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
