using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using System.Collections.ObjectModel;
using Windows.System;

namespace IbisPicker;

public sealed record LibraryEntry(HomeLibraryRow Row)
{
    public int MetadataLines => Row.ShowKey ? 0 : 1;
    public Visibility MetadataVisibility => Row.Metadata.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
    public Visibility PdfVisibility => Row.HasPdf ? Visibility.Visible : Visibility.Collapsed;
    public string PdfLabel => SettingsDeclaration.Text("home-local-pdf");
    public string Metadata => Row.HasPdf ? string.Join(" · ", new[] { Row.Metadata, PdfLabel }.Where(s => s.Length > 0)) : Row.Metadata;
    public Visibility ReviewVisibility => Row.ToReview is null ? Visibility.Collapsed : Visibility.Visible;
    public string ReviewDetail => Row.ToReview?.Detail ?? "";
    public string KeepLabel => SettingsDeclaration.Text("aiKeep");
    public string RemoveLabel => SettingsDeclaration.Text("aiRemove");
}

public sealed partial class IbisWindow
{
    private HomeLibraryQuery libraryQuery = new(0, "");
    private HomeLibraryView? libraryView;
    private ObservableCollection<LibraryEntry> libraryEntries = [];
    private string? pendingSearch;
    private string fieldSearch = "";
    private HomeLibraryQuery? pendingQuery;
    private enum LibraryPaneKind { None, Reference, Check, Card }
    private LibraryPaneKind libraryPane;
    private string? libraryStyle;
    private bool drawingLibrary, loadingPage, libraryReported;
    private readonly Windows.UI.ViewManagement.UISettings textSize = new();
    // Larger text needs the width sooner.
    private bool NarrowLibrary => LibraryBrowser.ActualWidth < 680 * textSize.TextScaleFactor;
    private HomeLibraryRow[] SelectedRows => LibraryRows.SelectedItems.Cast<LibraryEntry>().Select(e => e.Row).ToArray();

    // The channel has two slots. Reserve one for foreground work and coalesce
    // inspector requests behind any page already in flight.
    private readonly SemaphoreSlim libraryRead = new(1, 1);

    private async Task ReadLibraryBrowseAsync(PickerEngine client, HomeLibraryQuery? query = null, bool retain = true, bool all = false, ItemRef[]? added = null)
    {
        var wanted = SelectedRows.Select(row => row.Item).ToArray();
        var before = libraryQuery;
        var request = query ?? before;
        if (all) request = request with { Selected = null };
        var sourceGeneration = libraryGeneration;
        var view = await client.HomeBrowseAsync(new(client.InterfaceLanguage, request, all,
            added ?? (retain ? wanted : [])), closing.Token);
        if (sourceGeneration != libraryGeneration) return;
        var entries = new ObservableCollection<LibraryEntry>(view.Rows.Select(row => new LibraryEntry(row)));
        while (view.Positions.Length > 0 && (ulong)entries.Count <= view.Positions[^1])
            if (!await AppendPageAsync(client, view, entries)) break;
        if (sourceGeneration != libraryGeneration) return;
        // Select All needs no page: its answer holds every row it chose, from one reading.
        // A click while this was read is newer: it stays, also over Select All.
        if (!before.IsCurrent(libraryQuery))
        {
            if (!all) await ReadLibraryBrowseAsync(client, query, retain);
            return;
        }

        closing.Token.ThrowIfCancellationRequested();
        if (view.Positions.Any(i => i >= (ulong)entries.Count) ||
            !view.Positions.Select(i => entries[(int)i].Row.Item).SequenceEqual(view.Selection))
        {
            ShowProblem(SettingsDeclaration.Text("requestFailed"));
            return;
        }
        // A review waits for its answer, whatever the list shows.
        if (libraryPane == LibraryPaneKind.Reference ? view.Selected is null : !retain && inlinePreview is null) libraryPane = LibraryPaneKind.None;
        libraryView = view;
        libraryQuery = view.Query;
        drawingLibrary = true;
        libraryEntries = entries;
        LibraryRows.ItemsSource = entries;
        foreach (var index in view.Positions)
            LibraryRows.SelectedItems.Add(entries[(int)index]);
        drawingLibrary = false;
        if (LibraryRows.SelectedItem is { } item) LibraryRows.ScrollIntoView(item);
        else if (!retain && entries.Count > 0) LibraryRows.ScrollIntoView(entries[0]);
        // Typed words stay: the field changes only when something else changed the search.
        if (pendingSearch is null && fieldSearch != libraryQuery.Query)
            LibrarySearch.Text = fieldSearch = libraryQuery.Query;
        DrawLibraryMenus(view);
        DrawSelection();
        DrawLibraryDetails(view.Selected, view.AttachPdf);
    }

    private async Task<bool> AppendPageAsync(PickerEngine client, HomeLibraryView view, ObservableCollection<LibraryEntry> entries)
    {
        var source = libraryGeneration;
        var query = view.Query with { Offset = (ulong)entries.Count };
        var page = await client.HomeBrowseAsync(new(client.InterfaceLanguage, query), closing.Token);
        closing.Token.ThrowIfCancellationRequested();
        if (source != libraryGeneration) return false;
        if (page.Query.Revision != view.Query.Revision)
        {
            if (ReferenceEquals(view, libraryView))
                _ = QueueFilesAsync(current => ReadLibraryBrowseAsync(current));
            return false;
        }
        // A matching revision pins the ordered result, including PDF matches.
        if (page.Query.Offset != (ulong)entries.Count) return false;
        foreach (var row in page.Rows) entries.Add(new(row));
        return page.Rows.Length > 0;
    }

    private async void LibraryRowChanging(ListViewBase sender, ContainerContentChangingEventArgs args)
    {
        if (args.InRecycleQueue || args.Item is not LibraryEntry entry) return;
        AutomationProperties.SetName(args.ItemContainer, entry.Row.Title);
        AutomationProperties.SetHelpText(args.ItemContainer, entry.Metadata);
        if (loadingPage || engine is not { } client || libraryView is not { } view ||
            (ulong)libraryEntries.Count >= view.Total || args.ItemIndex + 20 < libraryEntries.Count) return;
        loadingPage = true;
        try
        {
            await BackgroundReadAsync(view, async () =>
            {
                if (ReferenceEquals(view, libraryView))
                    await AppendPageAsync(client, view, libraryEntries);
            });
        }
        finally { loadingPage = false; }
    }

    private async Task BackgroundReadAsync(HomeLibraryView view, Func<Task> read)
    {
        try
        {
            await libraryRead.WaitAsync(closing.Token);
            try { await read(); }
            finally { libraryRead.Release(); }
        }
        catch (Exception error) when (PickerWindow.IsEngineError(error) || error is PickerRequestException)
        {
            if (ReferenceEquals(view, libraryView) && !closing.IsCancellationRequested)
                ShowProblem(SettingsDeclaration.Text("requestFailed"));
        }
    }

    private async void LibrarySelectionChanged(object sender, SelectionChangedEventArgs args)
    {
        if (drawingLibrary || libraryView is not { } view) return;
        var selected = LibraryRows.SelectedItems.Count == 1 ? (LibraryRows.SelectedItem as LibraryEntry)?.Row : null;
        var query = libraryQuery = libraryQuery with { Selected = selected?.Item };
        if (selected is null || libraryPane == LibraryPaneKind.Check) libraryPane = LibraryPaneKind.None;
        if (libraryPane == LibraryPaneKind.Reference) LibraryInspector.ChangeView(null, 0, null, true);
        DrawSelection();
        DrawLibraryDetails(null, view.AttachPdf);
        if (selected is null) return;
        // Let arrows and range selection settle. Only the inspector needs the unabridged record.
        await Task.Delay(100);
        await BackgroundReadAsync(view, async () =>
        {
            if (!ReferenceEquals(query, libraryQuery) || engine is not { } client) return;
            var result = await client.HomeBrowseAsync(new(client.InterfaceLanguage, query), closing.Token);
            if (ReferenceEquals(query, libraryQuery) && !closing.IsCancellationRequested)
                DrawLibraryDetails(result.Selected, result.AttachPdf);
        });
    }

    private async void LibrarySearchChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args)
    {
        if (args.Reason != AutoSuggestionBoxTextChangeReason.UserInput) return;
        var text = pendingSearch = sender.Text;
        await Task.Delay(150);
        if (text != pendingSearch) return;
        // The field can report the same words again. The list already answers them.
        if (!busy && text == libraryQuery.Query) pendingSearch = null;
        else await SearchLibraryAsync(text);
    }

    private Task SearchLibraryAsync(string text)
    {
        if (busy) return Task.CompletedTask;
        pendingSearch = null;
        fieldSearch = text;
        return FilterLibraryAsync(libraryQuery with { Query = text });
    }

    private Task FilterLibraryAsync(HomeLibraryQuery query)
    {
        if (busy)
        {
            pendingQuery = query;
            return Task.CompletedTask;
        }
        pendingQuery = null;
        return RunAsync(client => ReadLibraryBrowseAsync(client, query with { Selected = null }, retain: false), reading: true);
    }

    /// <summary>Opens the Library with one of its lists alone.</summary>
    internal void ShowLibraryList(HomeLibraryListId list)
    {
        // The first read of the window then asks for the list at once.
        if (model is null) libraryQuery = new(0, "", list);
        RunWhenReady(client => ShowLibraryListAsync(client, list));
    }

    private async Task ShowLibraryListAsync(PickerEngine client, HomeLibraryListId list)
    {
        pendingSearch = null;
        pendingQuery = null;
        Navigation.SelectedItem = LibraryItem;
        var source = libraryGeneration;
        await ReadOverviewAsync(client);
        if (source != libraryGeneration) return;
        await ReadLibraryBrowseAsync(client, new(0, "", list), retain: false);
    }

    /// <summary>A citation just went out, so the lists of cited references say so.</summary>
    internal void CitedChanged()
    {
        if (model is not null && ReferenceEquals(Navigation.SelectedItem, LibraryItem))
            _ = QueueFilesAsync(client => ReadLibraryBrowseAsync(client));
    }

    private async void LibraryClearFiltersClicked(object sender, RoutedEventArgs args) => await FilterLibraryAsync(new(0, ""));

    private Task SelectAllLibraryAsync() => libraryView is { CanSelectAll: true }
        ? RunAsync(client => ReadLibraryBrowseAsync(client, all: true)) : Task.CompletedTask;

    private void LibraryKeyDown(object sender, KeyRoutedEventArgs args)
    {
        // Suppress ListView's own page-only Select All when the binding was removed or moved.
        if (PickerKeys.Pressed(args.Key, args.KeyStatus.ScanCode) == "Control+a")
            args.Handled = true;
        else if (args.Key == VirtualKey.Escape && libraryPane == LibraryPaneKind.None && inlinePreview is null)
        {
            args.Handled = true;
            LibraryRows.SelectedItems.Clear();
        }
        else if (args.Key == VirtualKey.Enter && LibraryRows.SelectedItems.Count == 1 &&
            LibraryHit(args.OriginalSource as DependencyObject) is { } hit && hit.Container.IsSelected)
        {
            args.Handled = true;
            OpenLibraryDetails();
        }
    }

    private void LibraryRowTapped(object sender, DoubleTappedRoutedEventArgs args)
    {
        if (LibraryRows.SelectedItems.Count == 1 &&
            LibraryHit(args.OriginalSource as DependencyObject) is { } hit && hit.Container.IsSelected)
            OpenLibraryDetails();
    }

    private void LibraryDetailsClicked(object sender, RoutedEventArgs args)
    {
        if (libraryPane == LibraryPaneKind.None && LibraryRows.SelectedItems.Count == 1) OpenLibraryDetails();
        else CloseLibraryPane();
    }

    private void OpenLibraryDetails() => ShowLibraryPane(LibraryPaneKind.Reference);

    private void ShowLibraryPane(LibraryPaneKind pane)
    {
        bool changed = pane != libraryPane;
        libraryPane = pane;
        LayoutLibraryBrowser();
        DrawSelection();
        if (changed && pane != LibraryPaneKind.None)
        {
            LibraryInspector.ChangeView(null, 0, null, true);
            // When the inspector replaces the list, the keyboard must follow it.
            if (NarrowLibrary) LibraryBack.Focus(FocusState.Programmatic);
        }
    }

    private void LibraryPaneClosed(object sender, RoutedEventArgs args) => CloseLibraryPane();

    private void CloseLibraryPane()
    {
        ShowLibraryPane(LibraryPaneKind.None);
        LibraryRows.UpdateLayout();
        if (LibraryRows.Visibility == Visibility.Collapsed) LibrarySearch.Focus(FocusState.Programmatic);
        else if (LibraryRows.SelectedItem is { } item && LibraryRows.ContainerFromItem(item) is Control row) row.Focus(FocusState.Programmatic);
        else LibraryRows.Focus(FocusState.Programmatic);
    }

    private void LibrarySizeChanged(object sender, SizeChangedEventArgs args) => LayoutLibraryBrowser();

    private void LayoutLibraryBrowser()
    {
        bool open = libraryPane != LibraryPaneKind.None;
        bool alone = open && NarrowLibrary;
        // Capture focus before collapsing the list or swapping Close and Back.
        // Resizing must leave a search or an inspector editor uninterrupted.
        Button? restoreFocus = null;
        if (open && LibraryPane.Visibility == Visibility.Visible &&
            alone != (LibraryBack.Visibility == Visibility.Visible) && LibraryBrowser.XamlRoot is { } root)
        {
            for (var node = FocusManager.GetFocusedElement(root) as DependencyObject; node != null && node != LibraryBody;
                 node = Microsoft.UI.Xaml.Media.VisualTreeHelper.GetParent(node))
            {
                if (alone && (node == LibraryRows || node == LibraryEmpty || node == LibraryPaneClose))
                    restoreFocus = LibraryBack;
                else if (!alone && node == LibraryBack)
                    restoreFocus = LibraryPaneClose;
                if (restoreFocus != null) break;
            }
        }
        double width = LibraryBrowser.ActualWidth;
        // Give the command bar a finite width so its overflow menu can protect the search field.
        LibraryCommands.MaxWidth = Math.Max(48, width - LibraryHeader.ColumnDefinitions[0].MaxWidth
            - LibrarySearch.MinWidth - 2 * LibraryHeader.ColumnSpacing);
        bool empty = libraryView is { Total: 0 };
        LibraryPane.Visibility = open ? Visibility.Visible : Visibility.Collapsed;
        LibraryRows.Visibility = alone || empty ? Visibility.Collapsed : Visibility.Visible;
        LibraryEmpty.Visibility = !alone && empty ? Visibility.Visible : Visibility.Collapsed;
        LibraryBody.ColumnDefinitions[0].Width = new GridLength(alone ? 0 : 1, alone ? GridUnitType.Pixel : GridUnitType.Star);
        LibraryPaneColumn.Width = alone ? new GridLength(1, GridUnitType.Star) : new GridLength(open ? Math.Max(290, width * 0.38) : 0);
        LibraryPane.BorderThickness = new Thickness(alone ? 0 : 1, 0, 0, 0);
        LibraryPane.Margin = LibraryPane.Padding = new Thickness(alone ? 0 : DesignTokens.GapGroup, 0, 0, 0);
        LibraryBack.Visibility = alone ? Visibility.Visible : Visibility.Collapsed;
        LibraryPaneClose.Visibility = alone ? Visibility.Collapsed : Visibility.Visible;
        libraryDetails.Visibility = libraryPane == LibraryPaneKind.Reference ? Visibility.Visible : Visibility.Collapsed;
        LibraryCard.Visibility = libraryPane == LibraryPaneKind.Card ? Visibility.Visible : Visibility.Collapsed;
        LibraryReport.Visibility = libraryPane == LibraryPaneKind.Check ? Visibility.Visible : Visibility.Collapsed;
        LibraryPaneTitle.Text = libraryPane == LibraryPaneKind.Card ? "" : libraryPane == LibraryPaneKind.Check ? libraryReportTitle : libraryView is null ? "" : SettingsDeclaration.Text("home-local-details");
        restoreFocus?.Focus(FocusState.Programmatic);
    }

    /// <summary>What an ability shows, whichever it is.</summary>
    private Task ShowAbilityAsync(string id, params ItemRef[] items) => RunAsync(async client =>
    {
        var source = libraryGeneration;
        var answer = await JobAsync(client, new HomeWorkAbility(id, items));
        if (source != libraryGeneration) return;
        if (answer is HomeResultPage page)
        {
            LibraryCard.Content = InlineCard(page.Card);
            ShowLibraryPane(LibraryPaneKind.Card);
        }
        else await AnsweredAsync(client, answer);
    });

    private void DrawLibraryMenus(HomeLibraryView view)
    {
        var q = view.Query;
        LibrarySearch.PlaceholderText = SettingsDeclaration.Text("picker-search-label");
        AutomationProperties.SetName(LibrarySearch, SettingsDeclaration.Text("picker-search-label"));
        AutomationProperties.SetName(LibraryRows, LibraryTitle.Text);
        LibraryBack.Content = SettingsDeclaration.Text("home-local-back");
        var close = SettingsDeclaration.Text("onboarding-card-close");
        AutomationProperties.SetName(LibraryPaneClose, close);
        ToolTipService.SetToolTip(LibraryPaneClose, close);

        LibraryEmptyMessage.Text = view.Matches;
        LibraryClearFilters.Content = SettingsDeclaration.Text("home-local-clear-filters");
        LibraryClearFilters.Visibility = q is { Query: "", List: null, Source: null, Year: null, Pdf: null } ? Visibility.Collapsed : Visibility.Visible;

        var filters = new MenuFlyout();
        LibraryFilter.Label = SettingsDeclaration.Text("home-local-filter");
        LibraryFilter.Flyout = filters;
        void Filter<T>(string label, IEnumerable<(T Id, string Title)> choices, T selected,
            Func<T, HomeLibraryQuery> update)
        {
            var menu = new MenuFlyoutSubItem { Text = label };
            void Choice(T id, string title)
            {
                var entry = new ToggleMenuFlyoutItem { Text = title, IsChecked = EqualityComparer<T>.Default.Equals(id, selected) };
                entry.Click += async (_, _) => await FilterLibraryAsync(update(id));
                menu.Items.Add(entry);
            }
            Choice(default!, SettingsDeclaration.Text("home-local-all"));
            foreach (var (id, title) in choices) Choice(id, title);
            if (menu.Items.Count > 1 || selected is not null) filters.Items.Add(menu);
        }
        Filter<HomeLibraryListId?>(SettingsDeclaration.Text("home-local-show"), view.Lists.Select(list => ((HomeLibraryListId?)list.Id, $"{list.Title} ({list.Count})")),
            q.List, id => q with { List = id });
        if (view.Sources.Length > 1)
            Filter<string?>(SettingsDeclaration.Text("local-origin"), view.Sources.Select(s => ((string?)s.Id, s.Name)), q.Source, id => q with { Source = id });
        Filter<string?>(SettingsDeclaration.Text("home-local-year"), view.Years.Select(y => ((string?)y, y)), q.Year,
            id => q with { Year = id });
        if (view.KnowsPdfs)
            Filter<HomeLibraryPdf?>(SettingsDeclaration.Text("picker-row-files"), [(HomeLibraryPdf.With, SettingsDeclaration.Text("home-local-with-pdf")), (HomeLibraryPdf.Without, SettingsDeclaration.Text("home-local-without-pdf"))],
                q.Pdf, id => q with { Pdf = id });
        var sort = new MenuFlyoutSubItem { Text = SettingsDeclaration.Text("home-local-sort") };
        filters.Items.Add(sort);
        foreach (var row in view.Sorts)
        {
            var entry = new RadioMenuFlyoutItem { Text = row.Title, GroupName = "LibrarySort", IsChecked = view.Sort == row.Sort };
            entry.Click += async (_, _) => await RunAsync(client => ReadLibraryBrowseAsync(client, libraryQuery with { Sort = row.Sort }));
            sort.Items.Add(entry);
        }
        filters.Items.Add(new MenuFlyoutSeparator());
        filters.Items.Add(MenuItem(SettingsDeclaration.Text("home-local-clear-filters"), () => FilterLibraryAsync(new(0, ""))));
        var add = new MenuFlyout();
        LibraryAdd.Label = SettingsDeclaration.Text("verify-add");
        LibraryAdd.Flyout = add;
        if (view.CanAdd)
        {
            add.Items.Add(MenuItem(SettingsDeclaration.Text("home-add-reference"), AddRecordAsync));
            add.Items.Add(MenuItem(SettingsDeclaration.Text("home-paste-to-add"), () => { AddReference(); return Task.CompletedTask; }));
            add.Items.Add(MenuItem(SettingsDeclaration.Text("home-local-import"), () => ImportLibraryAsync(false)));
            add.Items.Add(MenuItem(SettingsDeclaration.Text("intake-folder"), () => ImportLibraryAsync(true)));
        }
        add.Items.Add(MenuItem(SettingsDeclaration.Text("home-start-references"), () => { StartReferences?.Invoke(); return Task.CompletedTask; }));
    }

    private static MenuFlyoutItem MenuItem(string label, Func<Task> action)
    {
        var item = new MenuFlyoutItem { Text = label };
        item.Click += async (_, _) => await action();
        return item;
    }

    /// <summary>The app a list was cited into, so a copy takes the shape it takes there.</summary>
    private string? ListApp => libraryView?.Lists.FirstOrDefault(list => Equals(list.Id, libraryQuery.List))?.App;

    // WinUI can keep the child's disabled state if it was set while its bar
    // was disabled. Apply the current list state again as the bar comes back.
    private void RefreshLibraryShare()
    {
        if (!busy) LibraryShare.IsEnabled = libraryView is { Total: > 0 };
    }

    private void DrawSelection()
    {
        if (libraryView is not { } view || model is not { } loaded) return;
        var rows = SelectedRows;
        var ids = rows.Select(row => row.Item).ToArray();
        var single = rows is [{ } one] ? one : null;
        var count = ids.Length == 0 ? view.Matches : view.SelectionLabel.Replace("%n", ids.Length.ToString());
        LibrarySummary.Text = string.Join(" · ", new[] { count, view.Scope, view.Note }.Where(part => !string.IsNullOrEmpty(part)));
        ToolTipService.SetToolTip(LibrarySummary, LibrarySummary.Text);

        LibraryShare.Label = SettingsDeclaration.Text("home-share-action");
        RefreshLibraryShare();
        LibraryCite.Label = SettingsDeclaration.Text("home-local-cite");
        LibraryDetails.Label = SettingsDeclaration.Text("home-local-details");
        LibraryCite.IsEnabled = ids.Length > 0;
        LibraryDetails.IsChecked = libraryPane == LibraryPaneKind.Reference;
        LibraryDetails.IsEnabled = single is not null;

        if (LibraryCommands.IsOpen) return;
        var query = libraryQuery;
        var more = LibraryCommands.SecondaryCommands;
        more.Clear();
        var exports = new MenuFlyout();
        AddExports(exports.Items, loaded.Exports, ids);
        var styles = new MenuFlyout();
        foreach (var style in StyleChoices(loaded))
        {
            var entry = new RadioMenuFlyoutItem { Text = style.Label, GroupName = "LibraryStyle", IsChecked = (libraryStyle ?? "") == style.Id };
            entry.Click += (_, _) => libraryStyle = style.Id.Length == 0 ? null : style.Id;
            styles.Items.Add(entry);
        }
        if (view.KeepAll is { } keepAll)
            Command("LibraryKeepAll", SettingsDeclaration.Text("aiKeepAll"), Symbol.Accept, () => ReviewAdditionAsync(keepAll));
        Command("LibraryOpen", SettingsDeclaration.Text("home-open-reference"), Symbol.OpenFile, () => OpenReferenceAsync(single!.Item)).IsEnabled = single is { CanOpen: true };
        Command("LibraryAttachPdf", view.AttachPdf, Symbol.Attach, () => AttachPdfAsync(single!, view.AttachPdf)).IsEnabled = single is { CanAttach: true };
        foreach (var ability in view.OnReferences)
            Command("LibraryAbility-" + ability.Id, ability.Title, Symbol.Add, () => ShowAbilityAsync(ability.Id, ids)).IsEnabled = ids.Length > 0;
        Command("LibrarySelectAll", SettingsDeclaration.Text("home-local-select-all"), Symbol.SelectAll, SelectAllLibraryAsync, Keys(HomeCommand.SelectAll)).IsEnabled = view.CanSelectAll;
        if (view.Undo is { } undo)
            Command("LibraryUndo", undo.Label, Symbol.Undo, () => ChangeLibraryAsync(new HomeLibraryChangeUndo(undo.Change)), Keys(HomeCommand.UndoChange), receipt: undo);
        more.Add(new AppBarSeparator());
        Command("LibraryBibliography", SettingsDeclaration.Text("session-copy"), Symbol.List, () => CopyBibliographyAsync(ids), list: true).IsEnabled = view.Total > 0;
        Menu("LibraryStyle", SettingsDeclaration.Text("home-citation-style"), styles);
        Menu("LibraryExport", SettingsDeclaration.Text("home-export-references"), exports).IsEnabled = view.Total > 0;
        more.Add(new AppBarSeparator());
        if (overview is { Actions.Length: > 0 } source)
        {
            foreach (var action in source.Actions)
            {
                var button = new AppBarButton { Label = action.Label };
                BindAction(button, action);
                more.Add(button);
            }
            if (libraryReported)
                Command("LibraryCheckResults", SettingsDeclaration.Text("home-check-results"), Symbol.Find, () =>
                {
                    ShowLibraryPane(LibraryPaneKind.Check);
                    return Task.CompletedTask;
                });
            more.Add(new AppBarButton { Label = source.Checked, IsEnabled = false });
        }
        foreach (var ability in view.Abilities)
            Command("LibraryAbility-" + ability.Id, ability.Title, Symbol.List, () => ShowAbilityAsync(ability.Id));
        Command("LibraryRefresh", SettingsDeclaration.Text("home-refresh"), Symbol.Refresh, () => RunAsync(ReadLibraryAsync), Keys(HomeCommand.RefreshLibrary));

        string Keys(HomeCommand command) => string.Join(", ",
            Shortcuts.Where(row => row.Command == command).SelectMany(row => row.Keys).Select(PickerKeys.Shown));

        AppBarButton Command(string id, string label, Symbol symbol, Func<Task> action, string keys = "", bool list = false,
            UndoOffer? receipt = null)
        {
            var button = new AppBarButton { Label = label, Icon = new SymbolIcon(symbol), KeyboardAcceleratorTextOverride = keys };
            AutomationProperties.SetAutomationId(button, id);
            button.Click += async (_, _) => await WhenFreeAsync(action, query, list && ids.Length == 0, receipt);
            more.Add(button);
            return button;
        }

        AppBarButton Menu(string id, string label, MenuFlyout menu)
        {
            var button = new AppBarButton { Label = label, Flyout = menu };
            AutomationProperties.SetAutomationId(button, id);
            more.Add(button);
            return button;
        }
    }

    private async void LibraryCiteClicked(object sender, RoutedEventArgs args) => await CopySelectedAsync();

    private Task CopySelectedAsync()
    {
        var ids = SelectedRows.Select(row => row.Item).ToArray();
        return ids.Length == 0 ? Task.CompletedTask : RunAsync(client => CopyCitationAsync(client, ids, ListApp));
    }

    private Task CopyBibliographyAsync(ItemRef[] items) => RunAsync(async client =>
    {
        var source = libraryGeneration;
        if (await JobAsync(client, new HomeWorkReviewBibliography(items, libraryStyle, items.Length == 0 ? libraryQuery : null)) is HomeResultBibliography list &&
            source == libraryGeneration && CopyText(list.Text, list.Html, list.Rtf))
            ShowLibraryStatus(SettingsDeclaration.Text("bibliographyCopied"));
    });

    private async void LibraryShareClicked(object sender, RoutedEventArgs args)
    {
        var ids = SelectedRows.Select(row => row.Item).ToArray();
        await WhenFreeAsync(() => ShareLibrary(ids), libraryQuery, ids.Length == 0);
    }

    private Task ShareLibrary(ItemRef[] items)
    {
        HomePackSource source = items.Length == 0
            ? new HomePackSourceShown(libraryQuery)
            : new HomePackSourceSelection(items);
        ShowShare(source, libraryStyle);
        return Task.CompletedTask;
    }

    private (ListViewItem Container, LibraryEntry Entry)? LibraryHit(DependencyObject? at)
    {
        while (at is not null and not ListViewItem)
        {
            // Keep and Remove own their keys and taps, even when a different row is selected.
            if (at is Button) return null;
            at = Microsoft.UI.Xaml.Media.VisualTreeHelper.GetParent(at);
        }
        if (at is not ListViewItem container || LibraryRows.ItemFromContainer(container) is not LibraryEntry entry) return null;
        return (container, entry);
    }

    private void LibraryMenuRequested(UIElement sender, ContextRequestedEventArgs args)
    {
        if (libraryView is not { } view || model is not { } loaded || busy) return;
        // The row under the pointer, or the one with the keyboard.
        if (LibraryHit(args.OriginalSource as DependencyObject) is not { } hit) return;
        var (container, entry) = hit;
        args.Handled = true;
        if (!LibraryRows.SelectedItems.Contains(entry)) LibraryRows.SelectedItem = entry;
        var rows = SelectedRows;
        var ids = rows.Select(row => row.Item).ToArray();
        var query = libraryQuery;
        var menu = new MenuFlyout();
        // A refresh can replace both the selection and the library while the flyout is open.
        void Add(string label, Func<Task> action) => menu.Items.Add(MenuItem(label, () => WhenFreeAsync(action, query)));
        Add(SettingsDeclaration.Text("home-local-cite"), CopySelectedAsync);
        if (rows is [{ } single])
        {
            if (single.CanOpen) Add(SettingsDeclaration.Text("home-open-reference"), () => OpenReferenceAsync(single.Item));
            Add(SettingsDeclaration.Text("home-local-details"), () => { OpenLibraryDetails(); return Task.CompletedTask; });
            if (single.CanAttach) Add(view.AttachPdf, () => AttachPdfAsync(single, view.AttachPdf));
        }
        foreach (var ability in view.OnReferences) Add(ability.Title, () => ShowAbilityAsync(ability.Id, ids));
        menu.Items.Add(new MenuFlyoutSeparator());
        Add(SettingsDeclaration.Text("home-share-action"), () => ShareLibrary(ids));
        var exports = new MenuFlyoutSubItem { Text = SettingsDeclaration.Text("home-export-references") };
        AddExports(exports.Items, loaded.Exports, ids);
        menu.Items.Add(exports);
        if (args.TryGetPosition(container, out var point)) menu.ShowAt(container, new Microsoft.UI.Xaml.Controls.Primitives.FlyoutShowOptions { Position = point });
        else menu.ShowAt(container);
    }

    private async void KeepAdditionClicked(object sender, RoutedEventArgs args)
    {
        if (sender is Button { DataContext: LibraryEntry { Row.ToReview: { } review } })
            await ReviewAdditionAsync(new AiAdditionDecisionKeep(review.Id));
    }

    private async void RemoveAdditionClicked(object sender, RoutedEventArgs args)
    {
        if (busy || sender is not Button { DataContext: LibraryEntry { Row: { ToReview: { } review } row } }) return;
        var confirm = ReferenceDialog(row.Title, ReviewText(review.Detail));
        confirm.PrimaryButtonText = SettingsDeclaration.Text("aiRemove");
        confirm.DefaultButton = ContentDialogButton.Close;
        if (await confirm.ShowAsync() == ContentDialogResult.Primary)
            await ReviewAdditionAsync(new AiAdditionDecisionRemove(review.Id));
    }

    private Task ReviewAdditionAsync(AiAdditionDecision decision) => RunAsync(async client =>
    {
        try { await client.SystemReferenceChangeAsync(new SystemReferenceChangeReviewAiAddition(decision), closing.Token); }
        catch (PickerRequestException refusal) when (!refusal.ClosesConnection) { ShowProblem(refusal.Error.Text); }
        await ReadLibraryAsync(client);
    });

    private void DrawLibraryDetails(HomeLibraryRow? row, string attachPdf)
    {
        var detail = libraryDetails;
        detail.Children.Clear();
        if (row is not null)
        {
            foreach (var property in row.Details)
            {
                var pair = new StackPanel();
                var label = Themed.SecondaryText("CaptionTextBlockStyle");
                label.Text = property.Label;
                label.TextWrapping = TextWrapping.Wrap;
                label.IsTextSelectionEnabled = true;
                pair.Children.Add(label);
                if (property.Link is { } link && Uri.TryCreate(link, UriKind.Absolute, out var uri))
                    pair.Children.Add(new HyperlinkButton
                    {
                        Content = new TextBlock { Text = property.Value, TextWrapping = TextWrapping.Wrap }, NavigateUri = uri, Padding = new(0),
                    });
                else
                    pair.Children.Add(ReviewText(property.Value));
                detail.Children.Add(pair);
            }
            var actions = new PickerFooter();
            detail.Children.Add(actions);
            if (row.CanOpen) AddLibraryButton(actions, SettingsDeclaration.Text("home-open-reference"), () => OpenReferenceAsync(row.Item));
            // The reference is changed where it is kept.
            if (row.Edit is { } edit)
            {
                var button = new Button { Content = edit.Label };
                AutomationProperties.SetAutomationId(button, "LibraryEdit");
                BindAction(button, edit);
                actions.Children.Add(button);
            }
            if (row.CanAttach) AddLibraryButton(actions, attachPdf, () => AttachPdfAsync(row, attachPdf));
        }
        LayoutLibraryBrowser();
    }

    private static HomeLibraryChangeAttachPdf Attachment(HomeLibraryRow row, string path) =>
        new(row.Author, row.Item, path, row.Title, row.Year);

    private async Task AttachPdfAsync(HomeLibraryRow row, string attachPdf)
    {
        if (busy) return;
        try
        {
            var basis = PressBasis;
            if (LibraryFilePicker.Pick(this, ["pdf"], null, button: attachPdf.TrimEnd('…')) is { } path)
                await ChangeLibraryAsync(Attachment(row, path), basis);
        }
        catch (Exception error) when (PickerWindow.IsShellError(error)) { ShowProblem(SettingsDeclaration.Text("requestFailed")); }
    }

    private static Button AddLibraryButton(Panel panel, string label, Func<Task> action)
    {
        var button = new Button { Content = label };
        button.Click += async (_, _) => await action();
        panel.Children.Add(button);
        return button;
    }

    private string[] PickIntakeFiles(bool folder)
    {
        try
        {
            if (folder)
                return LibraryFilePicker.PickFolder(this, SettingsDeclaration.Text("intake-folder")) is { } path ? [path] : [];
            return LibraryFilePicker.PickMany(this, model!.LibraryImportExtensions, SettingsDeclaration.Text("home-local-import"));
        }
        catch (Exception error) when (PickerWindow.IsShellError(error))
        {
            ShowProblem(SettingsDeclaration.Text("requestFailed"));
            return [];
        }
    }

    private async Task ImportLibraryAsync(bool folder)
    {
        var basis = PressBasis;
        if (!busy && PickIntakeFiles(folder) is { Length: > 0 } paths)
            await RunAsync(client => AddAsync(client, paths, ""), basis: basis);
    }

    private Task ChangeLibraryAsync(HomeLibraryChange change, HomeBasis? basis = null) =>
        RunAsync(client => ApplyLibraryChangeAsync(client, change), basis: basis);

    private async Task ApplyLibraryChangeAsync(PickerEngine client, HomeLibraryChange change)
    {
        var source = libraryGeneration;
        var result = await JobAsync(client, new HomeWorkLibraryChange(change));
        if (source != libraryGeneration) return;
        if (result is not HomeResultLibraryChanged changed)
        {
            // Refused when the reference changed: show it as it is now.
            await ReadLibraryBrowseAsync(client);
            return;
        }
        await LibraryChangedAsync(client, changed);
    }

    private async Task LibraryChangedAsync(PickerEngine client, HomeResultLibraryChanged changed)
    {
        var source = libraryGeneration;
        ClearLibraryReport();
        // The overview reads the changed file again, and the list shows what it read.
        await ReadOverviewAsync(client);
        if (source != libraryGeneration) return;
        if (changed.Items.Length == 0) await ReadLibraryBrowseAsync(client);
        else await ReadLibraryBrowseAsync(client, libraryQuery with {
            Selected = changed.Items.Length == 1 ? changed.Items[0] : null
        }, retain: false, added: changed.Items);
        if (source != libraryGeneration) return;
        var undo = libraryView?.Undo;
        ShowLibraryStatus(changed.Message, undo?.Change == changed.Undo?.Change ? undo : null, changed.Problem);
    }
}
