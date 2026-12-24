using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using System.Collections.ObjectModel;
using System.Runtime.InteropServices;
using Windows.System;

namespace IbisPicker;

public sealed record LibraryEntry(HomeLibraryRow Row, HomeLibraryView View)
{
    public string Metadata => string.Join(" · ", new[] { Row.Author, Row.Year, Row.Key, Row.HasPdf ? View.Words.Pdf : "" }
        .Concat(View.Sources.Where(s => Row.Sources.Contains(s.Id)).Select(s => s.Name)).Where(value => value.Length != 0));
}

public sealed partial class IbisWindow
{
    private HomeLibraryQuery libraryQuery = new(0, "", false);
    private HomeLibraryView? libraryView;
    private ObservableCollection<LibraryEntry> libraryEntries = [];
    private string? pendingSearch;
    private string fieldSearch = "";
    private bool drawingLibrary, loadingPage, showLibraryDetails, librarySourceAvailable;
    private bool NarrowLibrary => LibraryBrowser.ActualWidth < 680;
    private HomeLibraryRow[] SelectedRows => LibraryRows.SelectedItems.Cast<LibraryEntry>().Select(e => e.Row).ToArray();

    // The channel has two slots. Reserve one for foreground work and coalesce
    // inspector requests behind any page already in flight.
    private readonly SemaphoreSlim libraryRead = new(1, 1);

    private async Task ReadLibraryBrowseAsync(PickerEngine client, HomeLibraryQuery? query = null, bool retain = true, bool all = false)
    {
        HashSet<ItemRef> selected = retain && !all ? SelectedRows.Select(row => row.Item).ToHashSet() : [];
        var before = libraryQuery;
        var request = query ?? before;
        if (all) request = request with { Selected = null };
        var view = await client.HomeBrowseAsync(new(client.InterfaceLanguage, request, all), closing.Token);
        if (view.Selected is { } current) selected.Add(current.Item);
        else if (selected.Count == 1) selected.Clear();
        var entries = new ObservableCollection<LibraryEntry>(view.Rows.Select(row => new LibraryEntry(row, view)));
        // A single selection is known to match. For a range, a concurrent deletion
        // must not force a read of the entire library looking for the missing ID.
        ulong limit = view.Selected is not null ? view.Total : Math.Min(view.Total, (ulong)libraryEntries.Count);
        while ((ulong)entries.Count < limit && entries.Count(e => selected.Contains(e.Row.Item)) < selected.Count)
            if (!await AppendPageAsync(client, view, entries)) break;
        // Select All needs no page: its answer holds every row it chose, from one reading.
        // A click while this was read is newer: it stays, also over Select All.
        if (query is null && !ReferenceEquals(before, libraryQuery))
        {
            if (!all) await ReadLibraryBrowseAsync(client, retain: retain);
            return;
        }

        closing.Token.ThrowIfCancellationRequested();
        if (view.Selected is null) showLibraryDetails = false;
        libraryView = view;
        libraryQuery = view.Query;
        drawingLibrary = true;
        libraryEntries = entries;
        LibraryRows.ItemsSource = entries;
        foreach (var entry in entries.Where(e => selected.Contains(e.Row.Item)))
            LibraryRows.SelectedItems.Add(entry);
        drawingLibrary = false;
        if (LibraryRows.SelectedItem is { } item) LibraryRows.ScrollIntoView(item);
        // Typed words stay: the field changes only when something else changed the search, such as a saved one.
        if (pendingSearch is null && fieldSearch != libraryQuery.Query)
            LibrarySearch.Text = fieldSearch = libraryQuery.Query;
        DrawLibraryMenus(view);
        DrawSelection();
        DrawLibraryDetails(view.Selected, view.Words);
        if (all) LibraryRows.SelectAll();
    }

    private async Task<bool> AppendPageAsync(PickerEngine client, HomeLibraryView view, ObservableCollection<LibraryEntry> entries)
    {
        var query = view.Query with { Offset = (ulong)entries.Count };
        var page = await client.HomeBrowseAsync(new(client.InterfaceLanguage, query), closing.Token);
        closing.Token.ThrowIfCancellationRequested();
        // A reference added meanwhile moves the last row shown onto this page.
        var known = entries.Select(entry => entry.Row.Item).ToHashSet();
        var added = page.Rows.Where(row => !known.Contains(row.Item)).ToArray();
        foreach (var row in added) entries.Add(new(row, view));
        return added.Length > 0;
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
        DrawSelection();
        showLibraryDetails = false;
        DrawLibraryDetails(null, view.Words);
        if (selected is null) return;
        // Let arrows and range selection settle. Only the inspector needs the unabridged record.
        await Task.Delay(100);
        await BackgroundReadAsync(view, async () =>
        {
            if (!ReferenceEquals(query, libraryQuery) || engine is not { } client) return;
            var result = await client.HomeBrowseAsync(new(client.InterfaceLanguage, query), closing.Token);
            if (ReferenceEquals(query, libraryQuery) && !closing.IsCancellationRequested)
                DrawLibraryDetails(result.Selected, view.Words);
        });
    }

    private async void LibrarySearchChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args)
    {
        if (args.Reason != AutoSuggestionBoxTextChangeReason.UserInput) return;
        var text = pendingSearch = sender.Text;
        await Task.Delay(150);
        if (text == pendingSearch) await SearchLibraryAsync(text);
    }

    private Task SearchLibraryAsync(string text)
    {
        if (busy) return Task.CompletedTask;
        pendingSearch = null;
        fieldSearch = text;
        return FilterLibraryAsync(libraryQuery with { Query = text, SavedSearch = null });
    }

    private Task FilterLibraryAsync(HomeLibraryQuery query) =>
        RunAsync(client => ReadLibraryBrowseAsync(client, query with { Selected = null }, retain: false));

    private Task SelectAllLibraryAsync() => libraryView is { CanSelectAll: true }
        ? RunAsync(client => ReadLibraryBrowseAsync(client, all: true)) : Task.CompletedTask;

    private async void LibraryKeyDown(object sender, KeyRoutedEventArgs args)
    {
        if (args.Key == VirtualKey.A && PickerKeys.IsDown(VirtualKey.Control))
        {
            args.Handled = true;
            await SelectAllLibraryAsync();
        }
        else if (args.Key == VirtualKey.Enter && LibraryRows.SelectedItems.Count == 1)
        {
            args.Handled = true;
            ShowLibraryInspector();
        }
    }

    private void LibraryRowTapped(object sender, DoubleTappedRoutedEventArgs args)
    {
        if (LibraryRows.SelectedItems.Count == 1) ShowLibraryInspector();
    }

    private void ShowLibraryInspector()
    {
        showLibraryDetails = true;
        LayoutLibraryBrowser();
        if (NarrowLibrary) LibraryBack.Focus(FocusState.Programmatic);
        else (FocusManager.FindFirstFocusableElement(libraryDetails) as Control)?.Focus(FocusState.Keyboard);
    }

    private void LibraryBackClicked(object sender, RoutedEventArgs args)
    {
        showLibraryDetails = false;
        LayoutLibraryBrowser();
        LibraryRows.Focus(FocusState.Programmatic);
    }

    private void LibrarySizeChanged(object sender, SizeChangedEventArgs args) => LayoutLibraryBrowser();

    private void LayoutLibraryBrowser()
    {
        bool narrow = NarrowLibrary;
        LibraryRows.Visibility = narrow && showLibraryDetails ? Visibility.Collapsed : Visibility.Visible;
        LibraryInspector.Visibility = narrow && !showLibraryDetails ? Visibility.Collapsed : Visibility.Visible;
        LibraryBack.Visibility = narrow ? Visibility.Visible : Visibility.Collapsed;
        LibraryBody.ColumnDefinitions[1].Width = narrow ? new GridLength(0) : new GridLength(1, GridUnitType.Star);
        Grid.SetColumn(LibraryInspector, narrow ? 0 : 1);
    }

    private void DrawLibraryMenus(HomeLibraryView view)
    {
        var w = view.Words;
        var q = view.Query;
        LibrarySearch.PlaceholderText = w.Search;
        AutomationProperties.SetName(LibrarySearch, w.Search);
        AutomationProperties.SetName(LibraryRows, LibraryTitle.Text);
        LibraryBack.Content = w.Back;
        var filters = new MenuFlyout();
        LibraryFilter.Label = w.Filter;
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
            Choice(default!, w.All);
            foreach (var (id, title) in choices) Choice(id, title);
            if (menu.Items.Count > 1 || selected is not null) filters.Items.Add(menu);
        }
        Filter<string?>(w.Source, view.Sources.Select(s => ((string?)s.Id, s.Name)), q.Source,
            id => q with { Source = id, SavedSearch = null });
        Filter<string?>(w.Year, view.Years.Select(y => ((string?)y, y)), q.Year,
            id => q with { Year = id, SavedSearch = null });
        Filter<string?>(w.Collections, view.Collections.Select(c => ((string?)c.Id, c.Title)), q.Collection,
            id => q with { Collection = id, SavedSearch = null });
        Filter<string?>(w.SavedSearches, view.SavedSearches.Select(c => ((string?)c.Id, c.Title)), q.SavedSearch,
            id => new(0, "", false, SavedSearch: id));  // Leaving one leaves its words and filters too.
        Filter<HomeLibraryPdf?>(w.Files, [(HomeLibraryPdf.With, w.WithPdf), (HomeLibraryPdf.Without, w.WithoutPdf)],
            q.Pdf, id => q with { Pdf = id, SavedSearch = null });
        var trash = new ToggleMenuFlyoutItem { Text = w.Trash, IsChecked = q.Trash };
        AutomationProperties.SetAutomationId(trash, "LibraryTrash");
        trash.Click += async (_, _) => await FilterLibraryAsync(q with { Trash = !q.Trash, SavedSearch = null });
        filters.Items.Add(trash);
        filters.Items.Add(MenuItem(w.ClearFilters, () => FilterLibraryAsync(new(0, "", false))));

        var sort = new MenuFlyout();
        LibrarySort.Label = w.Sort;
        LibrarySort.Flyout = sort;
        foreach (var key in Enum.GetValues<HomeLibrarySort>())
        {
            var label = key switch
            {
                HomeLibrarySort.DateAdded => w.DateAdded, HomeLibrarySort.Title => w.Title,
                HomeLibrarySort.Author => w.Author, HomeLibrarySort.Year => w.Year,
                HomeLibrarySort.Relevance => w.Relevance,
            };
            var entry = new ToggleMenuFlyoutItem { Text = label, IsChecked = view.Sort == key };
            entry.Click += async (_, _) => await RunAsync(client =>
                ReadLibraryBrowseAsync(client, libraryQuery with { Sort = entry.IsChecked ? key : null, SavedSearch = null }));
            sort.Items.Add(entry);
        }
        var add = new MenuFlyout();
        LibraryAdd.Label = w.AddMenu;
        LibraryAdd.Flyout = add;
        if (view.CanAdd)
        {
            add.Items.Add(MenuItem(w.Add, () => EditLibraryAsync(null)));
            add.Items.Add(MenuItem(model!.Words.StartReferences, StartReferencesAsync));
            add.Items.Add(MenuItem(model!.Words.PasteToAdd, () => { AddReference(); return Task.CompletedTask; }));
            add.Items.Add(MenuItem(w.ImportFiles, () => ImportLibraryAsync(w, false)));
            add.Items.Add(MenuItem(model!.Words.ChooseFolder, () => ImportLibraryAsync(w, true)));
        }
        add.Items.Add(MenuItem(w.NewCollection, () => NameLibraryAsync(w, false)));
    }

    private static MenuFlyoutItem MenuItem(string label, Func<Task> action)
    {
        var item = new MenuFlyoutItem { Text = label };
        item.Click += async (_, _) => await action();
        return item;
    }

    private void DrawSelection()
    {
        if (libraryView is not { } view || model is not { } loaded) return;
        var bar = LibraryCommands;
        while (bar.PrimaryCommands.Count > 3) bar.PrimaryCommands.RemoveAt(3);
        bar.SecondaryCommands.Clear();
        var w = view.Words;
        var rows = SelectedRows;
        var items = rows.Select(row => new HomeLibraryItem(row.Item, row.Revision)).ToArray();
        var ids = rows.Select(row => row.Item).ToArray();
        var q = libraryQuery;
        var filters = new[] { view.Matches, q.Year, q.Trash ? w.Trash : null,
            view.Collections.FirstOrDefault(c => c.Id == q.Collection)?.Title,
            view.SavedSearches.FirstOrDefault(c => c.Id == q.SavedSearch)?.Title,
            view.Sources.FirstOrDefault(s => s.Id == q.Source)?.Name,
            q.Pdf is null ? null : q.Pdf == HomeLibraryPdf.With ? w.WithPdf : w.WithoutPdf,
            items.Length > 1 ? items.Length.ToString() : null };
        LibrarySummary.Text = string.Join(" · ", filters.Where(f => f is not null));
        if (view.Undo is { } undo)
            Command("LibraryUndo", undo.Label, Symbol.Undo, () => ChangeLibraryAsync(new HomeLibraryChangeUndo(undo.Change)), true);
        Command("LibrarySaveSearch", w.SaveSearch, Symbol.Save, () => NameLibraryAsync(w, true));
        if (view.CanSelectAll)
            Command("LibrarySelectAll", w.SelectAll, Symbol.SelectAll, SelectAllLibraryAsync);
        Command("LibraryInfo", loaded.Words.Library, Symbol.Library, () =>
        {
            ShowLibraryInspector();
            LibrarySources.StartBringIntoView();
            return Task.CompletedTask;
        });
        if (view.Collections.FirstOrDefault(c => c.Id == libraryQuery.Collection) is { Revision: { } rev } group)
        {
            Command("LibraryRename", w.RenameCollection, Symbol.Rename, async () =>
            {
                var input = new TextBox { Text = group.Title };
                if (await Confirm(w.RenameCollection, input, w.Save))
                    await ChangeLibraryAsync(new HomeLibraryChangeRenameCollection(group.Id, input.Text, rev));
            });
            Command("LibraryDeleteCollection", w.DeleteCollection, Symbol.Delete,
                () => ChangeLibraryAsync(new HomeLibraryChangeDeleteCollection(group.Id, rev)));
        }
        if (items.Length == 0) return;
        Command("LibraryDeselect", w.Cancel, Symbol.Cancel, () =>
        {
            LibraryRows.SelectedItems.Clear();
            return Task.CompletedTask;
        });
        if (libraryQuery.Trash)
        {
            Command("LibraryRestore", w.Restore, Symbol.Undo,
                () => ChangeLibraryAsync(new HomeLibraryChangeRestore(items)), true);
            Command("LibraryPurge", w.DeletePermanently, Symbol.Delete, async () =>
            {
                if (await Confirm(w.DeletePermanently, ReviewText(w.ConfirmDelete), w.DeletePermanently))
                    await ChangeLibraryAsync(new HomeLibraryChangeDeletePermanently(true, items));
            });
            return;
        }
        Command("LibraryCite", w.Cite, Symbol.Copy,
            () => RunAsync(client => CopyCitationAsync(client, ids, null, LibraryStatus)), true);
        if (rows is [{ CanOpen: true } single])
            Command("LibraryOpen", w.Open, Symbol.OpenFile, () => OpenReferenceAsync(single.Item), true);
        var exports = new MenuFlyout();
        AddExports(exports, loaded.Exports, ids);
        bar.SecondaryCommands.Add(new AppBarButton { Label = w.Export, Flyout = exports });
        Command("LibraryShare", w.Share, Symbol.Share, () =>
        {
            SharePack(new HomePackSourceSelection(ids), null, null, StyleId(CitedStyle));
            return Task.CompletedTask;
        });
        Command("LibraryMoveToTrash", w.MoveToTrash, Symbol.Delete,
            () => ChangeLibraryAsync(new HomeLibraryChangeTrash(items)));
        foreach (bool add in new[] { true, false })
        {
            var menu = new MenuFlyout();
            foreach (var choice in view.Collections.Where(c => rows.Any(r => r.Collections.Contains(c.Id) != add)))
            {
                var entry = new MenuFlyoutItem { Text = choice.Title };
                entry.Click += async (_, _) => await ChangeLibraryAsync(add
                    ? new HomeLibraryChangeAddToCollection(choice.Id, items)
                    : new HomeLibraryChangeRemoveFromCollection(choice.Id, items));
                menu.Items.Add(entry);
            }
            if (menu.Items.Count > 0)
                bar.SecondaryCommands.Add(new AppBarButton { Label = add ? w.AddToCollection : w.RemoveFromCollection, Flyout = menu });
        }
        Command("LibraryVenue", w.ApplyVenue, Symbol.Edit, async () =>
        {
            var venue = new TextBox { Header = w.Venue };
            AutomationProperties.SetAutomationId(venue, "LibraryPublication");
            var before = string.Join(Environment.NewLine, rows
                .Take(5).Select(r => $"{r.Title} · {r.Venue}"));
            if (await Confirm(w.ApplyVenue, venue, w.Preview) &&
                await Confirm(w.Preview, ReviewText($"{before}\n{w.Venue} ({items.Length}) → {venue.Text}"), w.ApplyVenue))
                await ChangeLibraryAsync(new HomeLibraryChangeSetVenue(items, venue.Text));
        });
        if (items.Length == 2)
            Command("LibraryMerge", w.Merge, Symbol.Link, async () =>
            {
                // Two copies of one paper often share a title, so each is named whole.
                var keep = new RadioButtons
                {
                    Header = w.Keep,
                    ItemsSource = rows.Select(r => $"{r.Title}\n{r.ToldApart}").ToArray(),
                    SelectedIndex = 0,
                };
                if (await Confirm(w.Merge, keep, w.Merge) && keep.SelectedIndex is 0 or 1)
                    await ChangeLibraryAsync(new HomeLibraryChangeMerge(items[keep.SelectedIndex], items[1 - keep.SelectedIndex]));
            });

        void Command(string id, string label, Symbol symbol, Func<Task> action, bool primary = false)
        {
            var button = new AppBarButton { Label = label, Icon = new SymbolIcon(symbol) };
            AutomationProperties.SetAutomationId(button, id);
            button.Click += async (_, _) => await action();
            (primary ? bar.PrimaryCommands : bar.SecondaryCommands).Add(button);
        }

        async Task<bool> Confirm(string title, FrameworkElement body, string apply)
        {
            var dialog = ReferenceDialog(title, body);
            dialog.PrimaryButtonText = apply;
            dialog.CloseButtonText = w.Cancel;
            return await dialog.ShowAsync() == ContentDialogResult.Primary;
        }
    }

    private void DrawLibraryDetails(HomeLibraryRow? row, HomeLibraryWords words)
    {
        var detail = libraryDetails;
        detail.Children.Clear();
        if (row is not null)
        {
            foreach (var property in row.Details)
            {
                var label = ReviewText(property.Label);
                label.Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"];
                detail.Children.Add(label);
                if (property.Link is { } link && Uri.TryCreate(link, UriKind.Absolute, out var uri))
                    detail.Children.Add(new HyperlinkButton { Content = property.Value, NavigateUri = uri });
                else
                    detail.Children.Add(ReviewText(property.Value));
            }
            var actions = new PickerFooter();
            detail.Children.Add(actions);
            if (!libraryQuery.Trash)
            {
                foreach (var action in row.PdfActions)
                    AddLibraryButton(detail, action.Label, () => PdfActionAsync(action));
                var edit = AddLibraryButton(actions, words.Edit, () => EditLibraryAsync(row.Item));
                AutomationProperties.SetAutomationId(edit, "LibraryEdit");
                edit.Style = (Style)Application.Current.Resources["AccentButtonStyle"];
            }
        }
        LayoutLibraryBrowser();
    }

    private static Button AddLibraryButton(Panel panel, string label, Func<Task> action)
    {
        var button = new Button { Content = label };
        button.Click += async (_, _) => await action();
        panel.Children.Add(button);
        return button;
    }

    private async Task NameLibraryAsync(HomeLibraryWords words, bool savedSearch)
    {
        var name = new TextBox { Header = words.Name };
        AutomationProperties.SetAutomationId(name, "LibraryFilterName");
        var dialog = ReferenceDialog(savedSearch ? words.SaveSearch : words.NewCollection, name);
        dialog.PrimaryButtonText = words.Save;
        dialog.CloseButtonText = words.Cancel;
        dialog.DefaultButton = ContentDialogButton.Primary;
        dialog.IsPrimaryButtonEnabled = false;
        name.TextChanged += (_, _) => dialog.IsPrimaryButtonEnabled = !string.IsNullOrWhiteSpace(name.Text);
        string searchText = LibrarySearch.Text;
        var query = libraryQuery with
        {
            Query = searchText,
            SavedSearch = null,
            Selected = null,
        };
        if (await dialog.ShowAsync() == ContentDialogResult.Primary)
            await ChangeLibraryAsync(savedSearch
                ? new HomeLibraryChangeSaveSearch(name.Text, query)
                : new HomeLibraryChangeCreateCollection(name.Text));
    }

    private Task StartReferencesAsync() => RunAsync(async client =>
    {
        if (model is not { } loaded) return;
        try
        {
            var bib = loaded.Exports.Single(option => option.Format == HomeExportFormat.Bibtex);
            var path = LibraryFilePicker.SaveNew(this, bib.File.Extension, loaded.Words.StartReferences, bib.File.Basename, bib.Label);
            if (path is null || await JobAsync(client, new HomeWorkStartReferences(path)) is not HomeResultLibrary library)
                return;
            await client.SettingsChangeAsync(new SettingsChangeRequestChooseFile(library.Path), closing.Token);
            await ReadOverviewAsync(client);
        }
        catch (COMException) { ShowProblem(SettingsDeclaration.Text("requestFailed")); }
    });

    private string[] PickIntakeFiles(HomeLibraryWords words, bool folder)
    {
        try
        {
            if (folder)
                return LibraryFilePicker.PickFolder(this, model!.Words.ChooseFolder) is { } path ? [path] : [];
            return LibraryFilePicker.PickMany(this, model!.LibraryImportExtensions, words.ImportFiles);
        }
        catch (COMException)
        {
            ShowProblem(SettingsDeclaration.Text("requestFailed"));
            return [];
        }
    }

    private async Task ImportLibraryAsync(HomeLibraryWords words, bool folder)
    {
        if (!busy && PickIntakeFiles(words, folder) is { Length: > 0 } paths)
            await RunAsync(client => IntakeReviewAsync(client, paths, ""));
    }

    private Task ChangeLibraryAsync(HomeLibraryChange change) => RunAsync(client => ApplyLibraryChangeAsync(client, change));

    private async Task ApplyLibraryChangeAsync(PickerEngine client, HomeLibraryChange change)
    {
        if (await JobAsync(client, new HomeWorkLibraryChange(change)) is not HomeResultLibraryChanged changed)
        {
            // Refused when the reference changed: show it as it is now.
            await ReadLibraryBrowseAsync(client);
            return;
        }
        await LibraryChangedAsync(client, changed);
    }

    private async Task LibraryChangedAsync(PickerEngine client, HomeResultLibraryChanged changed)
    {
        LibraryStatus.Text = changed.Message;
        await ReadLibraryBrowseAsync(client, libraryQuery with { Selected = changed.Item }, retain: false);
        await ReadOverviewAsync(client);
    }
}
