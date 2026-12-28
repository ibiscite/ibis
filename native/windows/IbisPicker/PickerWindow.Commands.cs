using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Windows.System;

namespace IbisPicker;

// The engine names each command, whether it can run now and its keys on
// Windows, custom keys included. This picker runs the commands it has a
// place for and matches pressed keys against the engine's.
public sealed partial class PickerWindow
{
    private static readonly PickerKeyChord DefaultCommandsKey = new("k", [KeyModifier.Control]);
    private readonly Button noticeAction = new();
    private PickerScreen? screen;
    private SearchIcon searchIcon = SearchIcon.Bird;
    // Kept while the picker opens again: right after a citation that takes seconds, and typing doesn't wait.
    private PickerKeyChord? addKey;
    // A command's key pressed before the first answer, which brings the commands. Run then, never lost.
    private string? earlyKey;
    private PickerNotice? notice;
    private (ulong Opening, NoticePrompt Prompt)? reportedNotice;
    private PickerPalette? palette;
    private FlyoutBase? openFlyout;
    private bool menuOpen => openFlyout is not null;
    private bool actionsPressedByMouse;

    private PickerKeyChord[] EarlyCommandsKeys =>
        savedSettings?.Keys.FirstOrDefault(row => row.Command == PickerActionId.Actions)?.Keys ?? [DefaultCommandsKey];

    private void ConfigureCommands()
    {
        ActionsKey.Text = PickerKeys.Shown(DefaultCommandsKey);
        Layout.GotFocus += (_, _) => ShowReturnKey();
        Search.AddHandler(UIElement.PointerPressedEvent, new PointerEventHandler(ReportMouseInput), true);
        // Actions reports its mouse use once clicked: a tip shown on the press would move the button
        // out from under the pointer before the release, and the click would not happen.
        ActionsButton.AddHandler(UIElement.PointerPressedEvent,
            new PointerEventHandler((sender, args) => actionsPressedByMouse = IsMousePress(sender, args)), true);
        copiedScreenshotAction.Click += (_, _) => UseCopiedScreenshot();
        var copied = new MenuFlyoutItem { Text = SettingsDeclaration.Text("useCopiedScreenshot") };
        copied.Click += (_, _) => UseCopiedScreenshot();
        var images = new MenuFlyout { Items = { copied } };
        TrackFlyout(images);
        ScreenSearchTool.ContextFlyout = images;
        noticeAction.Click += (_, _) =>
        {
            if (notice is { } shown && CanActOnNotice(shown))
                ActOnNotice(shown);
        };
        NoticeBar.PointerEntered += (_, _) =>
        {
            pointerOnNotice = true;
            NoticeInteractionChanged();
        };
        NoticeBar.PointerExited += (_, _) =>
        {
            pointerOnNotice = false;
            NoticeInteractionChanged();
        };
        NoticeBar.GotFocus += (_, _) => NoticeInteractionChanged();
        NoticeBar.LostFocus += (_, _) => dispatcher.TryEnqueue(NoticeInteractionChanged);
        NoticeBar.CloseButtonClick += (_, _) =>
        {
            if (notice is { } shown && CanRun(PickerActionId.DismissNotice))
                DismissNotice(shown);
        };
    }

    private void TrackFlyout(FlyoutBase flyout)
    {
        flyout.Opening += (_, _) =>
        {
            openFlyout = flyout;
            // A flyout's content takes the picker's own light or dark, not the system's.
            if (flyout is Flyout { Content: FrameworkElement content })
                content.RequestedTheme = Layout.ActualTheme;
        };
        // WinUI can return focus to the search before Closed; keys typed from
        // then on belong to the picker.
        flyout.Closing += (_, _) =>
        {
            if (openFlyout == flyout)
                openFlyout = null;
        };
        flyout.Closed += (_, _) =>
        {
            if (openFlyout == flyout)
                openFlyout = null;
            dispatcher.TryEnqueue(() =>
            {
                // Inside the open citation, a reference's menu hands focus back to its row.
                if (!menuOpen && !detailsOpen && active && AppWindow.IsVisible && settingsWindow is null && Search.IsEnabled)
                    Search.Focus(FocusState.Programmatic);
                HideIfInactive();
            });
        };
    }

    /// <summary>The engine's screen for the current input: commands, labels and keys.</summary>
    private void ShowScreen(PickerState? state)
    {
        screen = state?.Screen;
        if (screen is not null)
            addKey = screen.AddKey;
        palette = state?.Palette;
        ShowSearchPrompt();
        ShowBands();
        var commands = Action(PickerActionId.Actions);
        Hint(ActionsButton, commands);
        ActionsKey.Text = (commands?.Keys ?? EarlyCommandsKeys).FirstOrDefault() is { } primary
            ? PickerKeys.Shown(primary) : "";
        AutomationProperties.SetAcceleratorKey(ActionsButton, ActionsKey.Text);
        if (commands is { } actions)
            ActionsLabel.Text = actions.Label.TrimEnd('…', '.');
        if (screen?.LookupLine is { } lookup)
            ToolTipService.SetToolTip(CopyCitation, lookup);
        else if (Action(PickerActionId.Deliver) is { } deliver)
        {
            // The primary names what Enter does; the Copy key copies instead.
            string? key = PickerKeys.Shown(deliver);
            string tip = key is null ? deliver.Label : $"{deliver.Label} ({key})";
            if (Action(PickerActionId.Copy) is { } copy && copy.Label != deliver.Label)
            {
                string? copyKey = PickerKeys.Shown(copy);
                tip += $"\n{SettingsDeclaration.Text("copyInstead")}";
                if (copyKey is not null) tip += $" ({copyKey})";
            }
            ToolTipService.SetToolTip(CopyCitation, tip);
        }
        if (screen is not null && earlyKey is not null)
            dispatcher.TryEnqueue(RunEarlyKey);
    }

    private void ShowReturnKey()
    {
        var focused = Layout.XamlRoot is { } root ? FocusManager.GetFocusedElement(root) : null;
        DeliveryKey.Opacity = !composing && mode == PickerMode.Results &&
            (screen?.LookupLine is not null || screen?.EnterAction == PickerEnterAction.Deliver)
            && (focused is not ButtonBase || ReferenceEquals(focused, CopyCitation)) ? 1 : 0;
        DeliveryCap.Opacity = DeliveryKey.Opacity;
    }

    private void RunEarlyKey()
    {
        if (earlyKey is not { } pressed || !AppWindow.IsVisible)
            return;
        // Only what opens something. A citation the person had not seen yet is never taken for them.
        var action = screen?.Actions.FirstOrDefault(action => PickerKeys.Has(action.Keys, pressed) && action.Id is PickerActionId.Format
            or PickerActionId.OpenIbisWindow or PickerActionId.AddReference or PickerActionId.ChooseLibrary
            or PickerActionId.KeyboardHelp or PickerActionId.SearchFromScreen or PickerActionId.ReopenLast);
        // The library may still be opening, and the command with it.
        if (action is { Enabled: false })
            return;
        earlyKey = null;
        if (action is null || !CanRun(action.Id))
            return;
        if (action.Id == PickerActionId.AddReference && !string.IsNullOrWhiteSpace(Search.Text))
            SubmitAct(new PickerIntentAddReference(Search.Text, null));
        else
            Run(action.Id, Search);
    }

    private void ShowSearchPrompt()
    {
        Search.PlaceholderText = formatOpen ? SettingsDeclaration.Text("searchFormats") : screen?.SearchPrompt ?? SettingsDeclaration.Text("search");
        AutomationProperties.SetName(Search, Search.PlaceholderText);
        ShowSearchTools();
    }

    private void ShowSearchMark(SearchIcon icon)
    {
        searchIcon = icon;
        UIElement? mark = formatOpen ? FormatMark : icon switch
        {
            SearchIcon.Bird => IbisSearchMark,
            SearchIcon.Magnifier => MagnifierMark,
            SearchIcon.None => null,
        };
        foreach (var child in SearchMarkSlot.Children)
            child.Visibility = child == mark ? Visibility.Visible : Visibility.Collapsed;
    }

    /// <summary>Search from Screen and Choose Library, named and enabled by the engine, while the search is empty.</summary>
    private void ShowSearchTools()
    {
        bool shown = !formatOpen && palette is null && Search.Text.Length == 0
            && !Collapses(CollapseRole.Tools);
        if (!shown && (ClipboardTool.FocusState != FocusState.Unfocused || ScreenSearchTool.FocusState != FocusState.Unfocused || LibraryTool.FocusState != FocusState.Unfocused))
            Search.Focus(FocusState.Programmatic);
        ClipboardTool.IsEnabled = Search.IsEnabled && !Practicing && editorRequest is null;
        string clipboardLabel = SettingsDeclaration.Text("suggestClipboard");
        AutomationProperties.SetName(ClipboardTool, clipboardLabel);
        ToolTipService.SetToolTip(ClipboardTool, clipboardLabel);
        SearchTools.Visibility = shown ? Visibility.Visible : Visibility.Collapsed;
        foreach (var (button, id) in new[] { (ScreenSearchTool, PickerActionId.SearchFromScreen), (LibraryTool, PickerActionId.ChooseLibrary) })
        {
            var action = Action(id);
            button.Opacity = action is null ? 0 : 1;
            button.IsHitTestVisible = action is not null;
            AutomationProperties.SetAccessibilityView(button, action is null
                ? Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw
                : Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Content);
            button.Tag = id;
            button.IsEnabled = CanRun(id);
            button.IsTabStop = shown && action is not null;
            if (action is not null)
                Hint(button, action);
        }
    }

    private void SearchToolClicked(object sender, RoutedEventArgs args)
    {
        if (sender is Button { Tag: PickerActionId id } button && CanRun(id))
            Run(id, button);
    }

    private static void Hint(Button button, PickerAction? action)
    {
        if (action is null)
            return;
        string key = PickerKeys.Shown(action) ?? "";
        AutomationProperties.SetName(button, action.AccessibleName);
        AutomationProperties.SetAcceleratorKey(button, key);
        ToolTipService.SetToolTip(button, key.Length == 0 ? action.Description : $"{action.Description} ({key})");
    }

    private PickerAction? Action(PickerActionId id) => screen?.Actions.FirstOrDefault(action => action.Id == id);

    private bool CanRun(PickerActionId id) =>
        Action(id) is { Enabled: true } && !closing.IsCancellationRequested;

    private void Run(PickerActionId id, Control? origin = null)
    {
        if (notice is { } shown && shown.Command == id)
        {
            ActOnNotice(shown);
            return;
        }
        Execute(id, origin);
    }

    /// <summary>The command itself, as its key runs it.</summary>
    private void Execute(PickerActionId id, Control? origin = null)
    {
        if (Action(id) is { Enabled: true, Intent: { } intent } && !Practicing)
        {
            if (intent is PickerIntentToggle && palette is not null)
                return;
            // The key opens the reference whose details have the keyboard.
            if (intent is PickerIntentOpenReference && palette is null)
                intent = new PickerIntentOpenReference(editor?.Target.Item ?? FocusedCitation()?.Item);
            SubmitAct(intent, clearSearch: intent is PickerIntentStartOver or PickerIntentClearSearch);
            if (intent is PickerIntentStartOver or PickerIntentClearSearch or PickerIntentReopenLast)
                Search.Focus(FocusState.Programmatic);
            return;
        }
        if (Action(id)?.Deliver is { } variant)
        {
            Press(variant);
            return;
        }
        switch (id)
        {
            case PickerActionId.Settings:
                OpenSettings(origin ?? ActionsButton);
                break;
            case PickerActionId.Actions:
                if (palette is null)
                    OpenCommands();
                else
                    SubmitAct(new PickerIntentClosePalette());
                Search.Focus(FocusState.Programmatic);
                break;
            case PickerActionId.LargerText:
            case PickerActionId.SmallerText:
            case PickerActionId.ResetTextSize:
                ChangeTextSize(id);
                break;
            case PickerActionId.OpenSource:
                OpenSource(openedLibrary?.File);
                break;
            case PickerActionId.FocusFooter:
                FooterTarget()?.Focus(FocusState.Keyboard);
                break;
            case PickerActionId.Practice:
                StartPractice();
                break;
            case PickerActionId.ChooseManuscript:
                ChooseManuscript();
                break;
            case PickerActionId.Library:
            case PickerActionId.ChooseLibrary:
                if (practiceOwner is { } welcome)
                {
                    HidePopup();
                    welcome.Progress(new WelcomeActionSkip());
                    welcome.Activate();
                    break;
                }
                if (Practicing)
                    EndPractice(reopen: true);
                ChooseLibrary(origin);
                break;
            case PickerActionId.LocateLibrary:
                LocatePickerLibrary();
                break;
            case PickerActionId.AllowPaste:
                // Windows has no Accessibility grant. The paste switch lives under Citing.
                ShowSettingsPage(SettingsPageId.Citing);
                break;
            case PickerActionId.AllowFileAccess:
                _ = PerformEffect(new PickerEffectOpen("ms-settings:privacy-broadfilesystemaccess"));
                break;
            case PickerActionId.Reload:
                ReloadLibrary();
                break;
            case PickerActionId.SuggestClipboard:
                SuggestClipboard(this, new RoutedEventArgs());
                break;
            case PickerActionId.ReadPagePhoto:
                ReadPagePhoto();
                break;
            case PickerActionId.SearchFromScreen:
                SearchFromScreen(Handle);
                break;
            case PickerActionId.Format:
                // The same key closes the chooser again, as its button does.
                if (!CloseFormats())
                    OpenFormats();
                break;
            case PickerActionId.WhyFormat:
                ExplainFormat();
                break;
            case PickerActionId.RowMenu:
                ShowTargetRowMenu();
                break;
            case PickerActionId.Page:
                // The same key folds the open citation away again.
                if (mode == PickerMode.Editor)
                    CloseDetails();
                else
                    EditDetails(FocusedCitation() ?? Action(id)?.EditTarget);
                break;
            case PickerActionId.Peek:
                TogglePeek();
                break;
            case PickerActionId.CitationDetails when CitationPreviewButton.Visibility == Visibility.Visible:
                // Opens or folds the citation, as clicking its shelf does.
                CitationPreviewClicked(CitationPreviewButton, new RoutedEventArgs());
                break;
            case PickerActionId.ClearSearch when Practicing:
                Search.Text = "";
                break;
            case PickerActionId.CopyOnlineResult:
                // A problem can cover the result while its command is still available.
                if (notice is { Dismissible: true, Prompt: null, AssistantOutput: null } result)
                    Copy(result.Copies?.CopyText ?? result.Text);
                break;
            case PickerActionId.AddReference:
                if (string.IsNullOrWhiteSpace(Search.Text))
                    OpenAddReference();
                else
                    SubmitAct(new PickerIntentAddReference(Search.Text, screen?.LookupSends));
                break;
            case PickerActionId.ResetPosition:
                PlacePopup(Handle, reset: true);
                FollowPeek();
                break;
            case PickerActionId.ShareReferences when shownState is { } selection:
                OpenIbisWindow()?.ShareReferences(selection.Citation, openedLibrary?.File);
                break;
            case PickerActionId.VerifyCitations:
            case PickerActionId.CheckCopiedCitation:
                CheckClipboardCitations(id);
                break;
            case PickerActionId.OpenIbisWindow:
                OpenIbisWindow();
                break;
            case PickerActionId.CheckLibrary:
                OpenIbisWindow(checkLibrary: true)?.CheckLibraryFromPicker(openedLibrary?.File);
                break;
            case PickerActionId.ReviewAiAdditions:
                OpenIbisWindow()?.ReviewAiAdditions();
                break;
            case PickerActionId.CitedSinceOpening:
                OpenIbisWindow(new HomeLibraryListIdCitedSinceOpening());
                break;
            case PickerActionId.KeyboardHelp:
                // Every key, where each can also be changed, as Help's Keyboard Shortcuts.
                ShowSettingsPage(SettingsPageId.Shortcuts);
                break;
            case PickerActionId.DismissNotice:
                if (notice is { } dismissed)
                    DismissNotice(dismissed);
                break;
            case PickerActionId.WordBibliography:
            case PickerActionId.WordRefresh:
            case PickerActionId.WordRestyle:
                _ = RunWordCommand(id);
                break;
        }
    }

    private async Task RunWordCommand(PickerActionId id)
    {
        // Only a format the engine offers for Restyle is a Word style. With a key format
        // the CLI keeps the document's style, or uses its default for a new document.
        string? format = Action(PickerActionId.WordRestyle)?.Enabled == true ? shownState?.Format : null;
        bool ready = await ReturnToWordAsync();
        if (closing.IsCancellationRequested)
            return;
        string report = ready ? await WordPane.DocumentAsync(id, format) : SettingsDeclaration.Text("picker-word-not-done");
        if (!closing.IsCancellationRequested)
            notificationArea?.Notify(report);
    }

    // VK_PROCESSKEY: Windows reports this key while an input method owns the keystroke.
    private const int VkProcessKey = 0xE5;

    private bool PickerOwnsKey(VirtualKey key)
    {
        if (key == VirtualKey.Escape)
            CancelDelivery();
        // While an input method composes, its keys are its own: Enter picks a candidate, arrows move
        // through them, Escape cancels the composition. The picker acts on none of them.
        return pickerDialog is null && !composing && (int)key != VkProcessKey;
    }

    // PreviewKeyDown sees Backspace before the search box handles text editing.
    private void PickerKeyDown(object sender, KeyRoutedEventArgs args)
    {
        if (!PickerOwnsKey(args.Key))
            return;
        // Alt held alone shows the Alt+number on each visible row; any other key ends the wait. Alt repeats.
        if (args.Key != VirtualKey.Menu)
            HoldNumbers(false);
        else if (!args.KeyStatus.WasKeyDown)
            HoldNumbers(!PickerKeys.IsDown(VirtualKey.Control) && !PickerKeys.IsDown(VirtualKey.Shift));
        if (RunKey(args))
            args.Handled = true;
        else if (!PickerKeys.IsModifier(args.Key))
            searchSelectionIsSeeded = false;
    }

    private void PickerKeyUp(object sender, KeyRoutedEventArgs args)
    {
        if (args.Key == VirtualKey.Menu)
            HoldNumbers(false);
    }

    private Microsoft.UI.Dispatching.DispatcherQueueTimer? numbersTimer;
    private void RefreshRowNumbers(object? sender, object args) => ShowRowNumbers(true);

    /// <summary>
    /// After half a second of Alt alone, each row Alt+1 to 9 reaches shows its key over the row buttons, as the Mac shows
    /// Command+number; letting go hides them. A quick Alt+number never flashes them.
    /// </summary>
    private void HoldNumbers(bool held)
    {
        numbersTimer?.Stop();
        if (!held)
        {
            Results.LayoutUpdated -= RefreshRowNumbers;
            ShowRowNumbers(false);
            return;
        }
        if (numbersTimer is null)
        {
            numbersTimer = dispatcher.CreateTimer();
            numbersTimer.Interval = TimeSpan.FromMilliseconds(500);
            numbersTimer.IsRepeating = false;
            numbersTimer.Tick += (_, _) =>
            {
                Results.LayoutUpdated += RefreshRowNumbers;
                ShowRowNumbers(true);
            };
        }
        numbersTimer.Start();
    }

    /// <summary>Match engine commands and handle the picker's native navigation and dismissal.</summary>
    private bool RunKey(KeyRoutedEventArgs args)
    {
        if (menuOpen || reviewingAddition || PickerKeys.Pressed(args.Key, args.KeyStatus.ScanCode) is not { } pressed)
            return false;
        if (!args.KeyStatus.WasKeyDown)
            earlyKey = screen is null && Search.IsEnabled && !Practicing ? pressed : null;
        var origin = FocusManager.GetFocusedElement(Layout.XamlRoot) as Control;
        bool inSearch = Search.FocusState != FocusState.Unfocused;
        // Before the first answer there is no screen to ask. A key pressed right after the picker opens must not be lost:
        // the words typed after it would land in the search.
        bool Early(PickerActionId id, string key) => screen is null &&
            (savedSettings?.Keys.FirstOrDefault(row => row.Command == id) is { } saved ? PickerKeys.Has(saved.Keys, pressed) : pressed == key);
        if (Search.IsEnabled && screen is null && PickerKeys.Has(EarlyCommandsKeys, pressed))
        {
            if (!args.KeyStatus.WasKeyDown)
                OpenCommands();
            return true;
        }
        if (Early(PickerActionId.Settings, "Control+,"))
        {
            if (!args.KeyStatus.WasKeyDown)
                OpenSettings(origin ?? ActionsButton);
            return true;
        }
        if (mode == PickerMode.Results && ScopeKey(pressed, inSearch ? Search : origin, args.KeyStatus.WasKeyDown))
            return true;
        // Return and Space still press a focused button, and Return the word that asks for a page.
        if (pressed is "Return" or "Space" && (origin is ButtonBase || FocusManager.GetFocusedElement(Layout.XamlRoot) is Microsoft.UI.Xaml.Documents.Hyperlink))
            return false;
        if (pressed == "Escape")
        {
            if (!args.KeyStatus.WasKeyDown)
                EscapePicker();
            return true;
        }
        if (mode == PickerMode.Editor && pressed is "Tab" or "Shift+Tab" &&
            editor is not null && catalog is not null && origin is not null)
            return editor.Tab(origin, catalog.DetailsTabOrder, pressed == "Shift+Tab", CloseDetails);
        // The citation, unless the person selected other text to copy.
        if (PickerKeys.Has(Action(PickerActionId.Copy)?.Keys, pressed) &&
            origin is TextBox { SelectionLength: > 0 } field && !(searchSelectionIsSeeded && field == Search))
            return false;
        if (!formatOpen && (screen is not null || Search.IsEnabled) && addKey is { } add && PickerKeys.Has([add], pressed))
        {
            if (!args.KeyStatus.WasKeyDown)
                AddAndSearch();
            return true;
        }
        if (mode == PickerMode.Editor && pressed == "Return" && origin is TextBox && origin != Search)
        {
            if (!args.KeyStatus.WasKeyDown)
                Press(runAction: true, origin: origin);
            return true;
        }
        if (mode != PickerMode.Results)
        {
            if (formatOpen)
            {
                if (PickerKeys.Has(Action(PickerActionId.Format)?.Keys, pressed))
                {
                    if (!args.KeyStatus.WasKeyDown)
                        CloseFormats();
                    return true;
                }
                // Editing shortcuts belong to the format query, never to the reference draft.
                return inSearch && FormatSearchKey(pressed);
            }
            if (!pressed.StartsWith("Control+", StringComparison.Ordinal) && !pressed.StartsWith("Alt+", StringComparison.Ordinal))
                return false;
        }
        // The hardware menu key is an alias for the engine's Shift+F10 command.
        if (pressed == "Application" && inSearch && CanRun(PickerActionId.RowMenu))
        {
            if (!args.KeyStatus.WasKeyDown)
                Run(PickerActionId.RowMenu);
            return true;
        }
        if (pressed is ['A', 'l', 't', '+', >= '1' and <= '9'] && inSearch)
            return args.KeyStatus.WasKeyDown || QuickPick(pressed[^1] - '0');
        if (pressed == "Backspace" && inSearch && RemoveLastReference(args))
            return true;
        if (pressed == "Return" && (screen is not null || Search.IsEnabled))
        {
            if (!args.KeyStatus.WasKeyDown)
                Press(runAction: true, origin: origin);
            return true;
        }

        foreach (var action in screen?.Actions ?? [])
        {
            if (!PickerKeys.Has(action.Keys, pressed) || (Practicing && action.Id is not (PickerActionId.Settings
                or PickerActionId.Actions or PickerActionId.ChooseLibrary or PickerActionId.ClearSearch)))
                continue;
            if (action.Id == PickerActionId.Copy && Search.IsEnabled && InputPending)
            {
                if (!args.KeyStatus.WasKeyDown)
                    Press(DeliveryVariant.Copy);
                return true;
            }
            if (action.Id == PickerActionId.FocusFooter && (!inSearch || FooterTarget() is null))
                continue;
            if (CanRun(action.Id))
            {
                if (!args.KeyStatus.WasKeyDown || action.MayRepeat)
                {
                    if (action.Id == PickerActionId.Actions)
                        ReportInputUsed(mouse: false, action.Id);
                    Run(action.Id, origin);
                }
                return true;
            }
        }

        if (inSearch && Search.IsEnabled && pressed is "Up" or "Down")
        {
            SubmitAct(new PickerIntentMove(Step: pressed == "Up" ? -1 : 1, Shown: shownState?.Revision));
            return true;
        }
        return false;
    }

    /// <summary>The search's selection is one Ibis made, so typing replaces it.</summary>
    private bool searchSelectionIsSeeded;

    /// <summary>Keeps what was found, or what the open details say, and goes on searching.</summary>
    private void AddAndSearch()
    {
        var add = new PickerIntentAdd(editor?.Target.Item, shownState?.Revision);
        CloseDetails();
        Search.Focus(FocusState.Programmatic);
        // Text can precede TextChanged. Queue it before Add, which decides against its matches.
        QueryChanged(Search, null);
        // Select synchronously so typing before the reply replaces the whole query.
        Search.SelectAll();
        searchSelectionIsSeeded = true;
        SubmitAct(add);
    }

    private void ShowScopes(PickerScopeSuggestion[]? choices, ulong shown)
    {
        var focused = Scopes.Children.OfType<Button>().FirstOrDefault(b => b.FocusState != FocusState.Unfocused);
        Scopes.Children.Clear();
        Scopes.Visibility = choices is { Length: > 0 } ? Visibility.Visible : Visibility.Collapsed;
        Scopes.Margin = ReadsAs.Margin;
        foreach (var choice in choices ?? [])
        {
            var button = new Button
            {
                Content = new TextBlock { Text = choice.Label, TextTrimming = TextTrimming.CharacterEllipsis },
                Style = (Style)Application.Current.Resources["SubtleButtonStyle"],
                HorizontalAlignment = HorizontalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Left,
                Tag = new PickerIntentCompleteScope((ulong)Scopes.Children.Count, shown)
            };
            AutomationProperties.SetName(button, choice.Label);
            button.Click += (_, _) => TakeScope(button);
            Scopes.Children.Add(button);
            if (focused != null && AutomationProperties.GetName(focused) == choice.Label)
                button.Focus(FocusState.Keyboard);
        }
    }

    /// <summary>The finished filters of the search, each with a cross that takes it away.</summary>
    private void ShowFilters(PickerFilter[] filters, string query)
    {
        // The keys go back to the search before the button that has them goes away.
        if (Filters.Children.OfType<Button>().Any(b => b.FocusState != FocusState.Unfocused))
            Search.Focus(FocusState.Programmatic);
        Filters.Children.Clear();
        FilterRow.Visibility = filters.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        FilterRow.Margin = ReadsAs.Margin;
        foreach (var filter in filters)
        {
            var content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = DesignTokens.GapTight };
            content.Children.Add(new TextBlock { Text = filter.Label });
            content.Children.Add(new FontIcon { Glyph = "\uE711", FontSize = 12 });
            var button = new Button { Content = content, Tag = new PickerIntentRemoveFilter(query, filter.Start) };
            AutomationProperties.SetName(button, filter.Remove);
            ToolTipService.SetToolTip(button, filter.Remove);
            button.Click += (_, _) => TakeFilter(button);
            Filters.Children.Add(button);
        }
    }

    private void TakeFilter(Button button)
    {
        if (composing || Search.Text != inputQuery || button.Tag is not PickerIntentRemoveFilter take)
            return;
        Search.Focus(FocusState.Programmatic);
        SubmitAct(take);
    }

    private void TakeScope(Button button)
    {
        if (composing || Search.Text != inputQuery || button.Tag is not PickerIntentCompleteScope take)
            return;
        Search.Focus(FocusState.Programmatic);
        SubmitAct(take);
    }

    /// <summary>Tab goes from the search to the first suggestion. Arrows and Return are the list's only while
    /// it has the keyboard, so in the search they still move through and cite the results.</summary>
    private bool ScopeKey(string pressed, Control? origin, bool repeat)
    {
        int count = Scopes.Children.Count;
        if (count == 0 || origin is null || composing || Search.Text != inputQuery)
            return false;
        int index = Scopes.Children.IndexOf(origin);
        if (index < 0 && (origin != Search || pressed != "Tab"))
            return false;
        if (pressed is "Return" or "Space")
        {
            if (!repeat)
                TakeScope((Button)Scopes.Children[index]);
            return true;
        }
        if (pressed is not ("Down" or "Up") && index >= 0)
            return false;
        int next = Math.Clamp(pressed == "Up" ? index - 1 : index + 1, 0, count - 1);
        ((Button)Scopes.Children[next]).Focus(FocusState.Keyboard);
        return true;
    }

    private void EscapePicker()
    {
        if (screen is not { } policy)
        {
            DismissPopup(returnFocus: true);
            return;
        }

        foreach (var step in policy.EscapeSteps)
        {
            switch (step)
            {
                case PickerEscapeStep.Popover:
                    if (CancelScreenReading())
                        return;
                    break;
                case PickerEscapeStep.Details:
                    if (SetMode(PickerMode.Results))
                        return;
                    break;
                case PickerEscapeStep.Peek:
                    if (peekRequest is not null)
                    {
                        ClosePeek();
                        return;
                    }
                    break;
                case PickerEscapeStep.Palette:
                    if (shownState?.Palette is not null)
                    {
                        SubmitAct(new PickerIntentClosePalette());
                        Search.Focus(FocusState.Programmatic);
                        return;
                    }
                    break;
                case PickerEscapeStep.Search:
                    if (Search.IsEnabled && Search.FocusState == FocusState.Unfocused && Search.Focus(FocusState.Programmatic))
                        return;
                    break;
                case PickerEscapeStep.Query:
                    if (Search.IsEnabled && Search.Text.Length > 0)
                    {
                        ClearSearch();
                        return;
                    }
                    break;
                case PickerEscapeStep.Dismiss:
                    DismissPopup(returnFocus: true);
                    return;
            }
        }
    }

    /// <summary>Shift+Tab from the search goes to the footer, as on the Mac: the references, then the citation, then the delivery.</summary>
    private Control? FooterTarget() => new Control[] { CitationPreviewButton, CopyCitation }
        .FirstOrDefault(control => control.Visibility == Visibility.Visible && control.IsEnabled);

    /// <summary>The library file in the app that opens it, or Zotero for a Zotero library, as the Mac opens them.</summary>
    private async void OpenSource(string? file)
    {
        HidePopup(returnFocus: false);
        if (!await LaunchAsync(file ?? "zotero://select/library"))
            ReportRequestFailure();
    }

    private bool RemoveLastReference(KeyRoutedEventArgs args)
    {
        if (Search.Text.Length != 0 || shownState is not { } state || !state.Citation.Any(entry => entry.Added))
            return false;

        if (!args.KeyStatus.WasKeyDown)
            SubmitAct(new PickerIntentBackspace(state.Revision));
        return true;
    }

    private MenuFlyoutItem CommandItem(PickerAction action, ItemRef? reference = null, ulong revision = 0)
    {
        MenuFlyoutItem item = action.Checked is { } on ? new ToggleMenuFlyoutItem { IsChecked = on } : new MenuFlyoutItem();
        item.Text = action.Label;
        item.KeyboardAcceleratorTextOverride = PickerKeys.Shown(action) ?? "";
        var edit = FocusedCitation() ?? action.EditTarget;
        RunAfterMenu(item, () =>
        {
            if (reference is not null && !CurrentRow(reference, revision))
                return;
            if (action.Id == PickerActionId.Page)
                EditDetails(edit);
            else if (CanRun(action.Id))
                Run(action.Id);
        });
        return item;
    }

    private MenuFlyoutItem MenuItem(string label, System.Action run)
    {
        var item = new MenuFlyoutItem { Text = label };
        RunAfterMenu(item, run);
        return item;
    }

    private void RunAfterMenu(MenuFlyoutItem item, System.Action run) =>
        item.Click += (_, _) => dispatcher.TryEnqueue(() => run());

    private void ActionsClicked(object sender, RoutedEventArgs args)
    {
        if (CanRun(PickerActionId.Actions))
            Run(PickerActionId.Actions);
        if (actionsPressedByMouse)
            ReportInputUsed(mouse: true, PickerActionId.Actions);
        actionsPressedByMouse = false;
    }

    private void ReportMouseInput(object sender, PointerRoutedEventArgs args)
    {
        searchSelectionIsSeeded = false;
        if (!formatOpen && IsMousePress(sender, args))
            ReportInputUsed(mouse: true, null);
    }

    private bool IsMousePress(object sender, PointerRoutedEventArgs args)
    {
        var point = args.GetCurrentPoint((UIElement)sender);
        return point.PointerDeviceType == Microsoft.UI.Input.PointerDeviceType.Mouse && point.Properties.IsLeftButtonPressed
            && Search.IsEnabled;
    }

    private void ReportInputUsed(bool mouse, PickerActionId? action)
    {
        // A tip can change without making the displayed citation or Actions menu stale.
        long source = libraryRevision;
        long input = inputRevision;
        Enqueue(engine => Act(engine, new PickerIntentInputUsed(Mouse: mouse, Action: action), source, input));
    }

    /// <summary>The engine's ways to choose a library, in its order and words, in a menu on the picker.</summary>
    private void ChooseLibrary(Control? origin) => Enqueue(async client =>
    {
        SettingsLibrarySources? offered;
        try
        {
            offered = (await client.SettingsReadAsync(new SettingsReadRequestDiscover(), closing.Token)).LibrarySources;
        }
        catch (PickerRequestException refusal)
        {
            SetStatus(refusal.Error.Text);
            return;
        }
        if (offered is null || !AppWindow.IsVisible || !CanChooseLibraryFile)
            return;

        System.Action? chosen = null;
        var menu = new MenuFlyout();
        TrackFlyout(menu);
        foreach (var source in offered.Sources)
        {
            System.Action choose = source.Id switch
            {
                SettingsLibrarySourceId.PreviousZotero => () => QueueLibraryChoice(() => new SettingsChangeRequestRestoreNightly()),
                SettingsLibrarySourceId.Zotero => () => QueueLibraryChoice(() => new SettingsChangeRequestChooseZotero()),
                SettingsLibrarySourceId.ZoteroWeb => () => ShowLibraryDetail(new SettingsDetailTargetZoteroWeb()),
                SettingsLibrarySourceId.File => () => ChooseLibraryFile(this),
                SettingsLibrarySourceId.NewFile => () => StartLibraryFile(this),
            };
            var item = new MenuFlyoutItem { Text = source.Label };
            SettingsRows.Describe(item, source);
            item.Click += (_, _) => chosen = choose;
            menu.Items.Add(item);
        }
        // The file dialog opens over the picker once the menu has gone.
        menu.Closed += (_, _) =>
        {
            if (chosen is { } choose)
                dispatcher.TryEnqueue(() => choose());
        };
        // A button that was pressed still has the keyboard, unless its screen has gone.
        menu.ShowAt(origin is { FocusState: not FocusState.Unfocused } ? origin : LibraryScreen ? EmptyPrimary : Search);
    });

    private void ClearSearch()
    {
        SubmitAct(new PickerIntentClearSearch(), clearSearch: true);
        Search.Focus(FocusState.Programmatic);
    }

    /// <summary>The button and the command's key use the same engine choice. Only a response needs a notice.</summary>
    private bool CanActOnNotice(PickerNotice shown) =>
        !closing.IsCancellationRequested && shown.Command is { } command &&
        (command != PickerActionId.RespondToNotice || shown.Prompt is not null || shown.AssistantOutput is not null);

    private void ActOnNotice(PickerNotice shown)
    {
        switch (shown.Command)
        {
            // A correction names the particular occurrence to edit, even if the editor is open.
            case PickerActionId.Page:
                EditDetails(Action(PickerActionId.Page)?.EditTarget);
                return;
            case PickerActionId.RespondToNotice when shown.AssistantOutput is { } output:
                ReviewAssistantOutput(output, shown.ActionLabel);
                break;
            case PickerActionId.RespondToNotice when shown.Prompt is { } prompt:
                SubmitAct(new PickerIntentNoticeFeedback(NoticeFeedback.Answered, shown.Opening, prompt));
                break;
            case { } command:
                Execute(command, noticeAction);
                if (command != PickerActionId.Undo)
                    return;
                break;
        }
        if (Search.IsEnabled)
            Search.Focus(FocusState.Programmatic);
    }

    private void ReviewAssistantOutput(PickerAssistantOutput output, string? label)
    {
        if (output.Kind == PickerOutputKind.Insert)
        {
            SubmitAct(new PickerIntentAssistantOutput(PickerOutputDecision.Review, output.Id));
            return;
        }
        choosingLibraryFile = true;
        try
        {
            if (LibraryFilePicker.Pick(this, ["zip"], null, save: true, button: label) is { } file)
                SubmitAct(new PickerIntentAssistantOutput(PickerOutputDecision.Review, output.Id, file));
        }
        catch (Exception error) when (IsShellError(error))
        {
            SetStatus(SettingsDeclaration.Text("requestFailed"));
        }
        finally
        {
            choosingLibraryFile = false;
        }
    }

    private void DismissNotice(PickerNotice shown)
    {
        if (shown.AssistantOutput is { } output)
            SubmitAct(new PickerIntentAssistantOutput(PickerOutputDecision.Reject, output.Id));
        else if (shown.Prompt is { } prompt)
            SubmitAct(new PickerIntentNoticeFeedback(NoticeFeedback.Dismissed, shown.Opening, prompt));
        else if (shown.Dismissible)
            SubmitAct(new PickerIntentDismissOnlineResult());
        if (Search.IsEnabled)
            Search.Focus(FocusState.Programmatic);
    }

    /// <summary>The notice's action, labelled by the engine, as the InfoBar's own button.</summary>
    private ButtonBase? NoticeButton()
    {
        if (notice is not { } shown || !CanActOnNotice(shown))
            return null;
        noticeAction.Content = shown.ActionLabel ?? (shown.Command is { } command ? Action(command)?.Label : null);
        if (noticeAction.Content is not string label)
            return null;
        AutomationProperties.SetName(noticeAction, label);
        AutomationProperties.SetAcceleratorKey(noticeAction, shown.Command is { } id ? PickerKeys.Shown(Action(id)) ?? "" : "");
        return noticeAction;
    }

    /// Opens what the engine named. Windows launches no `file:` link, so a
    /// local file opens in its own app; when the engine gives a page and that
    /// app takes one on its command line, the file opens at that page.
    /// Anything else opens as a link.
    internal static async Task<bool> LaunchAsync(string uri, ulong? page = null)
    {
        try
        {
            var target = new Uri(uri);
            if (!target.IsFile)
                return await Launcher.LaunchUriAsync(target);
            if (page is > 1 && PdfPageOpener.Open(target, page.Value))
                return true;
            return await Launcher.LaunchFileAsync(await Windows.Storage.StorageFile.GetFileFromPathAsync(target.LocalPath));
        }
        catch (Exception error) when (IsShellError(error) || error is UriFormatException)
        {
            return false;
        }
    }

    /// Shows a local file selected in File Explorer.
    internal static bool Reveal(string uri)
    {
        var target = new Uri(uri);
        if (!target.IsFile)
            return false;
        try
        {
            System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("explorer.exe", $"/select,\"{target.LocalPath}\""));
            return true;
        }
        catch (System.ComponentModel.Win32Exception)
        {
            return false;
        }
    }
}
