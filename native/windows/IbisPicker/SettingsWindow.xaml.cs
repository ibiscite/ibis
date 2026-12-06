using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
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
    private readonly Dictionary<SettingsPageId, (NavigationViewItem Item, StackPanel Content)> pages = [];
    private readonly Dictionary<SettingsRowId, SearchHit> rows = [];
    private readonly Func<string, Task<SettingsHit[]?>> search;
    private static SettingsPageId? lastPage;
    private long searchRevision;
    internal SettingsRows Rows { get; }

    internal SettingsWindow(Action<SettingsRows, SettingsChangeRequest> submit, Action<Window, SettingsRows, string?> chooseFile,
        Action reloadLibrary, OpeningShortcutHost opening, Func<string, Task<SettingsHit[]?>> search, Action<SettingsRows> openFile)
    {
        InitializeComponent();
        this.search = search;
        Rows = new SettingsRows(this, Status, submit, chooseFile, reloadLibrary, opening, openFile: openFile);
        SearchBox.PlaceholderText = SettingsDeclaration.Text("settingsSearch");
        AutomationProperties.SetName(SearchBox, SearchBox.PlaceholderText);
        AboutButton.Content = Text("about");
        BuildPages();
        SystemBackdrop = new MicaBackdrop();
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "Window.ico"));
        if (AppWindowTitleBar.IsCustomizationSupported())
            AppWindow.TitleBar.PreferredTheme = TitleBarTheme.UseDefaultAppMode;
        Activated += (_, args) =>
        {
            if (args.WindowActivationState != WindowActivationState.Deactivated)
                FocusLayoutWhenNothingIs();
        };
        Closed += (_, _) => Rows.Close();
    }

    /// <summary>A row the search finds, and what it brings into view.</summary>
    private sealed record SearchHit(SettingsPageId Page, string Label, FrameworkElement Card, Control? Focus)
    {
        public override string ToString() => Label;
    }

    private static string Text(string id) => SettingsDeclaration.Text(id);

    private static Style Style(string key) => (Style)Application.Current.Resources[key];

    private void BuildPages()
    {
        foreach (var page in SettingsDeclaration.Pages)
        {
            string title = Text(page.Title);
            var content = new StackPanel { Padding = new Thickness(24, 12, 24, 24), Spacing = 4, MaxWidth = 1000 };
            var heading = new TextBlock { Text = title, Style = Style("TitleTextBlockStyle"), Margin = new Thickness(0, 0, 0, 12) };
            AutomationProperties.SetHeadingLevel(heading, AutomationHeadingLevel.Level1);
            content.Children.Add(heading);
            foreach (var group in page.Groups)
            {
                if (group.Title is { } groupTitle)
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
                foreach (var row in group.Rows)
                {
                    if (row.Control is SettingsControl.AiApps)
                    {
                        var apps = new SettingsAiPane(row);
                        content.Children.Add(apps.View);
                        rows[row.Id] = new SearchHit(page.Id, Text(row.Label), apps.View, apps.Refresh);
                        continue;
                    }
                    if (Rows.Add(row, content) is not { } rendered)
                        continue;

                    rows[row.Id] = new SearchHit(page.Id, Text(row.Label), rendered.Card, rendered.Focus);
                }
                if (group.Footer is { } footer)
                {
                    content.Children.Add(new TextBlock
                    {
                        Text = Text(footer),
                        TextWrapping = TextWrapping.Wrap,
                        Style = Style("CaptionTextBlockStyle"),
                        Foreground = (Brush)Application.Current.Resources["TextFillColorSecondaryBrush"],
                        Margin = new Thickness(1, 4, 0, 0),
                    });
                }
            }

            var item = new NavigationViewItem
            {
                Content = title,
                Tag = page.Id,
                Icon = new SymbolIcon(Enum.TryParse<Symbol>(page.Symbol, out var symbol) ? symbol : Symbol.Setting),
            };
            Navigation.MenuItems.Add(item);
            pages[page.Id] = (item, content);
        }
        Navigation.SelectedItem = lastPage is { } id && pages.TryGetValue(id, out var pageToShow)
            ? pageToShow.Item : Navigation.MenuItems.FirstOrDefault();
    }

    private void PageSelected(NavigationView sender, NavigationViewSelectionChangedEventArgs args)
    {
        if (args.SelectedItem is NavigationViewItem { Tag: SettingsPageId id })
        {
            lastPage = id;
            Layout.Content = pages[id].Content;
            Layout.ChangeView(null, 0, null, disableAnimation: true);
        }
    }

    private void ShowPage(SettingsPageId id)
    {
        if (pages.TryGetValue(id, out var page))
            Navigation.SelectedItem = page.Item;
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
        ShowPage(hit.Page);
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
        hit.Card.StartBringIntoView();
        if (hit.Focus is not { IsEnabled: true } control || !control.Focus(FocusState.Programmatic))
            FocusPage();
    }

    private void SizeOnOpen(object sender, RoutedEventArgs args)
    {
        Navigation.Loaded -= SizeOnOpen;
        double scale = Navigation.XamlRoot?.RasterizationScale ?? 1.0;
        // Wide enough that a row's help sits on one line beside its control, as in Windows Settings.
        var work = DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Nearest).WorkArea;
        AppWindow.ResizeClient(new SizeInt32(Math.Min((int)Math.Ceiling(980 * scale), work.Width),
            Math.Min((int)Math.Ceiling(660 * scale), work.Height)));
        var size = AppWindow.Size;
        AppWindow.Move(new PointInt32(work.X + Math.Max(0, (work.Width - size.Width) / 2),
            work.Y + Math.Max(0, (work.Height - size.Height) / 2)));
        FocusLayoutWhenNothingIs();
    }

    private void SettingsKeyDown(object sender, KeyRoutedEventArgs args)
    {
        if (args.Key == VirtualKey.Escape && !SearchBox.IsSuggestionListOpen && !Rows.LibraryMenuOpen)
        {
            args.Handled = true;
            Close();
        }
    }

    /// <summary>Escape closes the window only from inside it, so keep the keyboard there.</summary>
    private void FocusLayoutWhenNothingIs()
    {
        if (Navigation.XamlRoot is { } root && FocusManager.GetFocusedElement(root) is null)
            FocusPage();
    }

    private void FocusPage() => (Navigation.SelectedItem as Control)?.Focus(FocusState.Programmatic);

    internal void ChooseLibraryWhenReady()
    {
        ShowPage(SettingsPageId.Libraries);
        Rows.ChooseLibraryWhenReady();
    }

    private string? version;
    private string? buildCommit;

    private async void ShowAbout(object sender, RoutedEventArgs args)
    {
        var icon = new Image
        {
            Source = new BitmapImage(new Uri("ms-appx:///Assets/AboutIcon.png")),
            Width = 80,
            Height = 80,
            HorizontalAlignment = HorizontalAlignment.Left,
        };
        AutomationProperties.SetAccessibilityView(icon, AccessibilityView.Raw);
        var body = new StackPanel { Spacing = 8 };
        body.Children.Add(icon);
        if (version is not null)
            body.Children.Add(new TextBlock { Text = Version.Text, TextWrapping = TextWrapping.Wrap });
        await new ContentDialog
        {
            XamlRoot = Navigation.XamlRoot,
            RequestedTheme = Navigation.RequestedTheme,
            Title = Text("about"),
            CloseButtonText = Text("closeWindow"),
            Content = body,
        }.ShowAsync();
    }

    internal void ShowVersion(SettingsResult state)
    {
        string? shown = string.IsNullOrWhiteSpace(state.Version) ? null : state.Version;
        // Settings rereads often; a fresh "Version copied." stays until the version changes.
        if (shown == version && state.BuildCommit == buildCommit && Version.Text.Length > 0)
            return;
        version = shown;
        buildCommit = state.BuildCommit;
        Version.Text = version is null ? "" : $"Engine version {version}";
        Version.Visibility = CopyVersionButton.Visibility = version is null ? Visibility.Collapsed : Visibility.Visible;
        CopyVersionButton.Content = SettingsDeclaration.Text("copyVersion");
    }

    /// <summary>One line for a bug report, as the Mac's Copy Version gives.</summary>
    private void CopyVersionClicked(object sender, RoutedEventArgs args)
    {
        if (version is null)
            return;
        bool copied;
        try
        {
            var data = new Windows.ApplicationModel.DataTransfer.DataPackage();
            string suffix = $"+{buildCommit}";
            string text = version.EndsWith(suffix, StringComparison.Ordinal) ? version[..^suffix.Length] : version;
            data.SetText(buildCommit is null ? version : $"{text} ({buildCommit})");
            Windows.ApplicationModel.DataTransfer.Clipboard.SetContent(data);
            copied = true;
        }
        catch (Exception error) when (error is System.Runtime.InteropServices.COMException or UnauthorizedAccessException)
        {
            copied = false;
        }
        string notice = SettingsDeclaration.Text(copied ? "versionCopied" : "versionCopyFailed");
        CopyVersionButton.Content = notice;
        if (Microsoft.UI.Xaml.Automation.Peers.FrameworkElementAutomationPeer.FromElement(CopyVersionButton) is { } peer)
            peer.RaiseNotificationEvent(Microsoft.UI.Xaml.Automation.Peers.AutomationNotificationKind.ActionCompleted,
                Microsoft.UI.Xaml.Automation.Peers.AutomationNotificationProcessing.ImportantMostRecent, notice, "CopyVersion");
    }
}
