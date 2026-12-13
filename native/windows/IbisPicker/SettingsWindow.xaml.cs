using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.Graphics;
using Windows.System;

namespace IbisPicker;

/// <summary>
/// Settings as Windows draws them: a page per engine pane, a card per row,
/// and a search over every row's words. The engine declares the panes, rows
/// and words; this window only lays them out and sends what the person changes.
/// </summary>
public sealed partial class SettingsWindow : Window
{
    private readonly Dictionary<SettingsPageId, (NavigationViewItem Item, Grid Content)> pages = [];
    private readonly Dictionary<SettingsRowId, SearchHit> rows = [];
    private readonly Func<string, Task<SettingsHit[]?>> search;
    private readonly Func<Task<bool>> copyDiagnostics;
    private readonly Action<SettingsResult> confirmSaved;
    private readonly Action<PickerFix> repairLibrary;
    private readonly Dictionary<SettingsPageId, string> titles = [];
    private static SettingsPageId? lastPage;
    private NavigationViewItem? displayedPageItem;
    private long searchRevision;
    private StackPanel? previewShortcuts;
    internal SettingsRows Rows { get; }

    internal SettingsWindow(Action<SettingsRows, SettingsChangeRequest> submit, Action<Window, SettingsRows, string?> chooseFile,
        Action reloadLibrary, OpeningShortcutHost opening, Func<string, Task<SettingsHit[]?>> search, Action<SettingsRows> openFile,
        Func<Task<bool>> copyDiagnostics, Action<SettingsResult> confirmSaved)
    {
        InitializeComponent();
        SettingsDeclaration.Mirror(this);
        this.search = search;
        this.copyDiagnostics = copyDiagnostics;
        this.confirmSaved = confirmSaved;
        Rows = new SettingsRows(this, Status, submit, chooseFile, reloadLibrary, opening, openFile: openFile);
        repairLibrary = fix =>
        {
            if (fix == PickerFix.ReloadLibrary)
                reloadLibrary();
            else
                chooseFile(this, Rows, fix == PickerFix.LocateLibrary ? Rows.LibraryPath : null);
        };
        WindowChrome.Extend(this, WindowTitleBar, Text("settingsWindow"), tall: true);
        SearchBox.PlaceholderText = SettingsDeclaration.Text("settingsSearch");
        AutomationProperties.SetName(SearchBox, SearchBox.PlaceholderText);
        AboutButton.Content = Text("about");
        BuildPages();
        // About and the version fit only an open sidebar; folded to icons, the sidebar leaves them out.
        Navigation.RegisterPropertyChangedCallback(NavigationView.IsPaneOpenProperty, (_, _) =>
            PaneFooterContent.Visibility = Navigation.IsPaneOpen ? Visibility.Visible : Visibility.Collapsed);
        Activated += (_, args) =>
        {
            if (args.WindowActivationState != WindowActivationState.Deactivated)
                FocusLayoutWhenNothingIs();
        };
        Closed += (_, _) => Rows.Close();
    }

    /// <summary>A row the search finds, and what it brings into view.</summary>
    private sealed record SearchHit(SettingsPageId Page, string Label, FrameworkElement Card, Control? Focus, Expander? Fold = null)
    {
        public override string ToString() => Label;
    }

    private static string Text(string id) => SettingsDeclaration.Text(id);

    internal void ShowPreviewKeys(IReadOnlyList<WinPreviewShortcut> keys)
    {
        if (previewShortcuts is not { } section || keys.Count == 0)
            return;
        section.Children.Clear();
        var title = new TextBlock
        {
            Text = Text("preview-shortcuts"), Style = Style("BodyStrongTextBlockStyle"),
            Margin = new Thickness(1, 12, 0, 4),
        };
        AutomationProperties.SetHeadingLevel(title, AutomationHeadingLevel.Level2);
        section.Children.Add(title);
        foreach (var key in keys)
        {
            var card = new CommunityToolkit.WinUI.Controls.SettingsCard { Header = key.Title };
            card.Content = new TextBlock { Text = key.Label, FlowDirection = FlowDirection.LeftToRight };
            section.Children.Add(card);
        }
    }

    private static Style Style(string key) => (Style)Application.Current.Resources[key];

    // Narrow, the sidebar folds away and its button moves into the title bar, as Windows Settings does.
    private void UpdatePaneToggle(NavigationView sender, NavigationViewDisplayModeChangedEventArgs args) =>
        WindowTitleBar.IsPaneToggleButtonVisible = args.DisplayMode == NavigationViewDisplayMode.Minimal;

    private void TitleBarPaneToggleRequested(TitleBar sender, object args) => Navigation.IsPaneOpen = !Navigation.IsPaneOpen;

    private void TitleBarBackRequested(TitleBar sender, object args)
    {
        DismissSearch();
        PopDetail();
    }

    private void ShowBack(bool visible) => WindowTitleBar.IsBackButtonVisible = visible;

    private void RevealSelectedPage(NavigationView sender, object args)
    {
        if (sender.DisplayMode == NavigationViewDisplayMode.Minimal && sender.SelectedItem is NavigationViewItem item)
            item.StartBringIntoView();
    }

    private void BuildPages()
    {
        Rows.Navigate = ShowPage;
        Rows.ShowDetail = ShowDetail;
        Rows.ZoteroWeb = () =>
        {
            ShowPage(SettingsPageId.Libraries);
            ShowDetail(new SettingsDetailTargetZoteroWeb());
        };
        foreach (var page in SettingsDeclaration.Pages)
        {
            string title = Text(page.Title);
            // The page title stays above the scrolling rows, as Windows Settings pins it. Both keep to the left
            // edge, with the content at most 600 wide.
            var content = new StackPanel
            {
                Padding = new Thickness(24, 0, 24, 24), Spacing = 4,
            };
            titles[page.Id] = title;
            foreach (var group in page.Groups)
            {
                // The rarer settings fold into one expander under the page's everyday ones, as Windows Settings does.
                Panel target = content;
                Expander? fold = null;
                if (group.Collapsed)
                {
                    var inner = new StackPanel { Spacing = 4 };
                    // Its title, and the group's line under it, as Windows Settings writes an expander.
                    var header = new StackPanel { Padding = new Thickness(0, 8, 0, 8) };
                    header.Children.Add(new TextBlock { Text = Text(group.Title ?? "settings-more") });
                    if (group.Footer is { } line)
                    {
                        var caption = Themed.SecondaryText("CaptionTextBlockStyle");
                        caption.Text = Text(line);
                        caption.TextWrapping = TextWrapping.Wrap;
                        header.Children.Add(caption);
                    }
                    fold = new Expander
                    {
                        Header = header,
                        Content = inner,
                        HorizontalAlignment = HorizontalAlignment.Stretch,
                        HorizontalContentAlignment = HorizontalAlignment.Stretch,
                        Margin = new Thickness(0, 12, 0, 0),
                    };
                    AutomationProperties.SetName(fold, Text(group.Title ?? "settings-more"));
                    content.Children.Add(fold);
                    target = inner;
                }
                else if (group.Title is { } groupTitle)
                {
                    var subheading = new TextBlock
                    {
                        Text = Text(groupTitle),
                        Style = Style("BodyStrongTextBlockStyle"),
                        Margin = new Thickness(1, 12, 0, 4),
                    };
                    AutomationProperties.SetHeadingLevel(subheading, AutomationHeadingLevel.Level2);
                    content.Children.Add(subheading);
                }
                SettingsPreference? previous = null;
                foreach (var row in group.Rows)
                {
                    // A row that only works while the switch above it is on sits indented under it.
                    bool follows = row.EnabledWhen is SettingsCondition.On condition && previous == condition.Key;
                    previous = row.Binding is SettingsBinding.Preference bound ? bound.Key : null;
                    if (row.Control is SettingsControl.Detail { Button: null } detail)
                    {
                        var view = DetailContent(detail.Target, inline: true);
                        target.Children.Add(view);
                        rows[row.Id] = new SearchHit(page.Id, Text(row.Label), view, null, fold);
                        continue;
                    }
                    if (Rows.Add(row, target) is not { } rendered)
                        continue;
                    if (follows)
                        rendered.Card.Margin = new Thickness(24, rendered.Card.Margin.Top, rendered.Card.Margin.Right, rendered.Card.Margin.Bottom);

                    rows[row.Id] = new SearchHit(page.Id, Text(row.Label), rendered.Card, rendered.Focus, fold);
                }
                if (fold is null && group.Footer is { } footer)
                {
                    var note = Themed.SecondaryText("CaptionTextBlockStyle");
                    note.Text = Text(footer);
                    note.TextWrapping = TextWrapping.Wrap;
                    note.Margin = new Thickness(1, 4, 0, 0);
                    content.Children.Add(note);
                }
            }

            if (page.Id == SettingsPageId.Shortcuts)
            {
                previewShortcuts = new StackPanel { Spacing = 4 };
                content.Children.Add(previewShortcuts);
            }
            var label = new TextBlock
            {
                Text = title,
                TextWrapping = TextWrapping.Wrap,
                Margin = new Thickness(0, 4, 0, 4),
            };
            AutomationProperties.SetAccessibilityView(label, AccessibilityView.Raw);
            var item = new NavigationViewItem
            {
                Content = label,
                Tag = page.Id,
                Icon = new SymbolIcon(Enum.TryParse<Symbol>(page.Symbol, out var symbol) ? symbol : Symbol.Setting),
            };
            AutomationProperties.SetName(item, title);
            if (page.Id == SettingsPageId.About)
                Navigation.FooterMenuItems.Add(item);
            else if (page.Parent is null)
                Navigation.MenuItems.Add(item);
            pages[page.Id] = (item, FrameSettingsContent(content));
        }
        Navigation.SelectedItem = lastPage is { } id && pages.TryGetValue(id, out var pageToShow)
            ? pageToShow.Item : Navigation.MenuItems.FirstOrDefault();
    }

    private static Grid FrameSettingsContent(UIElement content)
    {
        // Keep the padded 600-wide column on the left and let it shrink with the viewport.
        var frame = new Grid();
        frame.ColumnDefinitions.Add(new ColumnDefinition { MaxWidth = 648 });
        frame.Children.Add(content);
        return frame;
    }

    private void PageSelected(NavigationView sender, NavigationViewSelectionChangedEventArgs args)
    {
        // SelectPage already displayed the page for its own selection, which may be reported later.
        if (args.SelectedItem is NavigationViewItem { Tag: SettingsPageId id } item &&
            ReferenceEquals(item, sender.SelectedItem) && item != displayedPageItem)
        {
            DismissSearch();
            DisplayPage(id);
        }
    }

    private void ShowPage(SettingsPageId id)
    {
        DismissSearch();
        SelectPage(id);
    }

    private void SelectPage(SettingsPageId id)
    {
        if (!pages.ContainsKey(id))
            return;
        DisplayPage(id);
        Navigation.SelectedItem = displayedPageItem;
    }

    private void DisplayPage(SettingsPageId id)
    {
        detailPath.Clear();
        activePage = id;
        var parent = SettingsDeclaration.Pages.First(p => p.Id == id).Parent;
        displayedPageItem = pages[parent ?? id].Item;
        ShowBack(parent is not null);
        lastPage = parent ?? id;
        PageTitle.Text = titles[id];
        Layout.Content = pages[id].Content;
        Layout.ChangeView(null, 0, null, disableAnimation: true);
    }

    private void DismissSearch()
    {
        ++searchRevision;
        SearchBox.ItemsSource = null;
        SearchBox.IsSuggestionListOpen = false;
    }

    /// <summary>The engine ranks the rows a search finds, the same way on every system.</summary>
    private async void SearchChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args)
    {
        if (args.Reason != AutoSuggestionBoxTextChangeReason.UserInput)
            return;
        // Typing moves on from any search submitted before.
        long revision = ++searchRevision;
        string query = sender.Text.Trim();
        if (query.Length == 0)
        {
            sender.ItemsSource = null;
            return;
        }
        var hits = await Search(query);
        // A later search has the list.
        if (Rows.IsClosed || revision != searchRevision || sender.Text.Trim() != query)
            return;
        sender.ItemsSource = hits.Count > 0
            ? hits
            : new[] { Text("settingsNoResults").Replace("{IBIS_VALUE}", query) };
    }

    private async Task<List<SearchHit>> Search(string query)
    {
        var hits = await search(query) ?? [];
        return hits.Select(hit => rows.GetValueOrDefault(hit.Row)).OfType<SearchHit>().ToList();
    }

    private void SearchChosen(AutoSuggestBox sender, AutoSuggestBoxSuggestionChosenEventArgs args)
    {
        if (args.SelectedItem is not SearchHit)
            sender.Text = "";
    }

    private async void SearchSubmitted(AutoSuggestBox sender, AutoSuggestBoxQuerySubmittedEventArgs args)
    {
        long revision = ++searchRevision;
        var hit = args.ChosenSuggestion as SearchHit;
        if (hit is null && args.QueryText.Trim() is { Length: > 0 } query)
            hit = (await Search(query)).FirstOrDefault();
        // Only the latest search moves the page and the keyboard.
        if (hit is null || Rows.IsClosed || revision != searchRevision)
            return;
        SelectPage(hit.Page);
        // A row under More options shows once its expander opens. A page just shown loads its
        // expander first, and an expander opened before it loads stays shut, so open it then;
        // the row inside only loads once it is open.
        if (hit.Fold is { IsLoaded: false } pending)
        {
            void FoldLoaded(object sender, RoutedEventArgs loaded)
            {
                pending.Loaded -= FoldLoaded;
                if (revision == searchRevision)
                    pending.IsExpanded = true;
            }
            pending.Loaded += FoldLoaded;
        }
        else if (hit.Fold is { } fold)
            fold.IsExpanded = true;
        if (hit.Card.IsLoaded)
            DispatcherQueue.TryEnqueue(() => Reveal(hit, revision));
        else
        {
            // A page just shown lays out its rows first.
            void Loaded(object sender, RoutedEventArgs loaded)
            {
                hit.Card.Loaded -= Loaded;
                DispatcherQueue.TryEnqueue(() => Reveal(hit, revision));
            }
            hit.Card.Loaded += Loaded;
        }
    }

    private void Reveal(SearchHit hit, long revision)
    {
        if (Rows.IsClosed || revision != searchRevision)
            return;
        if (Navigation.DisplayMode == NavigationViewDisplayMode.Minimal)
            Navigation.IsPaneOpen = false;
        hit.Card.StartBringIntoView();
        if (hit.Focus is not { IsEnabled: true } control || !control.Focus(FocusState.Programmatic))
            FocusPage();
    }

    private void SizeOnOpen(object sender, RoutedEventArgs args)
    {
        Navigation.Loaded -= SizeOnOpen;
        double scale = Navigation.XamlRoot?.RasterizationScale ?? 1.0;
        // 840 by 540 on Windows, so the settings cards fit; resizable down to 560 by 400.
        var work = DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Nearest).WorkArea;
        AppWindow.ResizeClient(new SizeInt32(Math.Min((int)Math.Ceiling(LayoutTokens.SettingsWindowsWidth * scale), work.Width),
            Math.Min((int)Math.Ceiling((LayoutTokens.SettingsHeight + WindowTitleBar.ActualHeight) * scale), work.Height)));
        var size = AppWindow.Size;
        if (AppWindow.Presenter is OverlappedPresenter presenter)
        {
            // The presenter's limits count the title bar and frame.
            var client = AppWindow.ClientSize;
            presenter.PreferredMinimumWidth = (int)Math.Ceiling(LayoutTokens.SettingsMinWidth * scale) + size.Width - client.Width;
            presenter.PreferredMinimumHeight = (int)Math.Ceiling((LayoutTokens.SettingsMinHeight + WindowTitleBar.ActualHeight) * scale) + size.Height - client.Height;
        }
        AppWindow.Move(new PointInt32(work.X + Math.Max(0, (work.Width - size.Width) / 2),
            work.Y + Math.Max(0, (work.Height - size.Height) / 2)));
        FocusLayoutWhenNothingIs();
    }

    private void SettingsKeyDown(object sender, KeyRoutedEventArgs args)
    {
        if (args.Key == VirtualKey.Escape && !SearchBox.IsSuggestionListOpen && !Rows.LibraryMenuOpen && !Rows.Recording)
        {
            args.Handled = true;
            if (Navigation.DisplayMode == NavigationViewDisplayMode.Minimal && Navigation.IsPaneOpen)
                Navigation.IsPaneOpen = false;
            else
                Close();
        }
    }

    /// <summary>Escape closes the window only from inside it, so keep the keyboard there.</summary>
    private void FocusLayoutWhenNothingIs()
    {
        // Set on open by code, so no keyboard ring shows until a key is used.
        if (Navigation.XamlRoot is { } root && FocusManager.GetFocusedElement(root) is null)
            (Navigation.SelectedItem as Control)?.Focus(FocusState.Pointer);
    }

    private void FocusPage() => (Navigation.SelectedItem as Control)?.Focus(FocusState.Programmatic);

    internal void ChooseLibraryWhenReady()
    {
        ShowPage(SettingsPageId.Libraries);
        Rows.ChooseLibraryWhenReady();
    }

    private string? version;
    private string? buildCommit;

    private void ShowAbout(object sender, RoutedEventArgs args) => ShowAbout();

    internal void ShowAbout() => ShowPage(SettingsPageId.About);

    /// <summary>A page from the notification area's Help: the window lays out first.</summary>
    internal void ShowPageWhenReady(SettingsPageId page)
    {
        if (Navigation.IsLoaded)
            ShowPage(page);
        else
            Navigation.Loaded += (_, _) => DispatcherQueue.TryEnqueue(() => ShowPage(page));
    }

    /// <summary>One page's detail, opened from outside Settings, with Back to the page.</summary>
    internal void ShowDetailWhenReady(SettingsPageId page, SettingsDetailTarget target)
    {
        void Show()
        {
            ShowPage(page);
            ShowDetail(target);
        }
        if (Navigation.IsLoaded)
            Show();
        else
            Navigation.Loaded += (_, _) => DispatcherQueue.TryEnqueue(Show);
    }

    internal void ShowVersion(SettingsResult state)
    {
        string? shown = string.IsNullOrWhiteSpace(state.Version) ? null : state.Version;
        version = shown;
        buildCommit = state.BuildCommit;
        Version.Text = version is null ? "" : SettingsDeclaration.Text("aboutVersion", AboutDialog.VersionLine(version, buildCommit));
        Version.Visibility = version is null ? Visibility.Collapsed : Visibility.Visible;
    }
}
