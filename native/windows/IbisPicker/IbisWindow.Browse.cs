using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using System.Runtime.InteropServices;

namespace IbisPicker;

public sealed partial class IbisWindow
{
    private HomeLibraryQuery libraryQuery = new(Query: "", Trash: false);
    private HomeLibraryView? libraryView;
    private AutoSuggestBox? librarySearch;
    private ListView? libraryRows;
    private StackPanel? libraryList;
    private StackPanel? libraryDetails;
    private Grid? libraryBody;
    private StackPanel? libraryFilters;
    private TextBlock? librarySummary;
    private TextBlock? libraryStatus;
    private bool drawingLibrary;
    private bool showLibraryDetails;
    // Allow both panes 340 effective pixels, including space for the detail actions.
    private bool NarrowLibrary => LibraryBrowser.ActualWidth < 680;
    private bool librarySourceAvailable;

    private async Task ReadLibraryBrowseAsync(PickerEngine client)
    {
        var view = await client.HomeBrowseAsync(new(client.InterfaceLanguage, libraryQuery), closing.Token);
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
        search.QuerySubmitted += async (_, args) => await FilterLibraryAsync(libraryQuery with { Query = args.QueryText, SavedSearch = null });

        var commands = new CommandBar { DefaultLabelPosition = CommandBarDefaultLabelPosition.Right };
        AddLibraryCommand(commands, "LibraryAdd", words.Add, Symbol.Add, () => EditLibraryAsync(words, null));
        AddLibraryCommand(commands, "LibraryImportFiles", words.ImportFiles, Symbol.OpenFile, () => ImportLibraryAsync(words));
        AddLibraryCommand(commands, "LibraryNewCollection", words.NewCollection, Symbol.Folder, () => NameLibraryAsync(words, false));
        AddLibraryCommand(commands, "LibrarySaveSearch", words.SaveSearch, Symbol.Save, () => NameLibraryAsync(words, true));

        libraryStatus = ReviewText("");
        libraryStatus.Visibility = Visibility.Collapsed;
        AutomationProperties.SetLiveSetting(libraryStatus, AutomationLiveSetting.Polite);
        libraryFilters = new StackPanel { Spacing = DesignTokens.GapTight };
        librarySummary = ReviewText("");
        AutomationProperties.SetLiveSetting(librarySummary, AutomationLiveSetting.Polite);
        libraryRows = new ListView
        {
            MaxHeight = 420, HorizontalContentAlignment = HorizontalAlignment.Stretch, IsItemClickEnabled = true,
        };
        AutomationProperties.SetName(libraryRows, LibraryTitle.Text);
        libraryRows.SelectionChanged += async (_, _) =>
        {
            if (!drawingLibrary && libraryRows.SelectedItem is ListViewItem { Tag: HomeLibraryRow row })
                await SelectLibraryRowAsync(row, words);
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
        libraryRows.ItemClick += async (_, args) =>
        {
            if (args.ClickedItem is FrameworkElement { Tag: HomeLibraryRow row })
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
        LibraryBrowser.Children.Add(libraryStatus);
        LibraryBrowser.Children.Add(libraryBody);
    }

    private async Task SelectLibraryRowAsync(HomeLibraryRow row, HomeLibraryWords words)
    {
        if (busy)
            return;
        showLibraryDetails = true;
        if (libraryView?.Selected is { } selected && Equals(selected.Item, row.Item))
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
        librarySearch!.Text = libraryQuery.Query;
        libraryFilters!.Children.Clear();
        var groups = new PickerFooter();
        var states = new PickerFooter();
        libraryFilters.Children.Add(groups);
        libraryFilters.Children.Add(states);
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
        AddLibraryFilter(states, words.Pdf, new (HomeLibraryPdf?, string)[]
        {
            (HomeLibraryPdf.With, words.WithPdf), (HomeLibraryPdf.Without, words.WithoutPdf),
        }, libraryQuery.Pdf, words.All, value => libraryQuery with { Pdf = value, SavedSearch = null });
        var trash = new CheckBox { Content = words.Trash, IsChecked = libraryQuery.Trash };
        AutomationProperties.SetAutomationId(trash, "LibraryTrash");
        trash.Click += async (_, _) => await FilterLibraryAsync(libraryQuery with { Trash = trash.IsChecked == true, SavedSearch = null });
        states.Children.Add(trash);

        librarySummary!.Text = view.Summary;
        libraryRows!.Items.Clear();
        foreach (var row in view.Rows)
        {
            var content = new StackPanel { Spacing = DesignTokens.GapTight, Tag = row };
            content.Children.Add(new TextBlock { Text = row.Title, TextWrapping = TextWrapping.Wrap });
            var metadata = string.Join(" · ", new[] { row.Author, row.Year, row.HasPdf ? words.Pdf : "" }.Where(value => value.Length != 0));
            if (metadata.Length > 0)
                content.Children.Add(new TextBlock { Text = metadata, TextWrapping = TextWrapping.Wrap });
            var item = new ListViewItem { Content = content, Tag = row };
            AutomationProperties.SetAutomationId(item, "LibraryRow");
            AutomationProperties.SetName(item, metadata.Length == 0 ? row.Title : $"{row.Title} · {metadata}");
            libraryRows.Items.Add(item);
            if (Equals(row.Item, libraryQuery.Selected))
                libraryRows.SelectedItem = item;
        }
        drawingLibrary = false;
        DrawLibraryDetails(view.Selected, words);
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
            if (box.SelectedIndex >= 0)
                await FilterLibraryAsync(update(options[box.SelectedIndex].Id));
        };
        group.Children.Add(box);
    }

    private Task FilterLibraryAsync(HomeLibraryQuery query) => RunAsync(async client =>
    {
        var current = libraryQuery;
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
            foreach (var value in new[] { row.Author, row.Year }.Where(value => value.Length > 0))
                detail.Children.Add(ReviewText(value));
            if (row.Notes.Length > 0)
            {
                var notes = ReviewText(row.Notes);
                AutomationProperties.SetAutomationId(notes, "LibraryNotes");
                detail.Children.Add(notes);
            }
            var actions = new PickerFooter();
            detail.Children.Add(actions);
            if (libraryQuery.Trash)
            {
                AutomationProperties.SetAutomationId(
                    AddLibraryButton(actions, words.Restore, () => ChangeLibraryAsync(new HomeLibraryChangeRestore(row.Item, row.Revision))),
                    "LibraryRestore");
            }
            else
            {
                var cite = AddLibraryButton(actions, words.Cite, () => RunAsync(async client =>
                {
                    if (await JobAsync(client, new HomeWorkCopyCitation([row.Item], null)) is HomeResultCopied copied &&
                        CopyText(copied.Text, copied.Html, copied.Rtf))
                    {
                        libraryStatus!.Text = copied.Message;
                        libraryStatus.Visibility = Visibility.Visible;
                        FrameworkElementAutomationPeer.CreatePeerForElement(libraryStatus)
                            ?.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
                    }
                }));
                AutomationProperties.SetAutomationId(cite, "LibraryCite");
                if (row.HasPdf)
                {
                    AddLibraryButton(actions, words.Pdf, () => RunAsync(async client =>
                    {
                        if (await JobAsync(client, new HomeWorkOpenReference(row.Item)) is HomeResultOpen opened)
                        {
                            var uri = new Uri(opened.Uri);
                            if (uri.IsFile)
                                await OpenDocumentAsync(uri.LocalPath);
                            else
                                await OpenLinkAsync(opened.Uri);
                        }
                    }));
                }
                AutomationProperties.SetAutomationId(
                    AddLibraryButton(actions, words.Edit, () => EditLibraryAsync(words, row)), "LibraryEdit");
                AutomationProperties.SetAutomationId(
                    AddLibraryButton(actions, words.MoveToTrash, () => ChangeLibraryAsync(new HomeLibraryChangeTrash(row.Item, row.Revision))),
                    "LibraryMoveToTrash");
                var collections = libraryView!.Collections.Where(choice => !row.Collections.Contains(choice.Id)).ToArray();
                if (collections.Length > 0)
                {
                    var button = new Button { Content = words.AddToCollection };
                    detail.Children.Add(button);
                    var menu = new MenuFlyout();
                    foreach (var choice in collections)
                    {
                        var item = new MenuFlyoutItem { Text = choice.Title };
                        item.Click += async (_, _) => await ChangeLibraryAsync(
                            new HomeLibraryChangeAddToCollection(Collection: choice.Id, Item: row.Item, Revision: row.Revision));
                        menu.Items.Add(item);
                    }
                    button.Flyout = menu;
                }
            }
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
                    control.IsEnabled = !busy;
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
                ? new HomeLibraryChangeAdd(Author: author.Text, Notes: notes.Text, Title: title.Text, Year: year.Text)
                : new HomeLibraryChangeEdit(Author: author.Text, Item: row.Item, Notes: notes.Text,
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
        if (changed.Item is { } item)
            libraryQuery = libraryQuery with { Selected = item };
        await ReadLibraryBrowseAsync(client);
        if (!editingLibrary) await BrowseAsync(client);
    }
}
