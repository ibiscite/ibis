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
    private readonly Dictionary<(SettingsPageId, SettingsRowId), SearchHit> rows = [];
    private readonly Func<string, Task<SettingsHit[]?>> search;
    private readonly Func<Task<bool>> copyDiagnostics;
    private readonly Action<SettingsResult> confirmSaved;
    private readonly Action<PickerFix> repairLibrary;
    private readonly Dictionary<SettingsPageId, string> titles = [];
    private NavigationViewItem? displayedPageItem;
    private long searchRevision;
    private StackPanel? previewShortcuts;
    internal SettingsRows Rows { get; }
    internal event Action? DiscoveryPageChanged;
    internal bool ShowsLibrarySetup => activePage == SettingsPageId.Libraries;

    internal SettingsWindow(Action<SettingsRows, SettingsChangeRequest> submit, Action<Window, SettingsRows, string?> chooseFile,
        Action reloadLibrary, OpeningShortcutHost opening, Func<string, Task<SettingsHit[]?>> search, Action<SettingsRows> openFile,
        Func<Task<bool>> copyDiagnostics, Action<SettingsResult> confirmSaved)
    {
        InitializeComponent();
        // Keep search visible at the default window width, even below WinUI's default breakpoint.
        Navigation.ExpandedModeThresholdWidth = LayoutTokens.SettingsWindowsWidth;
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
        BuildPages();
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
            Margin = new Thickness(0, DesignTokens.GapGroup, 0, DesignTokens.GapTight),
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
        WindowTitleBar.IsPaneToggleButtonVisible = args.DisplayMode != NavigationViewDisplayMode.Expanded;

    private void TitleBarPaneToggleRequested(TitleBar sender, object args) => Navigation.IsPaneOpen = !Navigation.IsPaneOpen;

    private void TitleBarBackRequested(TitleBar sender, object args)
    {
        DismissSearch();
        PopDetail();
        // Hiding the focused Back button can return focus to the previous search.
        FocusPage();
    }

    private void ShowBack(bool visible) => WindowTitleBar.IsBackButtonVisible = visible;

    private void RevealSelectedPage(NavigationView sender, object args)
    {
        if (sender.DisplayMode != NavigationViewDisplayMode.Expanded && sender.SelectedItem is NavigationViewItem item)
            item.StartBringIntoView();
    }

    // Refresh on opening the menu so a changed library never inherits another's checkmark.
    private CommunityToolkit.WinUI.Controls.SettingsCard CommandPaletteCard()
    {
        var choose = new Button { Content = Text("choose") };
        AutomationProperties.SetName(choose, Text("commandPalette"));
        choose.Click += async (_, _) =>
        {
            choose.IsEnabled = false;
            try
            {
                using var engine = new PickerEngine(Path.Combine(AppContext.BaseDirectory, "ibis.exe"), true, SettingsDeclaration.Language);
                if (await engine.SystemActionAsync(new SystemActionSpotlightLibraries(), CancellationToken.None)
                    is not SystemActionResultSpotlightLibraries result || Rows.IsClosed)
                    return;
                var menu = new MenuFlyout();
                foreach (var library in result.Libraries)
                {
                    var item = new ToggleMenuFlyoutItem { Text = library.Name, IsChecked = library.Enabled };
                    item.Click += async (_, _) =>
                    {
                        try
                        {
                            using var client = new PickerEngine(Path.Combine(AppContext.BaseDirectory, "ibis.exe"), true, SettingsDeclaration.Language);
                            await client.CallAsync(EngineMethods.SystemSpotlightChange,
                                new SpotlightChangeRequest(item.IsChecked, library.Id), CancellationToken.None);
                        }
                        catch (Exception error) when (PickerWindow.IsEngineError(error)) { Failed(error); }
                    };
                    menu.Items.Add(item);
                }
                if (menu.Items.Count == 0)
                    menu.Items.Add(new MenuFlyoutItem { Text = Text("noLibrarySelected"), IsEnabled = false });
                menu.ShowAt(choose);
            }
            catch (Exception error) when (PickerWindow.IsEngineError(error)) { Failed(error); }
            finally { choose.IsEnabled = true; }
        };
        void Failed(Exception error)
        {
            if (!Rows.IsClosed)
                Rows.ShowProblem(error is PickerRequestException refusal ? refusal.Error.Text : Text("requestFailed"),
                    InfoBarSeverity.Error);
        }
        return new() { Header = Text("commandPalette"), Description = Text("commandPaletteHelp"), Content = choose };
    }

    private void BuildPages()
    {
        Rows.Navigate = ShowPage;
        Rows.ShowDetail = ShowDetail;
        Rows.CopyDiagnostics = async () =>
        {
            bool copied = await copyDiagnostics();
            if (!Rows.IsClosed)
                Rows.ShowProblem(Text(copied ? "diagnosticsCopied" : "requestFailed"),
                    copied ? InfoBarSeverity.Success : InfoBarSeverity.Warning);
        };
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
                Padding = new Thickness(DesignTokens.GapPage, 0, DesignTokens.GapPage, DesignTokens.GapPage), Spacing = DesignTokens.GapTight,
            };
            titles[page.Id] = title;
            foreach (var group in page.Groups)
            {
                // The rarer settings fold into one expander under the page's everyday ones, as Windows Settings does.
                Panel target = content;
                Expander? fold = null;
                if (group.Collapsed)
                {
                    var inner = new StackPanel { Spacing = DesignTokens.GapTight };
                    // Its title, and the group's line under it, as Windows Settings writes an expander.
                    var header = new StackPanel { Padding = new Thickness(0, DesignTokens.GapRelated, 0, DesignTokens.GapRelated) };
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
                        Margin = new Thickness(0, DesignTokens.GapGroup, 0, 0),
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
                        Margin = new Thickness(0, DesignTokens.GapGroup, 0, DesignTokens.GapTight),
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
                    if (row.Binding is not SettingsBinding.DetailLink && row.Control is SettingsControl.Detail { Button: null } detail)
                    {
                        var view = DetailContent(detail.Target, inline: true);
                        target.Children.Add(view);
                        rows[(page.Id, row.Id)] = new SearchHit(page.Id, Text(row.Label), view, null, fold);
                        continue;
                    }
                    if (Rows.Add(row, target) is not { } rendered)
                        continue;
                    if (follows)
                        rendered.Card.Margin = new Thickness(DesignTokens.GapPage, rendered.Card.Margin.Top, rendered.Card.Margin.Right, rendered.Card.Margin.Bottom);

                    rows[(page.Id, row.Id)] = new SearchHit(page.Id, Text(row.Label), rendered.Card, rendered.Focus, fold);
                    if (row.Id == SettingsRowId.SearchLibrary)
                        target.Children.Add(CommandPaletteCard());
                }
                if (group.Id == "appearance")
                {
                    var sample = new CommunityToolkit.WinUI.Controls.SettingsCard();
                    content.Children.Add(sample);
                    Rows.OnSaved = () =>
                    {
                        if (Rows.Saved is not { } saved)
                            return;
                        var look = saved.Preferences;
                        var result = new PickerResult(saved.AppearanceSample, showType: look.ShowItemType);
                        double scale = PickerWindow.ScaleFor(look.TextSize);
                        sample.Header = new TextBlock { Text = result.Row.Title, FontSize = DesignTokens.RowTitleText * scale, TextWrapping = TextWrapping.Wrap };
                        sample.Description = new TextBlock { Text = result.Byline, FontSize = DesignTokens.BylineText * scale, TextWrapping = TextWrapping.Wrap };
                        if (look.ShowItemType)
                            sample.HeaderIcon = new FontIcon { Glyph = result.Glyph };
                        else
                            sample.ClearValue(CommunityToolkit.WinUI.Controls.SettingsCard.HeaderIconProperty);
                        sample.MinHeight = look.Density == Density.Compact ? LayoutTokens.PickerCompactRow : LayoutTokens.PickerRow;
                        AutomationProperties.SetName(sample, $"{result.Row.Title} {result.Byline}");
                    };
                }
                if (fold is null && group.Footer is { } footer)
                {
                    var note = Themed.SecondaryText("CaptionTextBlockStyle");
                    note.Text = Text(footer);
                    note.TextWrapping = TextWrapping.Wrap;
                    note.Margin = new Thickness(0, DesignTokens.GapTight, 0, 0);
                    content.Children.Add(note);
                }
            }

            if (page.Id == SettingsPageId.Shortcuts)
            {
                previewShortcuts = new StackPanel { Spacing = DesignTokens.GapTight };
                content.Children.Add(previewShortcuts);
            }
            var label = new TextBlock
            {
                Text = title,
                TextWrapping = TextWrapping.Wrap,
                Margin = new Thickness(0, DesignTokens.GapTight, 0, DesignTokens.GapTight),
            };
            AutomationProperties.SetAccessibilityView(label, AccessibilityView.Raw);
            var item = new NavigationViewItem
            {
                Content = label,
                Tag = page.Id,
                Icon = new SymbolIcon(Enum.TryParse<Symbol>(page.Symbol, out var symbol) ? symbol : Symbol.Setting),
            };
            AutomationProperties.SetName(item, title);
            AutomationProperties.SetAutomationId(item, $"SettingsPage{page.Id}");
            pages[page.Id] = (item, FrameSettingsContent(content));
        }
        foreach (var page in SettingsDeclaration.Pages)
        {
            var item = pages[page.Id].Item;
            if (page.Id == SettingsPageId.About)
                Navigation.FooterMenuItems.Add(item);
            else
                Navigation.MenuItems.Add(item);
        }
        SelectPage(SettingsPageId.General);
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
        displayedPageItem = pages[id].Item;
        ShowBack(false);
        PageTitle.Text = titles[id];
        Layout.Content = pages[id].Content;
        Layout.ChangeView(null, 0, null, disableAnimation: true);
        DiscoveryPageChanged?.Invoke();
    }

    private void DismissSearch()
    {
        ++searchRevision;
        SearchBox.Header = null;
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
            sender.Header = null;
            sender.ItemsSource = null;
            return;
        }
        var hits = await Search(query);
        // A later search has the list.
        if (Rows.IsClosed || revision != searchRevision || sender.Text.Trim() != query)
            return;
        sender.Header = SettingsDeclaration.Text("settings-matching", query);
        sender.ItemsSource = hits.Count > 0
            ? hits
            : new[] { Text("settingsNoResults").Replace("{IBIS_VALUE}", query), Text("settings-clear-query") };
    }

    private async Task<List<SearchHit>> Search(string query)
    {
        var hits = await search(query) ?? [];
        return hits.Select(hit => rows.GetValueOrDefault((hit.Page, hit.Row))).OfType<SearchHit>().ToList();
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
        sender.IsSuggestionListOpen = false;
        sender.Header = null;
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
        if (Navigation.DisplayMode != NavigationViewDisplayMode.Expanded)
            Navigation.IsPaneOpen = false;
        hit.Card.StartBringIntoView();
        var control = hit.Focus is { IsEnabled: true } enabled ? enabled : FocusManager.FindFirstFocusableElement(hit.Card) as Control;
        if (control?.Focus(FocusState.Programmatic) != true && !hit.Card.Focus(FocusState.Programmatic))
            FocusPage();
    }

    private void SizeOnOpen(object sender, RoutedEventArgs args)
    {
        Navigation.Loaded -= SizeOnOpen;
        double scale = Navigation.XamlRoot?.RasterizationScale ?? 1.0;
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
            if (Navigation.DisplayMode != NavigationViewDisplayMode.Expanded && Navigation.IsPaneOpen)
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
}
