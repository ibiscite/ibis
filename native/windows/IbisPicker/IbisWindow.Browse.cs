using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using System.Runtime.InteropServices;

namespace IbisPicker;

public sealed partial class IbisWindow
{
    private HomeLibraryQuery libraryQuery = new(0, "", false);
    private HomeLibraryView? libraryView;
    private AutoSuggestBox? librarySearch;
    private ListView? libraryRows;
    private StackPanel? libraryList;
    private StackPanel? libraryDetails;
    private Grid? libraryBody;
    private StackPanel? libraryFilters;
    private TextBlock? librarySummary;
    private readonly Dictionary<ItemRef, HomeLibraryItem> chosen = [];
    private readonly CommandBar selectionCommands = new();
    private string? pendingSearch;
    private bool drawingLibrary;
    private bool showLibraryDetails;
    // Allow both panes 340 effective pixels, including space for the detail actions.
    private bool NarrowLibrary => LibraryBrowser.ActualWidth < 680;
    private bool librarySourceAvailable;

    private async Task ReadLibraryBrowseAsync(PickerEngine client, bool more = false, bool all = false)
    {
        var loaded = libraryView is { Query: var prior } && prior.Query == libraryQuery.Query &&
            prior.Source == libraryQuery.Source && prior.Collection == libraryQuery.Collection &&
            prior.Year == libraryQuery.Year && prior.Trash == libraryQuery.Trash && prior.Pdf == libraryQuery.Pdf
                ? libraryView.Rows.Length : 0;
        var view = await client.HomeBrowseAsync(new(client.InterfaceLanguage, libraryQuery with { Offset = more ? (ulong)loaded : 0 }, all), closing.Token);
        if (more && libraryView is { } previous)
            view = view with { Rows = [.. previous.Rows, .. view.Rows], Query = view.Query with { Offset = 0 } };
        while (!all && !more && view.Rows.Length < loaded && (ulong)view.Rows.Length < view.Total)
        {
            var page = await client.HomeBrowseAsync(new(client.InterfaceLanguage, view.Query with { Offset = (ulong)view.Rows.Length }), closing.Token);
            if (page.Rows.Length == 0) break;
            view = view with { Rows = [.. view.Rows, .. page.Rows] };
        }
        if (all)
        {
            if (libraryView is { } current) view = view with { Rows = current.Rows };
            chosen.Clear();
            foreach (var item in view.Selection) chosen[item.Item] = item;
        }
        closing.Token.ThrowIfCancellationRequested();
        libraryView = view;
        libraryQuery = view.Query;
        if (librarySearch is null)
            BuildLibraryBrowser(view.Words);
        DrawLibraryBrowser(view);
    }

    private void BuildLibraryBrowser(HomeLibraryWords words)
    {
        var queryStyle = new Style(typeof(TextBox));
        queryStyle.Setters.Add(new Setter(TextBox.IsSpellCheckEnabledProperty, false));
        var search = new AutoSuggestBox
        {
            PlaceholderText = words.Search, QueryIcon = new SymbolIcon(Symbol.Find), TextBoxStyle = queryStyle,
        };
        librarySearch = search;
        AutomationProperties.SetName(search, words.Search);
        AutomationProperties.SetAutomationId(search, "LibrarySearch");
        search.TextChanged += async (_, args) =>
        {
            if (args.Reason == AutoSuggestionBoxTextChangeReason.UserInput)
            {
                var text = pendingSearch = search.Text;
                await Task.Delay(150);
                if (text == pendingSearch) await SearchLibraryAsync(text);
            }
        };

        var commands = new CommandBar { DefaultLabelPosition = CommandBarDefaultLabelPosition.Right };
        AddLibraryCommand(commands, "LibraryAdd", words.Add, Symbol.Add, () => EditLibraryAsync(words, null));
        AddLibraryCommand(commands, "LibraryImportFiles", words.ImportFiles, Symbol.OpenFile, () => ImportLibraryAsync(words));
        AddLibraryCommand(commands, "LibraryNewCollection", words.NewCollection, Symbol.Folder, () => NameLibraryAsync(words, false));
        AddLibraryCommand(commands, "LibrarySaveSearch", words.SaveSearch, Symbol.Save, () => NameLibraryAsync(words, true));

        libraryFilters = new StackPanel { Spacing = DesignTokens.GapTight };
        librarySummary = ReviewText("");
        AutomationProperties.SetLiveSetting(librarySummary, AutomationLiveSetting.Polite);
        libraryRows = new ListView
        {
            MaxHeight = 420, HorizontalContentAlignment = HorizontalAlignment.Stretch, SelectionMode = ListViewSelectionMode.Extended,
        };
        AutomationProperties.SetName(libraryRows, LibraryTitle.Text);
        libraryRows.SelectionChanged += async (_, args) =>
        {
            if (drawingLibrary) return;
            foreach (var item in args.RemovedItems.OfType<ListViewItem>())
                if (item.Tag is HomeLibraryRow old) chosen.Remove(old.Item);
            foreach (var item in args.AddedItems.OfType<ListViewItem>())
                if (item.Tag is HomeLibraryRow added) chosen.TryAdd(added.Item, new(added.Item, added.Revision));
            DrawSelection();
            if (chosen.Count == 1 && libraryRows.SelectedItem is ListViewItem { Tag: HomeLibraryRow row })
                await SelectLibraryRowAsync(row, words);
            else
            {
                libraryQuery = libraryQuery with { Selected = null };
                DrawLibraryDetails(null, words);
            }
        };
        libraryRows.PreviewKeyDown += async (_, args) =>
        {
            if (NarrowLibrary && args.Key == global::Windows.System.VirtualKey.Enter &&
                libraryRows.SelectedItem is ListViewItem { Tag: HomeLibraryRow row })
            {
                args.Handled = true;
                await SelectLibraryRowAsync(row, words);
            }
        };
        libraryRows.DoubleTapped += async (_, _) =>
        {
            if (libraryRows.SelectedItem is ListViewItem { Tag: HomeLibraryRow row })
                await SelectLibraryRowAsync(row, words);
        };

        libraryList = new StackPanel { Spacing = DesignTokens.GapRelated };
        libraryList.Children.Add(librarySummary);
        libraryList.Children.Add(libraryRows);
        libraryDetails = new StackPanel { Spacing = DesignTokens.GapRelated };
        libraryBody = new Grid { ColumnSpacing = DesignTokens.GapGroup };
        libraryBody.ColumnDefinitions.Add(new ColumnDefinition());
        libraryBody.ColumnDefinitions.Add(new ColumnDefinition());
        libraryBody.Children.Add(libraryList);
        libraryBody.Children.Add(libraryDetails);
        LibraryBrowser.SizeChanged += (_, _) => LayoutLibraryBrowser();
        LibraryBrowser.Children.Add(search);
        LibraryBrowser.Children.Add(commands);
        LibraryBrowser.Children.Add(libraryFilters);
        LibraryBrowser.Children.Add(selectionCommands);
        LibraryBrowser.Children.Add(libraryBody);
    }

    private async Task SelectLibraryRowAsync(HomeLibraryRow row, HomeLibraryWords words)
    {
        if (busy)
            return;
        showLibraryDetails = true;
        if (libraryView?.Selected is { } selected && Equals(selected.Item, row.Item) && libraryQuery.Selected == row.Item)
            DrawLibraryDetails(selected, words);
        else
            await FilterLibraryAsync(libraryQuery with { Selected = row.Item });
        if (NarrowLibrary && libraryDetails?.Children.FirstOrDefault() is Button back)
            back.Focus(FocusState.Programmatic);
    }

    private void DrawLibraryBrowser(HomeLibraryView view)
    {
        var words = view.Words;
        drawingLibrary = true;
        if (pendingSearch is null && librarySearch is { } search && search.Text != libraryQuery.Query)
            search.Text = libraryQuery.Query;
        libraryFilters!.Children.Clear();
        var groups = new PickerFooter();
        var states = new PickerFooter();
        libraryFilters.Children.Add(groups);
        libraryFilters.Children.Add(states);
        AddLibraryFilter(groups, words.Source, view.Sources.Select(source => ((string?)source.Id, source.Name)),
            libraryQuery.Source, words.All, value => libraryQuery with { Source = value, SavedSearch = null });
        AddLibraryFilter(groups, words.Year, view.Years.Select(year => ((string?)year, year)),
            libraryQuery.Year, words.All, value => libraryQuery with { Year = value, SavedSearch = null });
        AddLibraryFilter(groups, words.Collections, view.Collections.Select(choice => (Id: (string?)choice.Id, choice.Title)),
            libraryQuery.Collection, words.All, value => libraryQuery with { Collection = value, SavedSearch = null });
        AddLibraryFilter(groups, words.SavedSearches, view.SavedSearches.Select(choice => (Id: (string?)choice.Id, choice.Title)),
            libraryQuery.SavedSearch, words.All, value => libraryQuery with { SavedSearch = value });
        bool searching = !string.IsNullOrWhiteSpace(libraryQuery.Query);
        var defaultSort = searching ? HomeLibrarySort.Relevance : HomeLibrarySort.DateAdded;
        var sorts = new (HomeLibrarySort? Id, string Title)[]
        {
            (HomeLibrarySort.DateAdded, words.DateAdded), (HomeLibrarySort.Title, words.Title),
            (HomeLibrarySort.Author, words.Author), (HomeLibrarySort.Year, words.Year),
            (HomeLibrarySort.Relevance, words.Relevance),
        };
        AddLibraryFilter(groups, words.Sort, sorts.Where(option => option.Id != defaultSort),
            libraryQuery.Sort == defaultSort ? null : libraryQuery.Sort, searching ? words.Relevance : words.DateAdded,
            value => libraryQuery with { Sort = value, SavedSearch = null });
        AddLibraryFilter(states, words.Files, new (HomeLibraryPdf?, string)[]
        {
            (HomeLibraryPdf.With, words.WithPdf), (HomeLibraryPdf.Without, words.WithoutPdf),
        }, libraryQuery.Pdf, words.All, value => libraryQuery with { Pdf = value, SavedSearch = null });
        var trash = new CheckBox { Content = words.Trash, IsChecked = libraryQuery.Trash };
        AutomationProperties.SetAutomationId(trash, "LibraryTrash");
        trash.Click += async (_, _) => await FilterLibraryAsync(libraryQuery with { Trash = trash.IsChecked == true, SavedSearch = null });
        states.Children.Add(trash);

        librarySummary!.Text = view.Matches;
        if (view.Total == 0)
            AddLibraryButton(states, words.ClearFilters, () => FilterLibraryAsync(new(0, "", false)));
        var list = libraryRows!;
        while (list.Items.Count > view.Rows.Length) list.Items.RemoveAt(list.Items.Count - 1);
        for (int index = 0; index < view.Rows.Length; index++)
        {
            var row = view.Rows[index];
            var sources = view.Sources.Where(s => row.Sources.Contains(s.Id)).Select(s => s.Name);
            var metadata = string.Join(" · ", new[] { row.Author, row.Year, row.Key, row.HasPdf ? words.Pdf : "" }
                .Concat(sources).Where(value => value.Length != 0));
            var name = metadata.Length == 0 ? row.Title : $"{row.Title} · {metadata}";
            var item = index < list.Items.Count ? (ListViewItem)list.Items[index] : new ListViewItem();
            item.Tag = row;
            if (AutomationProperties.GetName(item) != name)
            {
                var content = new StackPanel { Spacing = DesignTokens.GapTight };
                content.Children.Add(new TextBlock { Text = row.Title, TextWrapping = TextWrapping.Wrap });
                if (metadata.Length > 0)
                    content.Children.Add(new TextBlock { Text = metadata, TextWrapping = TextWrapping.Wrap });
                item.Content = content;
                AutomationProperties.SetName(item, name);
            }
            AutomationProperties.SetAutomationId(item, "LibraryRow");
            if (index == list.Items.Count)
            {
                item.Loaded += LoadNextLibraryPage;
                list.Items.Add(item);
            }
            item.IsSelected = chosen.ContainsKey(row.Item);
        }
        drawingLibrary = false;
        DrawSelection();
        DrawLibraryDetails(view.Selected, words);
    }

    private async void LoadNextLibraryPage(object sender, RoutedEventArgs args)
    {
        if (libraryView is { } view && (ulong)view.Rows.Length < view.Total &&
            sender is ListViewItem { Tag: HomeLibraryRow row } && view.Rows[^1].Item == row.Item)
            await RunAsync(client => ReadLibraryBrowseAsync(client, more: true));
    }

    private Task SearchLibraryAsync(string text)
    {
        if (busy) return Task.CompletedTask;
        pendingSearch = null;
        return FilterLibraryAsync(libraryQuery with { Query = text, SavedSearch = null });
    }

    private void DrawSelection()
    {
        if (libraryView is not { } view || model is not { } loaded) return;
        var bar = selectionCommands;
        bar.PrimaryCommands.Clear();
        bar.SecondaryCommands.Clear();
        var w = view.Words;
        var items = chosen.Values.ToArray();
        var ids = chosen.Keys.ToArray();
        bar.Content = items.Length == 0 ? "" : items.Length.ToString();
        if (view.Total > 0 && view.Total <= view.SelectionLimit)
            AddLibraryCommand(bar, "LibrarySelectAll", w.SelectAll, Symbol.SelectAll,
                () => RunAsync(client => ReadLibraryBrowseAsync(client, all: true)));
        if (view.CanUndo)
            AddLibraryCommand(bar, "LibraryUndo", w.Undo, Symbol.Undo, () => ChangeLibraryAsync(new HomeLibraryChangeUndo()));
        if (view.Collections.FirstOrDefault(c => c.Id == libraryQuery.Collection) is { Revision: { } rev } group)
        {
            AddLibraryCommand(bar, "LibraryRename", w.RenameCollection, Symbol.Rename, async () =>
            {
                var input = new TextBox { Text = group.Title };
                if (await Confirm(w.RenameCollection, input, w.Save))
                    await ChangeLibraryAsync(new HomeLibraryChangeRenameCollection(group.Id, input.Text, rev));
            });
            AddLibraryCommand(bar, "LibraryDeleteCollection", w.DeleteCollection, Symbol.Delete,
                () => ChangeLibraryAsync(new HomeLibraryChangeDeleteCollection(group.Id, rev)));
        }
        if (items.Length == 0) return;
        AddLibraryCommand(bar, "LibraryDeselect", w.Cancel, Symbol.Cancel, () =>
        {
            chosen.Clear();
            libraryRows!.SelectedItems.Clear();
            DrawSelection();
            return Task.CompletedTask;
        });
        if (libraryQuery.Trash)
        {
            AddLibraryCommand(bar, "LibraryRestore", w.Restore, Symbol.Undo,
                () => ChangeLibraryAsync(new HomeLibraryChangeRestore(items)));
            AddLibraryCommand(bar, "LibraryPurge", w.DeletePermanently, Symbol.Delete, async () =>
            {
                if (await Confirm(w.DeletePermanently, ReviewText(w.ConfirmDelete), w.DeletePermanently))
                    await ChangeLibraryAsync(new HomeLibraryChangeDeletePermanently(true, items));
            });
            return;
        }
        AddLibraryCommand(bar, "LibraryCite", w.Cite, Symbol.Copy,
            () => RunAsync(client => CopyCitationAsync(client, ids, null, LibraryStatus)));
        if (ids.Length == 1)
            AddLibraryCommand(bar, "LibraryOpen", w.Open, Symbol.OpenFile, () => OpenReferenceAsync(ids[0]));
        var exports = new MenuFlyout();
        AddExports(exports, loaded.Exports, ids);
        bar.PrimaryCommands.Add(new AppBarButton { Label = w.Export, Flyout = exports });
        AddLibraryCommand(bar, "LibraryShare", w.Share, Symbol.Share, () =>
        {
            SharePack(new HomePackSourceSelection(ids), null, null, StyleId(CitedStyle));
            return Task.CompletedTask;
        });
        AddLibraryCommand(bar, "LibraryMoveToTrash", w.MoveToTrash, Symbol.Delete,
            () => ChangeLibraryAsync(new HomeLibraryChangeTrash(items)));
        foreach (bool add in new[] { true, false })
        {
            var menu = new MenuFlyout();
            foreach (var choice in view.Collections)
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
        AddLibraryCommand(bar, "LibraryVenue", w.ApplyVenue, Symbol.Edit, async () =>
        {
            var venue = new TextBox { Header = w.Venue };
            var before = string.Join(Environment.NewLine, view.Rows.Where(r => chosen.ContainsKey(r.Item))
                .Take(5).Select(r => $"{r.Title} · {r.Venue}"));
            if (await Confirm(w.ApplyVenue, venue, w.Preview) &&
                await Confirm(w.Preview, ReviewText($"{before}\n{w.Venue} ({items.Length}) → {venue.Text}"), w.ApplyVenue))
                await ChangeLibraryAsync(new HomeLibraryChangeSetVenue(items, venue.Text));
        });
        if (items.Length == 2)
            AddLibraryCommand(bar, "LibraryMerge", w.Merge, Symbol.Link, async () =>
            {
                var keep = new ComboBox { Header = w.Keep, ItemsSource = ids.Select(id =>
                    view.Rows.FirstOrDefault(r => r.Item == id)?.Title ?? id.Key).ToArray(), SelectedIndex = 0 };
                if (await Confirm(w.Merge, keep, w.Merge) && keep.SelectedIndex is 0 or 1)
                    await ChangeLibraryAsync(new HomeLibraryChangeMerge(items[keep.SelectedIndex], items[1 - keep.SelectedIndex]));
            });

        async Task<bool> Confirm(string title, FrameworkElement body, string apply)
        {
            var dialog = ReferenceDialog(title, body);
            dialog.PrimaryButtonText = apply;
            dialog.CloseButtonText = w.Cancel;
            return await dialog.ShowAsync() == ContentDialogResult.Primary;
        }
    }

    private void AddLibraryFilter<T>(Panel group, string label, IEnumerable<(T Id, string Title)> choices, T selected,
        string all, Func<T, HomeLibraryQuery> update)
    {
        var options = choices.Prepend((Id: default(T)!, Title: all)).ToArray();
        var box = new ComboBox { Header = label, MaxWidth = 220 };
        AutomationProperties.SetName(box, label);
        foreach (var (_, title) in options)
            box.Items.Add(title);
        box.SelectedIndex = Math.Max(0, Array.FindIndex(options, option => EqualityComparer<T>.Default.Equals(option.Id, selected)));
        box.SelectionChanged += async (_, _) =>
        {
            if (!drawingLibrary && box.SelectedIndex >= 0)
                await FilterLibraryAsync(update(options[box.SelectedIndex].Id));
        };
        group.Children.Add(box);
    }

    private Task FilterLibraryAsync(HomeLibraryQuery query) => RunAsync(async client =>
    {
        var current = libraryQuery;
        if (query.Query != current.Query || query.Trash != current.Trash || query.Collection != current.Collection ||
            query.Year != current.Year || query.Source != current.Source || query.Pdf != current.Pdf ||
            (query.SavedSearch != current.SavedSearch && query.Sort == current.Sort))
        {
            chosen.Clear();
            query = query with { Selected = null };
        }
        libraryQuery = query;
        try
        {
            await ReadLibraryBrowseAsync(client);
        }
        catch
        {
            libraryQuery = current;
            if (libraryView is { } view)
                DrawLibraryBrowser(view);
            throw;
        }
    });

    private void DrawLibraryDetails(HomeLibraryRow? row, HomeLibraryWords words)
    {
        var detail = libraryDetails!;
        detail.Children.Clear();
        if (row is not null)
        {
            var back = AddLibraryButton(detail, words.Back, () =>
            {
                showLibraryDetails = false;
                LayoutLibraryBrowser();
                (libraryRows?.SelectedItem as ListViewItem)?.Focus(FocusState.Programmatic);
                return Task.CompletedTask;
            });
            AutomationProperties.SetAutomationId(back, "LibraryBack");
            var heading = ReviewText(row.Title);
            heading.FontWeight = Microsoft.UI.Text.FontWeights.SemiBold;
            AutomationProperties.SetHeadingLevel(heading, AutomationHeadingLevel.Level2);
            detail.Children.Add(heading);
            foreach (var value in new[] { row.Author, row.Year, row.Key, row.Venue }.Where(value => value.Length > 0))
                detail.Children.Add(ReviewText(value));
            if (row.Notes.Length > 0)
            {
                var notes = ReviewText(row.Notes);
                AutomationProperties.SetAutomationId(notes, "LibraryNotes");
                detail.Children.Add(notes);
            }
            var actions = new PickerFooter();
            detail.Children.Add(actions);
            if (!libraryQuery.Trash)
                AutomationProperties.SetAutomationId(
                    AddLibraryButton(actions, words.Edit, () => EditLibraryAsync(words, row)), "LibraryEdit");
        }
        LayoutLibraryBrowser();
    }

    private void LayoutLibraryBrowser()
    {
        if (libraryBody is not { } body || libraryList is not { } list || libraryDetails is not { } detail)
            return;
        bool narrow = NarrowLibrary;
        bool hasDetails = detail.Children.Count > 0;
        bool showDetails = hasDetails && (!narrow || showLibraryDetails);
        list.Visibility = !narrow || !showDetails ? Visibility.Visible : Visibility.Collapsed;
        detail.Visibility = showDetails ? Visibility.Visible : Visibility.Collapsed;
        body.ColumnDefinitions[1].Width = narrow || !hasDetails ? new GridLength(0) : new GridLength(1, GridUnitType.Star);
        Grid.SetColumn(detail, narrow ? 0 : 1);
        if (hasDetails)
            detail.Children[0].Visibility = narrow ? Visibility.Visible : Visibility.Collapsed;
    }

    private void RefreshLibraryControls(bool library)
    {
        LibrarySources.Visibility = library && librarySourceAvailable ? Visibility.Visible : Visibility.Collapsed;
        EnableControls(LibraryBrowser);

        void EnableControls(Panel panel)
        {
            foreach (var child in panel.Children)
            {
                if (child is Control control)
                    control.IsEnabled = !busy || ReferenceEquals(control, librarySearch);
                else if (child is Panel container)
                    EnableControls(container);
            }
        }
    }

    private static void AddLibraryCommand(CommandBar bar, string id, string label, Symbol symbol, Func<Task> action)
    {
        var button = new AppBarButton { Label = label, Icon = new SymbolIcon(symbol) };
        AutomationProperties.SetAutomationId(button, id);
        button.Click += async (_, _) => await action();
        bar.PrimaryCommands.Add(button);
    }

    private static Button AddLibraryButton(Panel panel, string label, Func<Task> action)
    {
        var button = new Button { Content = label };
        button.Click += async (_, _) => await action();
        panel.Children.Add(button);
        return button;
    }

    private async Task EditLibraryAsync(HomeLibraryWords words, HomeLibraryRow? row)
    {
        var fields = new StackPanel { Spacing = DesignTokens.GapRelated };
        var title = AddField(words.Title, row?.Title);
        AutomationProperties.SetAutomationId(title, "LibraryEditTitle");
        var author = AddField(words.Author, row?.Author);
        var year = AddField(words.Year, row?.Year);
        var key = AddField(words.Key, row?.Key);
        var venue = AddField(words.Venue, row?.Venue);
        var notes = AddField(words.Notes, row?.Notes);
        AutomationProperties.SetAutomationId(notes, "LibraryEditNotes");
        notes.AcceptsReturn = true;
        notes.IsSpellCheckEnabled = true;
        notes.TextWrapping = TextWrapping.Wrap;
        var dialog = ReferenceDialog(row is null ? words.Add : words.Edit, fields);
        dialog.PrimaryButtonText = words.Save;
        dialog.CloseButtonText = words.Cancel;
        dialog.DefaultButton = ContentDialogButton.Primary;
        dialog.IsPrimaryButtonEnabled = !string.IsNullOrWhiteSpace(title.Text);
        title.TextChanged += (_, _) => dialog.IsPrimaryButtonEnabled = !string.IsNullOrWhiteSpace(title.Text);
        if (await dialog.ShowAsync() == ContentDialogResult.Primary)
            await ChangeLibraryAsync(row is null
                ? new HomeLibraryChangeAdd(Author: author.Text, Key: key.Text, Venue: venue.Text, Notes: notes.Text, Title: title.Text, Year: year.Text)
                : new HomeLibraryChangeEdit(Author: author.Text, Key: key.Text, Venue: venue.Text, Item: row.Item, Notes: notes.Text,
                    Revision: row.Revision, Title: title.Text, Year: year.Text));

        TextBox AddField(string label, string? value)
        {
            var field = new TextBox { Header = label, Text = value ?? "", IsSpellCheckEnabled = false };
            fields.Children.Add(field);
            return field;
        }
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
        string searchText = librarySearch?.Text ?? libraryQuery.Query;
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

    private async Task ImportLibraryAsync(HomeLibraryWords words)
    {
        if (model is not { } loaded || busy)
            return;
        try
        {
            if (LibraryFilePicker.Pick(this, loaded.LibraryImportExtensions, null, button: words.ImportFiles) is { } path)
                await ChangeLibraryAsync(new HomeLibraryChangeImportFiles([path]));
        }
        catch (COMException)
        {
            ShowProblem(SettingsDeclaration.Text("requestFailed"));
        }
    }

    private bool IsLibraryDrop(string path) =>
        model?.LibraryImportExtensions.Contains(Path.GetExtension(path).TrimStart('.'), StringComparer.OrdinalIgnoreCase) == true;

    private Task ChangeLibraryAsync(HomeLibraryChange change) => RunAsync(client => ApplyLibraryChangeAsync(client, change));

    private async Task ApplyLibraryChangeAsync(PickerEngine client, HomeLibraryChange change)
    {
        if (await JobAsync(client, new HomeWorkLibraryChange(change)) is not HomeResultLibraryChanged changed)
            return;
        LibraryStatus.Text = changed.Message;
        chosen.Clear();
        libraryQuery = libraryQuery with { Selected = changed.Item };
        await ReadLibraryBrowseAsync(client);
        await ReadOverviewAsync(client);
    }
}
