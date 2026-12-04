using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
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
    private readonly List<SearchHit> rows = [];
    internal SettingsRows Rows { get; }

    internal SettingsWindow(Action<SettingsRows, SettingsChangeRequest> submit, Action<Window, SettingsRows, string?> chooseFile,
        Action reloadLibrary, bool shortcutRegistered)
    {
        InitializeComponent();
        Rows = new SettingsRows(this, Status, submit, chooseFile, reloadLibrary, shortcutRegistered);
        SearchBox.PlaceholderText = SettingsDeclaration.Text("settingsSearch");
        AutomationProperties.SetName(SearchBox, SearchBox.PlaceholderText);
        BuildPages();
        SystemBackdrop = new MicaBackdrop();
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "Tray.ico"));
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
    private sealed record SearchHit(SettingsPageId Page, string Label, string PageTitle, string Words, FrameworkElement Card, Control? Focus)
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
                    if (Rows.Add(row, content) is not { } rendered)
                        continue;

                    string label = Text(row.Label);
                    string words = string.Join(' ', new[] { label, Text(row.Help), Text(row.HelpLine), title }
                        .Concat(row.SearchWords.Select(Text))).ToLowerInvariant();
                    rows.Add(new SearchHit(page.Id, label, title, words, rendered.Card, rendered.Focus));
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
        Navigation.SelectedItem = Navigation.MenuItems.FirstOrDefault();
    }

    private void PageSelected(NavigationView sender, NavigationViewSelectionChangedEventArgs args)
    {
        if (args.SelectedItem is NavigationViewItem { Tag: SettingsPageId id })
        {
            Layout.Content = pages[id].Content;
            Layout.ChangeView(null, 0, null, disableAnimation: true);
        }
    }

    private void ShowPage(SettingsPageId id)
    {
        if (pages.TryGetValue(id, out var page))
            Navigation.SelectedItem = page.Item;
    }

    private void SearchChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args)
    {
        if (args.Reason != AutoSuggestionBoxTextChangeReason.UserInput)
            return;
        string query = sender.Text.Trim();
        if (query.Length == 0)
        {
            sender.ItemsSource = null;
            return;
        }
        var hits = Search(query).ToList();
        sender.ItemsSource = hits.Count > 0
            ? hits
            : new[] { Text("settingsNoResults").Replace("{IBIS_VALUE}", query) };
    }

    private IEnumerable<SearchHit> Search(string query)
    {
        var terms = query.ToLowerInvariant().Split(' ', StringSplitOptions.RemoveEmptyEntries);
        return rows.Where(row => terms.All(row.Words.Contains));
    }

    private void SearchChosen(AutoSuggestBox sender, AutoSuggestBoxSuggestionChosenEventArgs args)
    {
        if (args.SelectedItem is not SearchHit)
            sender.Text = "";
    }

    private void SearchSubmitted(AutoSuggestBox sender, AutoSuggestBoxQuerySubmittedEventArgs args)
    {
        var hit = args.ChosenSuggestion as SearchHit ?? Search(args.QueryText.Trim()).FirstOrDefault();
        if (hit is null)
            return;
        ShowPage(hit.Page);
        DispatcherQueue.TryEnqueue(() =>
        {
            hit.Card.StartBringIntoView();
            if (hit.Focus is not { IsEnabled: true } control || !control.Focus(FocusState.Programmatic))
                FocusPage();
        });
    }

    private void SizeOnOpen(object sender, RoutedEventArgs args)
    {
        Navigation.Loaded -= SizeOnOpen;
        double scale = Navigation.XamlRoot?.RasterizationScale ?? 1.0;
        AppWindow.ResizeClient(new SizeInt32((int)Math.Ceiling(760 * scale), (int)Math.Ceiling(520 * scale)));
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

    internal void ShowVersion(SettingsResult state)
    {
        Version.Text = string.IsNullOrWhiteSpace(state.Version) ? "" : $"Engine version {state.Version}";
        Version.Visibility = Version.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
    }
}
