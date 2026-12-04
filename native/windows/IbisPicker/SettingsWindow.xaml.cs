using CommunityToolkit.WinUI.Controls;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.Windows.Storage.Pickers;
using System.Runtime.InteropServices;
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
    private readonly Action<SettingsWindow, string> saveLibrary;
    private readonly Action<SettingsPreference, PreferenceValue> setPreference;
    private readonly Action reloadLibrary;
    private readonly Action<PickerActionId, string?> setKey;
    private readonly Func<string, Task<SettingsHit[]?>> search;
    private readonly Dictionary<SettingsPageId, (NavigationViewItem Item, StackPanel Content)> pages = [];
    private readonly Dictionary<SettingsRowId, SearchHit> rows = [];
    private readonly List<PreferenceRow> preferences = [];
    private readonly List<KeyRow> keys = [];
    private SettingsCard? libraryCard;
    private Button? libraryAction;
    private InfoBar? libraryMessage;
    private SettingsPreferences? saved;
    private PickerLibrary? library;
    private string[] libraryExtensions = [];
    private string? sourceProblem;
    private string? choiceProblem;
    private string? settingsProblem;
    private bool canEdit;
    private bool connected;
    private bool opening;
    private bool choosing;
    // Changes sent and not yet answered: until the last answer, a row keeps what the person set.
    private int unanswered;
    private bool applying;
    private bool closed;
    private bool chooseLibraryWhenReady;
    // The command whose button waits for a key, and the one last changed, whose row shows the engine's refusal.
    private PickerActionId? recording;
    private PickerActionId? asked;
    // Each typed change or submitted search, so an older answer moves nothing.
    private long searchRevision;

    internal SettingsWindow(Action<SettingsWindow, string> saveLibrary, Action<SettingsPreference, PreferenceValue> setPreference,
        Action<PickerActionId, string?> setKey, Func<string, Task<SettingsHit[]?>> search, Action reloadLibrary,
        bool shortcutRegistered)
    {
        this.saveLibrary = saveLibrary;
        this.setPreference = setPreference;
        this.setKey = setKey;
        this.search = search;
        this.reloadLibrary = reloadLibrary;
        InitializeComponent();
        SearchBox.PlaceholderText = SettingsDeclaration.Text("settingsSearch");
        AutomationProperties.SetName(SearchBox, SearchBox.PlaceholderText);
        BuildPages(shortcutRegistered);
        SystemBackdrop = new MicaBackdrop();
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "Tray.ico"));
        if (AppWindowTitleBar.IsCustomizationSupported())
            AppWindow.TitleBar.PreferredTheme = TitleBarTheme.UseDefaultAppMode;
        Activated += (_, args) =>
        {
            if (args.WindowActivationState != WindowActivationState.Deactivated)
                FocusLayoutWhenNothingIs();
        };
        Closed += (_, _) =>
        {
            closed = true;
            chooseLibraryWhenReady = false;
        };
        Navigation.PreviewKeyDown += RecordKey;
    }

    /// <summary>A row the search finds, and what it brings into view.</summary>
    private sealed record SearchHit(SettingsPageId Page, string Label, FrameworkElement Card, Control? Focus)
    {
        public override string ToString() => Label;
    }

    /// <summary>A picker command's key: its button records a new one, and Reset returns to the default.</summary>
    private sealed record KeyRow(PickerActionId Command, SettingsCard Card, Button Record, Button Reset, string HelpLine)
    {
        /// <summary>The saved primary key, as the button shows it.</summary>
        public string Shown { get; set; } = Text("shortcutNotAssigned");
    }

    /// <summary>A row that shows and changes one of the engine's preferences.</summary>
    private sealed record PreferenceRow(SettingsPreference Key, SettingsCondition? EnabledWhen, Control Control, Action<SettingsPreferences> Show);

    private static string Text(string id) => SettingsDeclaration.Text(id);

    private static Style Style(string key) => (Style)Application.Current.Resources[key];

    private void BuildPages(bool shortcutRegistered)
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
                    foreach (var element in Row(page.Id, row, shortcutRegistered))
                        content.Children.Add(element);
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

    /// <summary>One card for a row, drawn by its control kind. The engine declares here only the kinds Windows offers.</summary>
    private IEnumerable<UIElement> Row(SettingsPageId page, SettingsRow row, bool shortcutRegistered)
    {
        string label = Text(row.Label);
        string help = Text(row.Help);
        var card = new SettingsCard { Header = label, Description = Text(row.HelpLine) };
        AutomationProperties.SetHelpText(card, help);
        if (help != Text(row.HelpLine))
            ToolTipService.SetToolTip(card, help);

        SettingsPreference? key = null;
        row.Binding.Match(onPreference: preference => key = preference.Key, onNative: _ => { }, onAction: _ => { }, onPickerKey: _ => { });
        Control? focus = null;
        var extra = new List<UIElement>();
        row.Control.Match(
            onToggle: _ =>
            {
                if (key is not { } preference)
                    return;
                var toggle = new ToggleSwitch { IsEnabled = false };
                AutomationProperties.SetName(toggle, label);
                toggle.Toggled += (_, _) => Change(preference, new PreferenceValueBoolean(toggle.IsOn));
                preferences.Add(new PreferenceRow(preference, row.EnabledWhen, toggle, state => toggle.IsOn = Flag(state, preference)));
                card.Content = focus = toggle;
            },
            onChoice: choice =>
            {
                if (key is not { } preference)
                    return;
                var menu = new ComboBox { IsEnabled = false, MinWidth = 160 };
                foreach (var option in choice.Options)
                    menu.Items.Add(new ComboBoxItem { Content = Text(option.Label), Tag = option.Id });
                AutomationProperties.SetName(menu, label);
                menu.SelectionChanged += (_, _) =>
                {
                    if (menu.SelectedItem is ComboBoxItem { Tag: string id })
                        Change(preference, new PreferenceValueString(id));
                };
                preferences.Add(new PreferenceRow(preference, row.EnabledWhen, menu, state =>
                {
                    string value = Choice(state, preference);
                    menu.SelectedItem = menu.Items.OfType<ComboBoxItem>().FirstOrDefault(item => (string)item.Tag == value);
                }));
                card.Content = focus = menu;
            },
            onShortcut: shortcut =>
            {
                if (row.Binding is SettingsBinding.PickerKey { Command: var command })
                {
                    focus = KeyControls(command, card, label, Text(row.HelpLine));
                    return;
                }
                card.Content = new TextBlock { Text = "Ctrl+Shift+Y", Style = Style("BodyStrongTextBlockStyle") };
                if (!shortcutRegistered && shortcut.Unavailable is { } refusal)
                {
                    extra.Add(new InfoBar
                    {
                        IsOpen = true,
                        IsClosable = false,
                        Severity = InfoBarSeverity.Warning,
                        Message = Text(refusal),
                    });
                }
            },
            onLibrary: _ =>
            {
                libraryCard = card;
                card.HeaderIcon = new SymbolIcon(Symbol.Library);
                libraryAction = new Button { IsEnabled = false };
                libraryAction.Click += LibraryActionClicked;
                libraryMessage = new InfoBar { IsClosable = false };
                AutomationProperties.SetLiveSetting(libraryMessage, AutomationLiveSetting.Polite);
                extra.Add(libraryMessage);
                card.Content = focus = libraryAction;
            },
            onStatus: _ => { },
            onText: _ => { },
            onAction: _ => { });
        if (card.Content is null)
            yield break;

        rows[row.Id] = new SearchHit(page, label, card, focus);
        yield return card;
        foreach (var element in extra)
            yield return element;
    }

    /// <summary>A key row's buttons: the key, which records a new one when pressed, and Reset for a custom key.</summary>
    private Control KeyControls(PickerActionId command, SettingsCard card, string label, string helpLine)
    {
        var record = new Button { Content = Text("shortcutNotAssigned"), MinWidth = 120, IsEnabled = false };
        AutomationProperties.SetName(record, label);
        var reset = new Button { Content = Text("shortcuts-use-default"), Visibility = Visibility.Collapsed, IsEnabled = false };
        var row = new KeyRow(command, card, record, reset, helpLine);
        keys.Add(row);
        record.Click += (_, _) =>
        {
            // One change at a time: the engine answers each before the next.
            if (unanswered == 0)
                Record(recording == command ? null : command);
        };
        // A key waits only while its button has the keyboard.
        record.LostFocus += (_, _) =>
        {
            if (recording == command)
                Record(null);
        };
        reset.Click += (_, _) =>
        {
            if (unanswered == 0)
                ChangeKey(command, null);
        };
        card.Content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { reset, record } };
        return record;
    }

    private void Record(PickerActionId? command)
    {
        recording = command;
        foreach (var row in keys)
        {
            row.Record.Content = command == row.Command ? Text("recordShortcut") : row.Shown;
            AutomationProperties.SetItemStatus(row.Record, command == row.Command ? Text("recordShortcut") : row.Shown);
        }
    }

    /// <summary>The next key pressed while a button waits becomes that command's key; Escape alone cancels.</summary>
    private void RecordKey(object sender, KeyRoutedEventArgs args)
    {
        if (recording is not { } command)
            return;
        args.Handled = true;
        if (PickerKeys.IsModifier(args.Key) || args.KeyStatus.WasKeyDown)
            return;
        string? pressed = PickerKeys.Pressed(args.Key, args.KeyStatus.ScanCode);
        if (pressed == "Escape")
            Record(null);
        else
            // A key Windows cannot name goes to the engine as Windows calls it, so the engine's refusal says why.
            ChangeKey(command, pressed ?? args.Key.ToString());
    }

    private void ChangeKey(PickerActionId command, string? binding)
    {
        Record(null);
        if (saved is null || !canEdit || !connected || opening)
            return;
        asked = command;
        unanswered++;
        ShowStatus(null);
        setKey(command, binding);
    }

    /// <summary>Each key row shows the keys the engine saved, and the refusal of the last change under it.</summary>
    private void ShowKeys(SettingsResult state)
    {
        foreach (var row in keys)
        {
            var key = state.Keys.FirstOrDefault(key => key.Command == row.Command);
            row.Shown = key?.Keys.FirstOrDefault() is { } primary ? PickerKeys.Shown(primary) : Text("shortcutNotAssigned");
            bool custom = key?.Custom == true;
            // Reset goes once the default is back; the keyboard moves to the key itself.
            if (!custom && row.Reset.FocusState != FocusState.Unfocused)
                row.Record.Focus(FocusState.Programmatic);
            row.Reset.Visibility = custom ? Visibility.Visible : Visibility.Collapsed;
            row.Card.Description = asked == row.Command && state.KeyRefusal is { } refusal ? refusal : row.HelpLine;
        }
        if (state.KeyRefusal is { } said && FrameworkElementAutomationPeer.FromElement(Status) is { } peer)
            peer.RaiseNotificationEvent(AutomationNotificationKind.Other, AutomationNotificationProcessing.ImportantMostRecent, said, "SettingsKey");
        Record(recording);
    }

    private static bool Flag(SettingsPreferences state, SettingsPreference key) => key switch
    {
        SettingsPreference.Paste => state.Paste,
        SettingsPreference.GiveBackClipboard => state.GiveBackClipboard,
        SettingsPreference.LargerText => state.LargerText,
        _ => false,
    };

    private static string Choice(SettingsPreferences state, SettingsPreference key) => key switch
    {
        SettingsPreference.Appearance => AppearanceConverter.Wire(state.Appearance),
        SettingsPreference.Density => DensityConverter.Wire(state.Density),
        _ => "",
    };

    private void Change(SettingsPreference key, PreferenceValue value)
    {
        if (applying || saved is null)
            return;
        unanswered++;
        ShowStatus(null);
        setPreference(key, value);
    }

    /// <summary>Every preference row shows what the engine last confirmed, and changes only while it can be saved.</summary>
    private void UpdatePreferences()
    {
        applying = true;
        try
        {
            foreach (var row in preferences)
            {
                if (saved is { } state && unanswered == 0)
                    row.Show(state);
                bool condition = true;
                row.EnabledWhen?.Match(onOn: on => condition = saved is { } state && Flag(state, on.Key));
                row.Control.IsEnabled = saved is not null && canEdit && connected && !opening && condition;
            }
            // Not disabled while a change waits, so the keyboard stays on the row.
            bool editable = saved is not null && canEdit && connected && !opening;
            foreach (var row in keys)
            {
                row.Record.IsEnabled = editable;
                row.Reset.IsEnabled = editable;
            }
            if (!editable && recording is not null)
                Record(null);
        }
        finally
        {
            applying = false;
        }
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

    /// <summary>The engine ranks the rows a search finds, the same way on every system.</summary>
    private async void SearchChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args)
    {
        if (args.Reason != AutoSuggestionBoxTextChangeReason.UserInput)
            return;
        // Typing moves on from any search submitted before.
        searchRevision++;
        string query = sender.Text.Trim();
        if (query.Length == 0)
        {
            sender.ItemsSource = null;
            return;
        }
        var hits = await Search(query);
        // A later search has the list.
        if (closed || sender.Text.Trim() != query)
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
        if (hit is null || closed || revision != searchRevision)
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
        if (closed || revision != searchRevision)
            return;
        hit.Card.StartBringIntoView();
        if (hit.Focus is not { IsEnabled: true } control || !control.Focus(FocusState.Programmatic))
            FocusPage();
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
        if (args.Key == VirtualKey.Escape && !SearchBox.IsSuggestionListOpen)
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
        chooseLibraryWhenReady = !closed && !choosing && (connected || opening);
        OfferRequestedLibraryChoice();
    }

    private void OfferRequestedLibraryChoice()
    {
        if (!chooseLibraryWhenReady || libraryAction is not { IsEnabled: true } || !connected)
            return;
        chooseLibraryWhenReady = false;
        DispatcherQueue.TryEnqueue(() =>
        {
            if (!closed && libraryAction.IsEnabled && connected)
                _ = ChooseLibraryAsync();
        });
    }

    private async void LibraryActionClicked(object sender, RoutedEventArgs args) =>
        await ChooseLibraryAsync();

    private async Task ChooseLibraryAsync()
    {
        if (!connected)
        {
            reloadLibrary();
            return;
        }

        choosing = true;
        UpdateLibraryView();
        bool submitted = false;
        try
        {
            var picker = new FileOpenPicker(AppWindow.Id)
            {
                SuggestedStartLocation = PickerLocationId.DocumentsLibrary,
            };
            foreach (string extension in libraryExtensions)
                picker.FileTypeFilter.Add($".{extension}");

            var result = await picker.PickSingleFileAsync();
            if (result is not null && connected && canEdit && !closed)
            {
                submitted = true;
                saveLibrary(this, result.Path);
            }
        }
        catch (Exception error) when (error is COMException or UnauthorizedAccessException)
        {
            ShowLibraryProblem("The library chooser could not open. Try again.");
        }
        finally
        {
            if (!submitted)
                FinishLibraryChoice(restoreFocus: true);
        }
    }

    internal void FinishLibraryChoice(bool restoreFocus)
    {
        if (closed)
            return;

        choosing = false;
        UpdateLibraryView();
        if (restoreFocus)
        {
            DispatcherQueue.TryEnqueue(() =>
            {
                if (!closed && libraryAction is { IsEnabled: true } action)
                    action.Focus(FocusState.Programmatic);
            });
        }
    }

    internal void ShowLibrary(PickerLibrary? source, string? problem, bool isOpening, bool isConnected)
    {
        library = source;
        sourceProblem = problem;
        opening = isOpening;
        connected = isConnected;
        if (!connected && !opening)
            chooseLibraryWhenReady = false;
        UpdateLibraryView();
    }

    internal void ShowLibraryProblem(string? problem)
    {
        choiceProblem = problem;
        if (!closed)
            UpdateLibraryView();
    }

    private void UpdateLibraryView()
    {
        UpdatePreferences();
        if (libraryCard is null || libraryAction is null || libraryMessage is null)
            return;

        bool lastSource = library is not null && (!connected || opening ||
            (sourceProblem is not null && library.Condition == PickerLibraryCondition.Ready));
        libraryCard.Header = lastSource ? "Last opened library" : "Current library";
        libraryCard.Description = library?.Name ?? "No library chosen";
        string message = opening ? "Opening library…" :
            !connected ? "The engine is disconnected. Reconnect to use your library." :
            choiceProblem ?? sourceProblem ?? settingsProblem ?? "";
        libraryMessage.Message = message;
        libraryMessage.Severity = opening ? InfoBarSeverity.Informational : InfoBarSeverity.Warning;
        libraryMessage.IsOpen = message.Length > 0;
        libraryAction.Content = !connected ? "Reconnect engine" :
            library?.Condition == PickerLibraryCondition.Missing ? "Find…" : "Choose Library…";
        libraryAction.IsEnabled = !opening && !choosing && (!connected || (canEdit && libraryExtensions.Length > 0));
        FocusLayoutWhenNothingIs();
        OfferRequestedLibraryChoice();
    }

    internal void Show(SettingsResult state)
    {
        settingsProblem = null;
        unanswered = Math.Max(0, unanswered - 1);
        saved = state.Preferences;
        ShowKeys(state);
        if (unanswered == 0)
            asked = null;
        libraryExtensions = state.LibraryExtensions;
        Version.Text = string.IsNullOrWhiteSpace(state.Version) ? "" : $"Engine version {state.Version}";
        Version.Visibility = Version.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        ShowSelection("", editable: true);
    }

    internal void ShowOpening() => ShowSelection("", editable: false);

    internal void ShowFailure(string message)
    {
        // A change the engine refused goes back to what it last confirmed.
        unanswered = Math.Max(0, unanswered - 1);
        if (keys.Find(row => row.Command == asked) is { } row)
            row.Card.Description = Text("settingsSaveFailed");
        asked = null;
        if (canEdit)
            ShowSelection(message, editable: true);
        else
        {
            settingsProblem = message;
            chooseLibraryWhenReady = false;
            UpdateLibraryView();
        }
    }

    internal void ShowConnectionFailure() => ShowSelection("", editable: false);

    private void ShowSelection(string message, bool editable)
    {
        canEdit = editable;
        ShowStatus(message);
        UpdateLibraryView();
    }

    private void ShowStatus(string? message)
    {
        Status.Message = message ?? "";
        Status.IsOpen = !string.IsNullOrEmpty(message);
        if (Status.IsOpen && FrameworkElementAutomationPeer.FromElement(Status) is { } peer)
            peer.RaiseNotificationEvent(AutomationNotificationKind.Other, AutomationNotificationProcessing.ImportantMostRecent, Status.Message, "SettingsStatus");
    }
}
